//! Extension points for a product's own code that runs beside every plugin of the product
//! (performance plan, section 4.2, PX-1 .. PX-10): checks before the first instance, a look at
//! every block, data written into the binary after linking, the module's own code, background
//! work, and stopping the plugin. They say nothing about what they are used for. Unused, they
//! cost nothing measurable: one relaxed load per block (`halted`, the block hook).
//!
//! - [`admit`] (PX-1): `Process::admit` is asked once, before the first instance is made.
//! - [`set_block_hook`] (PX-2): a function before and after the plugin's `process`, every block.
//! - [`reserve_blob!`](crate::reserve_blob) (PX-4): room in the binary, found by name in the file.
//! - [`module`] (PX-6): the path of this module and its code sections in memory.
//! - [`background::schedule`] (PX-7): process-wide work on Ferritron's pump thread.
//! - [`halt`] (PX-10): every instance of the plugin stops (silence), the host keeps running.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

// ---- PX-1: admitting the first instance ------------------------------------------------------

/// What `Process::admit` is told.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AdmitInfo {
    /// The plugin's `id` from the project file.
    pub plugin_id: &'static str,
    /// The file of this module (the plugin binary), when the system says.
    pub module_path: Option<std::path::PathBuf>,
}

/// The answer of `Process::admit`, asked once per process (per plugin binary).
static ADMITTED: Mutex<Option<bool>> = Mutex::new(None);

/// Main thread, before an instance is made: asks `admit` the first time, then repeats its answer.
pub(crate) fn admitted(ask: impl FnOnce(&AdmitInfo) -> bool, plugin_id: &'static str) -> bool {
    if halted() {
        return false;
    }
    let mut answer = ADMITTED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *answer.get_or_insert_with(|| {
        let info = AdmitInfo {
            plugin_id,
            module_path: module::path(),
        };
        crate::abi::guarded(|| ask(&info)).unwrap_or(false)
    })
}

// ---- PX-2: around every block ----------------------------------------------------------------

/// What a block hook sees. Valid for the call only.
#[non_exhaustive]
pub struct BlockInfo<'a> {
    /// Samples in this block.
    pub frames: usize,
    pub sample_rate: f64,
    /// The host's transport at the start of the block.
    pub transport: crate::Transport,
    /// The host says it renders offline (export).
    pub offline: bool,
    channels: &'a [*mut f32],
}

impl<'a> BlockInfo<'a> {
    /// # Safety
    /// Each pointer of `channels` holds `frames` samples for the duration of the call.
    pub(crate) unsafe fn new(
        frames: usize,
        sample_rate: f64,
        transport: crate::Transport,
        offline: bool,
        channels: &'a [*mut f32],
    ) -> Self {
        Self {
            frames,
            sample_rate,
            transport,
            offline,
            channels,
        }
    }

    pub fn num_channels(&self) -> usize {
        self.channels.len()
    }

    /// Channel `index`: the plugin's input in [`BlockHook::before`], its output in
    /// [`BlockHook::after`]. The hook may change the samples.
    pub fn channel(&mut self, index: usize) -> Option<&mut [f32]> {
        let ptr = *self.channels.get(index)?;
        // SAFETY: see `new`; `&mut self` keeps one channel borrowed at a time.
        Some(unsafe { std::slice::from_raw_parts_mut(ptr, self.frames) })
    }
}

/// Functions called on the audio thread around the plugin's `process`, in every block it runs
/// (not while asleep or bypassed). The rules of `process` hold: no allocation, no lock, no
/// system call, no waiting.
pub struct BlockHook {
    pub before: fn(&mut BlockInfo),
    pub after: fn(&mut BlockInfo),
}

static BLOCK_HOOK: AtomicPtr<BlockHook> = AtomicPtr::new(std::ptr::null_mut());

/// Installs the block hook for every instance of this plugin binary (replaces an earlier one).
/// Call it from `Process::admit` or `init`.
pub fn set_block_hook(hook: &'static BlockHook) {
    BLOCK_HOOK.store(
        hook as *const BlockHook as *mut BlockHook,
        Ordering::Release,
    );
}

/// The hook, if one is installed (audio thread; one load).
#[inline]
pub(crate) fn block_hook() -> Option<&'static BlockHook> {
    // SAFETY: only `&'static` hooks are stored.
    unsafe { BLOCK_HOOK.load(Ordering::Acquire).as_ref() }
}

// ---- PX-4: room in the binary ----------------------------------------------------------------

/// Room in the binary for data a tool writes after linking (`[build] post_link`), found in the
/// file by its marker: the 8 bytes `FRBLOB01`, the name (32 bytes, zero padded), the length
/// (`u32`, little endian), then the bytes (zeros until written). Made by
/// [`reserve_blob!`](crate::reserve_blob). Ferritron never looks at the contents.
#[repr(C)]
pub struct Blob<const N: usize> {
    #[doc(hidden)]
    pub magic: [u8; 8],
    #[doc(hidden)]
    pub name: [u8; 32],
    #[doc(hidden)]
    pub len: u32,
    #[doc(hidden)]
    pub data: std::cell::UnsafeCell<[u8; N]>,
}

// SAFETY: the bytes are written into the file, never at run time.
unsafe impl<const N: usize> Sync for Blob<N> {}

impl<const N: usize> Blob<N> {
    /// Used by `reserve_blob!`.
    #[doc(hidden)]
    pub const fn new(name: &str) -> Self {
        let mut padded = [0u8; 32];
        let bytes = name.as_bytes();
        assert!(bytes.len() <= 32, "a blob name has at most 32 bytes");
        let mut i = 0;
        while i < bytes.len() {
            padded[i] = bytes[i];
            i += 1;
        }
        Self {
            magic: *b"FRBLOB01",
            name: padded,
            len: N as u32,
            data: std::cell::UnsafeCell::new([0; N]),
        }
    }

    /// The bytes as they are in the loaded binary (as written after linking).
    pub fn bytes(&'static self) -> &'static [u8] {
        // Through an opaque pointer: the compiler must not assume the zeros it compiled.
        let ptr = std::hint::black_box(self.data.get());
        // SAFETY: never written while the program runs.
        unsafe { &*ptr }
    }
}

/// Reserves `$len` bytes named `$name` in the binary: `reserve_blob!(LICENSE_TABLE, 64);` makes
/// a `static LICENSE_TABLE: Blob<64>`; read it with `LICENSE_TABLE.bytes()`. The bytes stay
/// zero unless a tool writes them into the file after linking (`[build] post_link`), where it
/// finds them by the marker (see [`Blob`]); signing and stripping keep them.
#[macro_export]
macro_rules! reserve_blob {
    ($vis:vis $name:ident, $len:expr) => {
        #[used]
        $vis static $name: $crate::extend::Blob<{ $len }> = $crate::extend::Blob::new(::core::stringify!($name));
    };
}

/// Finds blob `name` in `file` (the bytes of a binary): the offset of its data and its length.
/// For tools that write a blob after linking.
pub fn find_blob(file: &[u8], name: &str) -> Option<(usize, usize)> {
    let mut want = [0u8; 40];
    want[..8].copy_from_slice(b"FRBLOB01");
    let bytes = name.as_bytes();
    if bytes.len() > 32 {
        return None;
    }
    want[8..8 + bytes.len()].copy_from_slice(bytes);
    let at = file.windows(40).position(|w| w == want)?;
    let len = u32::from_le_bytes(file.get(at + 40..at + 44)?.try_into().ok()?) as usize;
    let start = at + 44;
    (start + len <= file.len()).then_some((start, len))
}

// ---- PX-6: this module -----------------------------------------------------------------------

/// The plugin binary this code is in.
pub mod module {
    /// The file of the module (DLL, shared library, bundle executable).
    pub fn path() -> Option<std::path::PathBuf> {
        #[cfg(any(windows, unix))]
        return crate::os_module::current_module_path();
        #[cfg(not(any(windows, unix)))]
        None
    }

    /// The module's executable code in memory: `(address, length)` of each code section
    /// (`.text` on Windows and Linux, `__TEXT,__text` on macOS).
    pub fn sections() -> Vec<(usize, usize)> {
        imp::sections()
    }

    #[cfg(windows)]
    mod imp {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetModuleHandleExW(
                flags: u32,
                address: *const u16,
                module: *mut *mut std::ffi::c_void,
            ) -> i32;
        }

        pub fn sections() -> Vec<(usize, usize)> {
            let mut module = std::ptr::null_mut();
            // FROM_ADDRESS | UNCHANGED_REFCOUNT
            if unsafe { GetModuleHandleExW(0x4 | 0x2, sections as *const u16, &mut module) } == 0
                || module.is_null()
            {
                return Vec::new();
            }
            let base = module as usize;
            // SAFETY: the loaded image starts with its headers (DOS, then PE at e_lfanew).
            unsafe {
                let read32 = |at: usize| std::ptr::read_unaligned(at as *const u32);
                let read16 = |at: usize| std::ptr::read_unaligned(at as *const u16);
                if read16(base) != 0x5A4D {
                    return Vec::new();
                }
                let pe = base + read32(base + 0x3C) as usize;
                if read32(pe) != 0x0000_4550 {
                    return Vec::new();
                }
                let count = read16(pe + 6) as usize;
                let optional = read16(pe + 20) as usize;
                let table = pe + 24 + optional;
                (0..count)
                    .filter_map(|i| {
                        let s = table + i * 40;
                        let characteristics = read32(s + 36);
                        // IMAGE_SCN_MEM_EXECUTE
                        (characteristics & 0x2000_0000 != 0)
                            .then(|| (base + read32(s + 12) as usize, read32(s + 8) as usize))
                    })
                    .collect()
            }
        }
    }

    #[cfg(all(unix, not(target_vendor = "apple")))]
    mod imp {
        pub fn sections() -> Vec<(usize, usize)> {
            let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
            if unsafe { libc::dladdr(sections as *const std::ffi::c_void, &mut info) } == 0
                || info.dli_fbase.is_null()
            {
                return Vec::new();
            }
            let base = info.dli_fbase as usize;
            // SAFETY: an ELF64 shared object is mapped from its header at `dli_fbase`. The fields
            // are read at their ELF64 offsets (libc has no `Elf64_Ehdr` for Android).
            unsafe {
                let read16 = |at: usize| std::ptr::read_unaligned(at as *const u16);
                let read32 = |at: usize| std::ptr::read_unaligned(at as *const u32);
                let read64 = |at: usize| std::ptr::read_unaligned(at as *const u64);
                // "\x7fELF", class ELFCLASS64.
                if std::slice::from_raw_parts(base as *const u8, 4) != b"\x7fELF"
                    || *((base + 4) as *const u8) != 2
                {
                    return Vec::new();
                }
                let (phoff, phentsize, phnum) = (
                    read64(base + 32) as usize,
                    read16(base + 54) as usize,
                    read16(base + 56) as usize,
                );
                const PT_LOAD: u32 = 1;
                const PF_X: u32 = 1;
                (0..phnum)
                    .map(|i| base + phoff + i * phentsize)
                    .filter(|&p| read32(p) == PT_LOAD && read32(p + 4) & PF_X != 0)
                    .map(|p| (base + read64(p + 16) as usize, read64(p + 40) as usize))
                    .collect()
            }
        }
    }

    #[cfg(target_vendor = "apple")]
    mod imp {
        pub fn sections() -> Vec<(usize, usize)> {
            let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
            if unsafe { libc::dladdr(sections as *const std::ffi::c_void, &mut info) } == 0
                || info.dli_fbase.is_null()
            {
                return Vec::new();
            }
            let base = info.dli_fbase as usize;
            // SAFETY: a 64-bit Mach-O image is mapped from its header at `dli_fbase`. Type-checked
            // only (not run on a Mac).
            unsafe {
                let read32 = |at: usize| std::ptr::read_unaligned(at as *const u32);
                let read64 = |at: usize| std::ptr::read_unaligned(at as *const u64);
                if read32(base) != 0xFEED_FACF {
                    return Vec::new();
                }
                let ncmds = read32(base + 16) as usize;
                let mut at = base + 32;
                let mut text_vmaddr = None;
                let mut out = Vec::new();
                for _ in 0..ncmds {
                    let (cmd, size) = (read32(at), read32(at + 4) as usize);
                    // LC_SEGMENT_64
                    if cmd == 0x19 {
                        let segname = std::slice::from_raw_parts((at + 8) as *const u8, 16);
                        let vmaddr = read64(at + 24) as usize;
                        if segname.starts_with(b"__TEXT\0") {
                            text_vmaddr = Some(vmaddr);
                            let nsects = read32(at + 64) as usize;
                            for s in 0..nsects {
                                let sect = at + 72 + s * 80;
                                let name = std::slice::from_raw_parts(sect as *const u8, 16);
                                if name.starts_with(b"__text\0") {
                                    let addr = read64(sect + 32) as usize;
                                    let size = read64(sect + 40) as usize;
                                    out.push((addr, size));
                                }
                            }
                        }
                    }
                    at += size.max(8);
                }
                let slide = base.wrapping_sub(text_vmaddr.unwrap_or(0));
                out.into_iter()
                    .map(|(a, s)| (a.wrapping_add(slide), s))
                    .collect()
            }
        }
    }

    #[cfg(not(any(windows, unix)))]
    mod imp {
        pub fn sections() -> Vec<(usize, usize)> {
            Vec::new()
        }
    }
}

// ---- PX-7: background work -------------------------------------------------------------------

/// Process-wide work off the audio thread, on Ferritron's pump thread.
pub mod background {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    pub(crate) struct Task {
        pub(crate) min: Duration,
        pub(crate) max: Duration,
        pub(crate) next: Instant,
        pub(crate) run: Box<dyn FnMut() + Send>,
    }

    pub(crate) static TASKS: Mutex<Vec<Task>> = Mutex::new(Vec::new());

    /// Calls `f` again and again, each time after a pause somewhere in `interval` (chosen anew
    /// each time, so the calls do not follow a fixed rhythm), on Ferritron's pump thread, for the
    /// life of the process. `f` must not block for long (it delays notifications and watches).
    pub fn schedule(
        interval: std::ops::RangeInclusive<Duration>,
        f: impl FnMut() + Send + 'static,
    ) {
        let (min, max) = (*interval.start(), (*interval.end()).max(*interval.start()));
        let next = Instant::now() + pick(min, max);
        TASKS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(Task {
                min,
                max,
                next,
                run: Box::new(f),
            });
        crate::pump::start();
        crate::pump::wake();
    }

    /// A pause between `min` and `max` (std's random hasher keys as the source).
    pub(crate) fn pick(min: Duration, max: Duration) -> Duration {
        use std::hash::{BuildHasher, Hasher};
        let span = max.saturating_sub(min).as_nanos() as u64;
        if span == 0 {
            return min;
        }
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(Instant::now().elapsed().as_nanos() as u64);
        min + Duration::from_nanos(h.finish() % span)
    }

    /// The pump's round: runs the tasks that are due; returns when the next one is due.
    pub(crate) fn run_due() -> Option<Instant> {
        let now = Instant::now();
        let mut tasks = TASKS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for task in tasks.iter_mut().filter(|t| t.next <= now) {
            let _ = crate::abi::guarded(|| (task.run)());
            task.next = Instant::now() + pick(task.min, task.max);
        }
        tasks.iter().map(|t| t.next).min()
    }
}

// ---- PX-10: stopping the plugin --------------------------------------------------------------

static HALTED: AtomicBool = AtomicBool::new(false);

/// Stops this plugin in the process, for good: every instance outputs silence from its next
/// block on and its `process` is not called again (as after a panic in the plugin's code), open
/// editors show nothing, and no new instance can be made. The host keeps running. Call it from
/// any thread but the audio thread; it only sets a flag.
pub fn halt() {
    HALTED.store(true, Ordering::Release);
}

/// Whether [`halt`] was called.
#[inline]
pub fn halted() -> bool {
    HALTED.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    crate::reserve_blob!(TEST_BLOB, 16);

    #[test]
    fn a_blob_is_found_in_the_bytes_by_its_name() {
        assert_eq!(TEST_BLOB.bytes(), &[0u8; 16]);
        let mut file = vec![7u8; 100];
        file.extend_from_slice(b"FRBLOB01");
        let mut name = [0u8; 32];
        name[..9].copy_from_slice(b"TEST_BLOB");
        file.extend_from_slice(&name);
        file.extend_from_slice(&16u32.to_le_bytes());
        file.extend_from_slice(&[0u8; 16]);
        assert_eq!(super::find_blob(&file, "TEST_BLOB"), Some((144, 16)));
        assert_eq!(super::find_blob(&file, "OTHER"), None);
    }

    #[test]
    fn the_test_binary_has_code_sections_and_a_path() {
        let sections = super::module::sections();
        assert!(!sections.is_empty());
        let here = super::module::sections as usize;
        assert!(
            sections.iter().any(|&(a, n)| here >= a && here < a + n),
            "{sections:x?} does not hold {here:x}"
        );
        assert!(super::module::path().is_some());
    }

    #[test]
    fn background_pauses_stay_in_the_range() {
        use std::time::Duration;
        for _ in 0..100 {
            let d = super::background::pick(Duration::from_millis(10), Duration::from_millis(20));
            assert!(d >= Duration::from_millis(10) && d < Duration::from_millis(20));
        }
    }
}

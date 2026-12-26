//! Named shared memory, the ground of resource sharing and DirectLink: the
//! same name maps the same memory in every plugin library and every process
//! of the user's session. The operating system owns it, so nothing leaks
//! when a plugin crashes.

use std::io;

/// A mapped region. Every mapping of a name starts with a [`Header`].
pub(crate) struct Mapping {
    ptr: *mut u8,
    /// Mapped bytes, header included (Unix unmaps by length).
    #[cfg_attr(windows, allow(dead_code))]
    len: usize,
    #[cfg(windows)]
    handle: *mut std::ffi::c_void,
    #[cfg(unix)]
    name: std::ffi::CString,
    #[cfg(target_os = "macos")]
    lease: std::fs::File,
}

// SAFETY: the memory is shared on purpose; users access it through atomics.
unsafe impl Send for Mapping {}
unsafe impl Sync for Mapping {}

/// The start of every region: counts the processes that map it, so the last
/// one can remove the name where the OS keeps it (Unix).
#[repr(C)]
pub(crate) struct Header {
    pub users: std::sync::atomic::AtomicU32,
    _reserved: [u32; 15],
}

pub(crate) const HEADER: usize = size_of::<Header>();

/// A stable name for `key`, valid for every OS.
pub(crate) fn name_for(kind: &str, key: &str) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in key.bytes() {
        hash = (hash ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("ferritron-{kind}-{hash:016x}")
}

/// The longest `shm_open` name macOS accepts (`PSHMNAMLEN`, the leading `/` included); a longer
/// one fails with `ENAMETOOLONG`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const MACOS_NAME_MAX: usize = 31;

/// The `shm_open` path of `name` on macOS: `/name` when it fits, else `/fr-` and the FNV-1a 64
/// hash of the whole name (20 bytes). `ferritron_megalink.h` does the same.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn short_path(name: &str) -> String {
    if name.len() < MACOS_NAME_MAX {
        return format!("/{name}");
    }
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in name.bytes() {
        hash = (hash ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("/fr-{hash:016x}")
}

/// Initialize each zero word atomically. Any opener can complete a paused creator's work.
pub(crate) fn compatible(
    magic: &std::sync::atomic::AtomicU32,
    version: &std::sync::atomic::AtomicU32,
    expected_magic: u32,
    expected_version: u32,
) -> bool {
    use std::sync::atomic::Ordering::{AcqRel, Acquire};
    let install = |word: &std::sync::atomic::AtomicU32, value| {
        match word.compare_exchange(0, value, AcqRel, Acquire) {
            Ok(_) => true,
            Err(current) => current == value,
        }
    };
    install(magic, expected_magic) && install(version, expected_version)
}

impl Mapping {
    /// Maps `name` with `len` usable bytes after the header, creating it
    /// zero-filled if it does not exist yet.
    pub fn open(name: &str, len: usize) -> io::Result<Mapping> {
        let total = HEADER + len;
        let mapping = sys::open(name, total)?;
        mapping
            .header()
            .users
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        Ok(mapping)
    }

    pub fn header(&self) -> &Header {
        unsafe { &*(self.ptr as *const Header) }
    }

    /// The usable bytes, after the header.
    pub fn data(&self) -> *mut u8 {
        unsafe { self.ptr.add(HEADER) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        let last = self
            .header()
            .users
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel)
            == 1;
        sys::close(self, last);
    }
}

/// A monotonic clock shared by all processes of the machine, in nanoseconds
/// (Windows: `QueryPerformanceCounter`; Unix: `CLOCK_MONOTONIC`). DirectLink
/// and MegaLink stamp their values with it.
#[cfg_attr(
    not(any(feature = "directlink", feature = "megalink")),
    allow(dead_code)
)]
pub(crate) fn clock_ns() -> u64 {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn QueryPerformanceCounter(count: *mut i64) -> i32;
            fn QueryPerformanceFrequency(freq: *mut i64) -> i32;
        }
        let (mut count, mut freq) = (0i64, 0i64);
        unsafe {
            QueryPerformanceCounter(&mut count);
            QueryPerformanceFrequency(&mut freq);
        }
        (count as u128 * 1_000_000_000 / freq.max(1) as u128) as u64
    }
    #[cfg(unix)]
    {
        // The constant from libc: CLOCK_MONOTONIC is 1 on Linux but 6 on macOS, where 1 is no clock
        // at all (EINVAL, the time stayed 0).
        let mut ts: libc::timespec = unsafe { std::mem::zeroed() };
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
        ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
    }
}

#[cfg(windows)]
mod sys {
    use super::*;
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileMappingW(
            file: *mut c_void,
            attrs: *mut c_void,
            protect: u32,
            high: u32,
            low: u32,
            name: *const u16,
        ) -> *mut c_void;
        fn MapViewOfFile(
            mapping: *mut c_void,
            access: u32,
            high: u32,
            low: u32,
            bytes: usize,
        ) -> *mut c_void;
        fn UnmapViewOfFile(address: *const c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    const PAGE_READWRITE: u32 = 0x04;
    const FILE_MAP_ALL_ACCESS: u32 = 0xf001f;
    const INVALID_HANDLE_VALUE: *mut c_void = -1isize as *mut c_void;

    pub fn open(name: &str, total: usize) -> io::Result<Mapping> {
        // Pagefile-backed and named in this session: other processes find it by name.
        let wide: Vec<u16> = format!("Local\\{name}")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                std::ptr::null_mut(),
                PAGE_READWRITE,
                (total >> 32) as u32,
                total as u32,
                wide.as_ptr(),
            )
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let ptr = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, total) } as *mut u8;
        if ptr.is_null() {
            let e = io::Error::last_os_error();
            unsafe { CloseHandle(handle) };
            return Err(e);
        }
        Ok(Mapping {
            ptr,
            len: total,
            handle,
        })
    }

    pub fn close(m: &mut Mapping, _last: bool) {
        // Windows removes the region with its last handle.
        unsafe {
            UnmapViewOfFile(m.ptr as *const c_void);
            CloseHandle(m.handle);
        }
    }
}

#[cfg(unix)]
mod sys {
    use super::*;
    use std::ffi::{CString, c_char, c_int, c_void};

    #[cfg_attr(target_os = "linux", link(name = "rt"))]
    unsafe extern "C" {
        // Variadic on Apple's systems, and declared so: on arm64 they pass variadic arguments on
        // the stack. With a fixed `mode` (in a register) the region got whatever the stack held
        // as its permissions, and the next open of it could fail with EACCES. x86_64 passes both
        // the same way, so it never showed there.
        #[cfg(target_vendor = "apple")]
        fn shm_open(name: *const c_char, flags: c_int, ...) -> c_int;
        #[cfg(not(target_vendor = "apple"))]
        fn shm_open(name: *const c_char, flags: c_int, mode: u32) -> c_int;
        fn shm_unlink(name: *const c_char) -> c_int;
        fn ftruncate(fd: c_int, len: i64) -> c_int;
        fn mmap(
            addr: *mut c_void,
            len: usize,
            prot: c_int,
            flags: c_int,
            fd: c_int,
            offset: i64,
        ) -> *mut c_void;
        fn munmap(addr: *mut c_void, len: usize) -> c_int;
        #[link_name = "close"]
        fn close_fd(fd: c_int) -> c_int;
    }

    const O_RDWR: c_int = 2;
    #[cfg(target_os = "linux")]
    const O_CREAT: c_int = 0o100;
    #[cfg(target_os = "linux")]
    const O_EXCL: c_int = 0o200;
    #[cfg(not(target_os = "linux"))]
    const O_CREAT: c_int = 0x200;
    #[cfg(not(target_os = "linux"))]
    const O_EXCL: c_int = 0x800;
    const PROT_READ_WRITE: c_int = 1 | 2;
    const MAP_SHARED: c_int = 1;
    /// This user reads and writes. A `u32`: what a variadic call passes for `mode_t`.
    const OWN_MODE: u32 = 0o600;

    // Darwin shm descriptors cannot be flocked. Serialize name changes and keep
    // a shared file lock for each live mapping. The kernel drops it on a crash.
    #[cfg(target_os = "macos")]
    fn lock_path(name: &str) -> std::path::PathBuf {
        std::path::Path::new("/tmp").join(format!("ferritron-{}-{name}", unsafe { libc::geteuid() }))
    }

    #[cfg(target_os = "macos")]
    fn lock_file(name: &str) -> io::Result<std::fs::File> {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        let path = lock_path(name);
        let file = std::fs::OpenOptions::new()
            .read(true).write(true).create(true).truncate(false)
            .custom_flags(libc::O_NOFOLLOW).mode(0o600).open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.uid() != unsafe { libc::geteuid() } {
            return Err(io::Error::other("invalid shared memory lock file"));
        }
        Ok(file)
    }

    #[cfg(target_os = "macos")]
    fn name_guard() -> io::Result<std::fs::File> {
        let gate = lock_file("mapping.lock")?;
        gate.lock()?;
        Ok(gate)
    }

    fn unlink(name: &CString) -> io::Result<()> {
        if unsafe { shm_unlink(name.as_ptr()) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) }
    }

    pub fn open(name: &str, total: usize) -> io::Result<Mapping> {
        #[cfg(target_os = "macos")]
        let path = super::short_path(name);
        #[cfg(not(target_os = "macos"))]
        let path = format!("/{name}");
        let cname = CString::new(path).map_err(|_| io::Error::other("bad name"))?;
        #[cfg(target_os = "macos")]
        let _gate = name_guard()?;
        #[cfg(target_os = "macos")]
        let lease = {
            let file = lock_file(&cname.to_string_lossy()[1..])?;
            match file.try_lock() {
                Ok(()) => {
                    unlink(&cname)?;
                    file.unlock()?;
                }
                Err(std::fs::TryLockError::WouldBlock) => {}
                Err(std::fs::TryLockError::Error(error)) => return Err(error),
            }
            file.lock_shared()?;
            file
        };
        let mut created = true;
        let mut fd = unsafe { shm_open(cname.as_ptr(), O_RDWR | O_CREAT | O_EXCL, OWN_MODE) };
        // The creator sizes the region (zero-filled); others map it as it is.
        if fd < 0 {
            created = false;
            fd = unsafe { shm_open(cname.as_ptr(), O_RDWR, OWN_MODE) };
        }
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // A region someone else made must be this user's and large enough: /dev/shm is shared by
        // every user, and mapping past the end of a smaller region faults (SIGBUS) on access.
        if !created && let Err(e) = check_existing(fd, total) {
            unsafe { close_fd(fd) };
            return Err(e);
        }
        if created && unsafe { ftruncate(fd, total as i64) } != 0 {
            let error = io::Error::last_os_error();
            unsafe { close_fd(fd) };
            unlink(&cname)?;
            return Err(error);
        }
        let ptr = unsafe {
            mmap(
                std::ptr::null_mut(),
                total,
                PROT_READ_WRITE,
                MAP_SHARED,
                fd,
                0,
            )
        };
        let error = (ptr as isize == -1).then(io::Error::last_os_error);
        unsafe { close_fd(fd) };
        if let Some(error) = error {
            if created {
                unlink(&cname)?;
            }
            return Err(error);
        }
        Ok(Mapping {
            ptr: ptr as *mut u8,
            len: total,
            name: cname,
            #[cfg(target_os = "macos")]
            lease,
        })
    }

    /// Checks a region another process made: it must belong to this user, and be at least
    /// `total` bytes. Its creator sizes it right after making it, so a size of zero is waited for
    /// briefly.
    pub(super) fn check_existing(fd: c_int, total: usize) -> io::Result<()> {
        for attempt in 0..50 {
            let mut st: libc::stat = unsafe { std::mem::zeroed() };
            if unsafe { libc::fstat(fd, &mut st) } != 0 {
                return Err(io::Error::last_os_error());
            }
            if st.st_uid != unsafe { libc::geteuid() } {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "shared memory region belongs to another user",
                ));
            }
            if st.st_size as u64 >= total as u64 {
                return Ok(());
            }
            if st.st_size != 0 || attempt == 49 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "shared memory region is smaller than expected",
        ))
    }

    #[cfg(target_os = "macos")]
    fn release(m: &Mapping) -> io::Result<()> {
        let _gate = name_guard()?;
        m.lease.unlock()?;
        match m.lease.try_lock() {
            Ok(()) => {
                unlink(&m.name)?;
                std::fs::remove_file(lock_path(&m.name.to_string_lossy()[1..]))
            }
            Err(std::fs::TryLockError::WouldBlock) => Ok(()),
            Err(std::fs::TryLockError::Error(error)) => Err(error),
        }
    }

    pub fn close(m: &mut Mapping, last: bool) {
        unsafe { munmap(m.ptr as *mut c_void, m.len) };
        #[cfg(target_os = "macos")]
        let result = {
            let _ = last;
            release(m)
        };
        #[cfg(not(target_os = "macos"))]
        let result = if last { unlink(&m.name) } else { Ok(()) };
        if let Err(error) = result {
            eprintln!("Ferritron shared memory cleanup failed: {error}");
        }
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    #[test]
    fn macos_paths_fit_and_stay_distinct() {
        let names = [
            name_for("link", "com.ztraqto.wipper\u{1f}control"),
            name_for("mega", "com.ztraqto.wipper\u{1f}audio-0000000100000001"),
            name_for(
                "mega-ring",
                "com.ztraqto.wipper\u{1f}audio-0000000100000001\u{1f}65536",
            ),
            name_for("share-meta", "x"),
            name_for("share-data", "x"),
            name_for("runtime", "x"),
        ];
        let paths: Vec<String> = names.iter().map(|n| short_path(n)).collect();
        for p in &paths {
            assert!(p.len() <= MACOS_NAME_MAX, "{p} is {} bytes", p.len());
            assert!(p.starts_with('/'));
        }
        let mut unique = paths.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), paths.len());
        assert_eq!(short_path("short"), "/short");
    }

    /// The mode reaches the system (on Apple's arm64 only a variadic call passes it), so the
    /// region opens again, here as in the other process.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn a_region_is_made_for_its_user_and_opens_again() {
        let name = name_for("mode-test", &std::process::id().to_string());
        let first = Mapping::open(&name, 64).unwrap();
        let path = if cfg!(target_os = "macos") { short_path(&name) } else { format!("/{name}") };
        let path = std::ffi::CString::new(path).unwrap();
        let fd = unsafe { libc::shm_open(path.as_ptr(), libc::O_RDWR, 0 as libc::c_uint) };
        assert!(fd >= 0, "{}", io::Error::last_os_error());
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        assert_eq!(unsafe { libc::fstat(fd, &mut st) }, 0);
        unsafe { libc::close(fd) };
        assert_eq!(st.st_mode & 0o777, 0o600);
        let second = Mapping::open(&name, 64).unwrap();
        unsafe { first.data().write(7) };
        assert_eq!(unsafe { second.data().read() }, 7);
    }
}

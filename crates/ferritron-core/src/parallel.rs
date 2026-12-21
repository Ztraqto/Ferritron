//! Parallel work inside `process` (design doc, chapter 10).
//!
//! `ctx.parallel_for` splits work into independent tasks. They run on, in
//! order of preference:
//! 1. the host's thread pool, when the format offers one (CLAP `thread-pool`);
//! 2. the Ferritron Runtime's worker pool, if the plugin sets `parallel = true`;
//! 3. the calling thread, one after another.
//!
//! The result is the same in every case. The audio thread never allocates or
//! blocks: it publishes a job, works on it itself and spins until the last
//! task is done. If the pool is busy with another instance's job, the work
//! simply runs on the calling thread.
//!
//! The Runtime is shared by every Ferritron plugin in the process, even ones
//! in different DLLs: the first library to need it publishes its function
//! table (see [`RuntimeApi`]) and pins itself; the others find and use it.
//!
//! Workers run with the priority of audio threads: MMCSS "Pro Audio" on
//! Windows; on macOS a real-time (time constraint) policy, and they join the
//! host's Audio Workgroup when a format adapter hands one over (AU's render
//! context observer), so Apple Silicon keeps them on performance cores with
//! the host's audio thread.

use crate::abi::Executor;
use std::cell::Cell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release, SeqCst};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicUsize};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant};

/// How long idle workers keep spinning for the next block before parking.
const SPIN: Duration = Duration::from_micros(50);

/// A task callable across DLL boundaries. It must not unwind.
type Task = unsafe extern "C" fn(*mut c_void, u32);

/// The Runtime's C ABI, shared between plugin libraries of the same process.
/// Only grows at the end; `version` changes on incompatible changes.
#[repr(C)]
pub(crate) struct RuntimeApi {
    struct_size: u32,
    version: u32,
    /// Starts the workers on first use. Main thread.
    acquire: unsafe extern "C" fn(),
    /// Stops them when the last user is gone. Main thread.
    release: unsafe extern "C" fn(),
    /// Runs `task(data, 0..count)` on the workers and returns once all are
    /// done, or returns false (pool busy or absent) without running anything.
    run: unsafe extern "C" fn(u32, Task, *mut c_void) -> bool,
    /// The host's Audio Workgroup (`os_workgroup_t`, macOS) the workers
    /// join, or null. Retained while in use. Any thread.
    set_workgroup: unsafe extern "C" fn(*mut c_void),
    /// (v2, 2.1) The vendor key of the library that owns this Runtime ([`vendor_key`]). Libraries
    /// share a Runtime only with libraries of the same vendor: a plugin is never slowed down or
    /// taken down by another vendor's plugin, or by another vendor's Ferritron version.
    vendor: unsafe extern "C" fn() -> u64,
}

/// This library's vendor key: FNV-1a of the plugin's vendor name (0 until the plugin is known).
static VENDOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// FNV-1a, never 0.
fn vendor_hash(vendor: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in vendor.as_bytes() {
        h = (h ^ *b as u64).wrapping_mul(0x100_0000_01b3);
    }
    h.max(1)
}

/// Tells the Runtime lookup which vendor this library belongs to (the plugin's `vendor` from the
/// project file). Called before the first lookup: when an instance is created, and by the hot
/// reload proxy. The first call wins.
pub(crate) fn set_vendor(vendor: &str) {
    let _ = VENDOR.compare_exchange(
        0,
        vendor_hash(vendor),
        std::sync::atomic::Ordering::SeqCst,
        std::sync::atomic::Ordering::SeqCst,
    );
}

/// The vendor key this library looks for: its plugin's vendor, or a key of its own when the
/// plugin is not known yet (then it shares with no one).
fn vendor_key() -> u64 {
    let v = VENDOR.load(std::sync::atomic::Ordering::SeqCst);
    if v != 0 {
        v
    } else {
        vendor_hash(&format!("ferritron-unknown-{:p}", &VENDOR))
    }
}

unsafe extern "C" fn local_vendor() -> u64 {
    vendor_key()
}

/// 2 (2.1): the Runtime has a vendor key and is shared per vendor. Libraries of 2.0 look for
/// version 1 only, so they and 2.1 libraries never share a Runtime.
const RUNTIME_VERSION: u32 = 2;

static LOCAL_RUNTIME: RuntimeApi = RuntimeApi {
    struct_size: size_of::<RuntimeApi>() as u32,
    version: RUNTIME_VERSION,
    acquire: local_acquire,
    release: local_release,
    run: local_run,
    set_workgroup: local_set_workgroup,
    vendor: local_vendor,
};

static RUNTIME: OnceLock<&'static RuntimeApi> = OnceLock::new();

/// F-1: how other Ferritron libraries of THIS process find the Runtime this library resolved (null before it
/// resolved). Only reachable in-process (GetProcAddress); see `sys::find_or_publish` (Windows).
#[cfg(windows)]
#[unsafe(no_mangle)]
pub extern "C" fn ferritron_runtime_v2() -> *const c_void {
    const _: () = assert!(RUNTIME_VERSION == 2, "rename the export with the version");
    RUNTIME.get().map_or(std::ptr::null(), |api| {
        *api as *const RuntimeApi as *const c_void
    })
}

/// Finds the process's Runtime, or makes this library's the one. Main thread.
fn runtime() -> &'static RuntimeApi {
    RUNTIME.get_or_init(|| sys::find_or_publish(&LOCAL_RUNTIME))
}

/// Makes sure the process has a Runtime, without starting any threads. The
/// hot reload proxy calls this so the library the host loaded (which lives
/// as long as the plugin is in use) owns it, not a temporary copy.
#[cfg_attr(
    not(all(feature = "hot-reload", any(windows, unix), debug_assertions)),
    allow(dead_code)
)]
pub(crate) fn register() {
    runtime();
}

/// Hands the host's Audio Workgroup (`os_workgroup_t`) to the workers, or
/// null when it is gone. macOS; ignored elsewhere.
///
/// # Safety
/// `workgroup` must be null or a valid `os_workgroup_t` (it is retained).
pub unsafe fn set_audio_workgroup(workgroup: *mut c_void) {
    let rt = runtime();
    // A Runtime from an older library has no such entry.
    if rt.struct_size as usize >= size_of::<RuntimeApi>() {
        unsafe { (rt.set_workgroup)(workgroup) }
    }
}

unsafe extern "C" fn local_set_workgroup(workgroup: *mut c_void) {
    sys::set_workgroup(workgroup);
}

/// Starts the workers (or adds a user). Call off the audio thread.
pub(crate) fn acquire() {
    unsafe { (runtime().acquire)() }
}

/// Removes a user; the workers stop with the last one. Call off the audio thread.
pub(crate) fn release() {
    if let Some(rt) = RUNTIME.get() {
        unsafe { (rt.release)() }
    }
}

struct Job {
    task: Task,
    data: *mut c_void,
    count: usize,
    next: AtomicUsize,
    done: AtomicUsize,
}

impl Job {
    /// Claims and runs tasks until none are left.
    fn work(&self) {
        loop {
            let index = self.next.fetch_add(1, Relaxed);
            if index >= self.count {
                return;
            }
            unsafe { (self.task)(self.data, index as u32) };
            self.done.fetch_add(1, Release);
        }
    }
}

struct Shared {
    job: AtomicPtr<Job>,
    generation: AtomicU64,
    /// A job is being dispatched; others run inline instead of waiting.
    busy: AtomicBool,
    /// Workers currently allowed to touch `job`.
    active: AtomicUsize,
    stop: AtomicBool,
}

struct Pool {
    shared: Arc<Shared>,
    threads: Vec<Thread>,
    handles: Vec<JoinHandle<()>>,
}

thread_local! {
    static IN_WORKER: Cell<bool> = const { Cell::new(false) };
}

/// Worker count: leave room for the host's own threads.
/// `FERRITRON_WORKERS=0` disables the pool (work then runs on the calling thread).
fn worker_count() -> usize {
    if let Some(n) = crate::util::dev_env_str("FERRITRON_WORKERS").and_then(|v| v.parse().ok()) {
        return n;
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    cores.saturating_sub(2).clamp(1, 16)
}

fn worker(shared: Arc<Shared>) {
    IN_WORKER.with(|w| w.set(true));
    sys::raise_priority();
    let mut member = sys::Member::default();
    let mut seen = shared.generation.load(Acquire);
    let mut idle_since = Instant::now();
    while !shared.stop.load(Acquire) {
        let generation = shared.generation.load(SeqCst);
        let job = shared.job.load(SeqCst);
        if generation != seen && !job.is_null() {
            seen = generation;
            // Register, then make sure the job is still the one we saw: once
            // registered, the dispatcher waits for us before retiring it.
            shared.active.fetch_add(1, SeqCst);
            if shared.job.load(SeqCst) == job && shared.generation.load(SeqCst) == generation {
                member.follow();
                unsafe { (*job).work() };
            }
            shared.active.fetch_sub(1, SeqCst);
            idle_since = Instant::now();
            continue;
        }
        if idle_since.elapsed() < SPIN {
            std::hint::spin_loop();
        } else {
            // The dispatcher unparks the workers it needs, and `stop` unparks all: no timeout (ID-6).
            std::thread::park();
        }
    }
}

/// Gives the calling thread the priority of an audio thread (see `sys::raise_priority`).
/// For threads a host's audio thread waits for.
#[cfg_attr(not(any(windows, unix)), allow(dead_code))]
pub(crate) fn raise_audio_priority() {
    sys::raise_priority();
}

static POOL: Mutex<Option<(Pool, usize)>> = Mutex::new(None);
/// The running pool's shared state, for lock-free use on the audio thread.
static SHARED: AtomicPtr<Shared> = AtomicPtr::new(std::ptr::null_mut());
static THREADS: AtomicPtr<Vec<Thread>> = AtomicPtr::new(std::ptr::null_mut());

unsafe extern "C" fn local_acquire() {
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, users)) = pool.as_mut() {
        *users += 1;
        return;
    }
    let shared = Arc::new(Shared {
        job: AtomicPtr::new(std::ptr::null_mut()),
        generation: AtomicU64::new(0),
        busy: AtomicBool::new(false),
        active: AtomicUsize::new(0),
        stop: AtomicBool::new(false),
    });
    let mut handles = Vec::new();
    for n in 0..worker_count() {
        let s = shared.clone();
        if let Ok(h) = std::thread::Builder::new()
            .name(crate::util::thread_name(
                &format!("ferritron-worker-{n}"),
                &format!("fr-{n}"),
            ))
            .stack_size(256 * 1024)
            .spawn(move || worker(s))
        {
            handles.push(h);
        }
    }
    let threads: Vec<Thread> = handles.iter().map(|h| h.thread().clone()).collect();
    *pool = Some((
        Pool {
            shared,
            threads,
            handles,
        },
        1,
    ));
    // Publish addresses only now that the pool sits at its final place in the static.
    let (created, _) = pool.as_ref().unwrap();
    SHARED.store(Arc::as_ptr(&created.shared) as *mut Shared, SeqCst);
    THREADS.store(
        &created.threads as *const Vec<Thread> as *mut Vec<Thread>,
        SeqCst,
    );
}

unsafe extern "C" fn local_release() {
    let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
    let Some((_, users)) = pool.as_mut() else {
        return;
    };
    *users -= 1;
    if *users > 0 {
        return;
    }
    let (stopped, _) = pool.take().unwrap();
    SHARED.store(std::ptr::null_mut(), SeqCst);
    THREADS.store(std::ptr::null_mut(), SeqCst);
    stopped.shared.stop.store(true, SeqCst);
    for t in &stopped.threads {
        t.unpark();
    }
    for h in stopped.handles {
        let _ = h.join();
    }
}

unsafe extern "C" fn local_run(count: u32, task: Task, data: *mut c_void) -> bool {
    let count = count as usize;
    let shared = SHARED.load(Acquire);
    let threads = THREADS.load(Acquire);
    if count == 0 || shared.is_null() || threads.is_null() || IN_WORKER.with(Cell::get) {
        return false;
    }
    let shared = unsafe { &*shared };
    if shared.busy.swap(true, AcqRel) {
        return false;
    }
    let job = Job {
        task,
        data,
        count,
        next: AtomicUsize::new(0),
        done: AtomicUsize::new(0),
    };
    shared.job.store(&job as *const Job as *mut Job, SeqCst);
    shared.generation.fetch_add(1, SeqCst);
    for t in unsafe { &*threads }.iter().take(count - 1) {
        t.unpark();
    }
    job.work();
    while job.done.load(Acquire) < count {
        std::hint::spin_loop();
    }
    // Retire the job and wait until no worker can still be looking at it.
    shared.job.store(std::ptr::null_mut(), SeqCst);
    while shared.active.load(SeqCst) != 0 {
        std::hint::spin_loop();
    }
    shared.busy.store(false, Release);
    true
}

/// Runs a Rust closure through a C-ABI executor (host pool or Runtime).
/// Panics are caught on the worker and re-raised here.
fn dispatch(
    count: usize,
    task: &(dyn Fn(usize) + Sync),
    run: impl FnOnce(u32, Task, *mut c_void) -> bool,
) -> bool {
    struct Data<'a> {
        task: &'a (dyn Fn(usize) + Sync),
        panicked: AtomicBool,
    }
    unsafe extern "C" fn trampoline(data: *mut c_void, index: u32) {
        let data = unsafe { &*(data as *const Data) };
        if catch_unwind(AssertUnwindSafe(|| (data.task)(index as usize))).is_err() {
            data.panicked.store(true, Relaxed);
        }
    }
    let data = Data {
        task,
        panicked: AtomicBool::new(false),
    };
    let ran = run(
        count as u32,
        trampoline,
        &data as *const Data as *mut c_void,
    );
    if ran && data.panicked.load(Relaxed) {
        panic!("a parallel task panicked");
    }
    ran
}

pub(crate) fn run(executor: Option<&Executor>, count: usize, task: &(dyn Fn(usize) + Sync)) {
    if count == 0 {
        return;
    }
    if count == 1 {
        return task(0);
    }
    if let Some(executor) = executor
        && dispatch(count, task, |n, t, d| unsafe {
            (executor.run)(executor.ctx, n, t, d)
        })
    {
        return;
    }
    // Only an already-resolved Runtime: resolving it may block (main thread only).
    if let Some(rt) = RUNTIME.get()
        && dispatch(count, task, |n, t, d| unsafe { (rt.run)(n, t, d) })
    {
        return;
    }
    (0..count).for_each(task);
}

#[cfg(windows)]
mod sys {
    use super::{RUNTIME_VERSION, RuntimeApi};
    use std::ffi::c_void;

    #[link(name = "avrt")]
    unsafe extern "system" {
        fn AvSetMmThreadCharacteristicsW(task: *const u16, index: *mut u32) -> *mut c_void;
        fn AvSetMmThreadPriority(handle: *mut c_void, priority: i32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32EnumProcessModules(
            process: *mut c_void,
            modules: *mut *mut c_void,
            bytes: u32,
            needed: *mut u32,
        ) -> i32;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn GetModuleHandleExW(flags: u32, address: *const u16, module: *mut *mut c_void) -> i32;
        fn VirtualQuery(address: *const c_void, buffer: *mut MemoryInfo, length: usize) -> usize;
    }

    #[repr(C)]
    struct MemoryInfo {
        base_address: *mut c_void,
        allocation_base: *mut c_void,
        allocation_protect: u32,
        #[cfg(target_pointer_width = "64")]
        partition_id: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        kind: u32,
    }

    const MEM_COMMIT: u32 = 0x1000;
    const MEM_IMAGE: u32 = 0x0100_0000;
    const GET_MODULE_HANDLE_EX_FLAG_PIN: u32 = 0x1;
    const GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT: u32 = 0x2;
    const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: u32 = 0x4;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// Committed memory of a loaded executable image (code or static data of a DLL in this process).
    fn in_image(address: *const c_void) -> bool {
        if address.is_null() {
            return false;
        }
        let mut info: MemoryInfo = unsafe { std::mem::zeroed() };
        let got = unsafe { VirtualQuery(address, &mut info, size_of::<MemoryInfo>()) };
        got != 0 && info.state == MEM_COMMIT && info.kind == MEM_IMAGE
    }

    fn module_of(address: *const c_void) -> *mut c_void {
        let mut module = std::ptr::null_mut();
        let flags =
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        unsafe { GetModuleHandleExW(flags, address as *const u16, &mut module) };
        module
    }

    fn pin(address: *const c_void) -> bool {
        let mut module = std::ptr::null_mut();
        unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                address as *const u16,
                &mut module,
            ) != 0
        }
    }

    /// Security hardening F-1 (2026-11-16): the Runtime is found among the modules LOADED IN THIS PROCESS, through
    /// their exported `ferritron_runtime_v2` (GetProcAddress) — no named mutex or shared memory that another
    /// process of the same logon session could create first to hang the host (an INFINITE wait) or to plant a
    /// pointer we would call. Whatever an export returns is accepted only if it and its `run` entry lie in a loaded
    /// image, and its version matches. Without one, this library's own Runtime is used (and offered to the others).
    pub fn find_or_publish(local: &'static RuntimeApi) -> &'static RuntimeApi {
        let own = module_of(local as *const RuntimeApi as *const c_void);
        let process = unsafe { GetCurrentProcess() };
        let mut modules: Vec<*mut c_void> = vec![std::ptr::null_mut(); 512];
        loop {
            let mut needed = 0u32;
            let bytes = (modules.len() * size_of::<*mut c_void>()) as u32;
            if unsafe { K32EnumProcessModules(process, modules.as_mut_ptr(), bytes, &mut needed) }
                == 0
            {
                modules.clear();
                break;
            }
            let count = needed as usize / size_of::<*mut c_void>();
            if count > modules.len() && count <= 8192 {
                modules.resize(count, std::ptr::null_mut());
                continue;
            }
            modules.truncate(count.min(modules.len()));
            break;
        }
        for module in modules {
            if module.is_null() || module == own {
                continue;
            }
            let entry =
                unsafe { GetProcAddress(module, c"ferritron_runtime_v2".as_ptr() as *const u8) };
            if entry.is_null() || !in_image(entry) {
                continue;
            }
            let entry: extern "C" fn() -> *const c_void = unsafe { std::mem::transmute(entry) };
            let api = entry() as *const RuntimeApi;
            if !in_image(api as *const c_void) {
                continue;
            }
            let found = unsafe { &*api };
            if found.version != RUNTIME_VERSION
                || (found.struct_size as usize) < size_of::<RuntimeApi>()
                || !in_image(found.run as *const c_void)
            {
                continue;
            }
            // Another vendor's Runtime is not ours to use.
            if !in_image(found.vendor as *const c_void)
                || unsafe { (found.vendor)() } != super::vendor_key()
            {
                continue;
            }
            // Keep the owner's code loaded for as long as we may call into it.
            if !pin(api as *const c_void) {
                continue;
            }
            return found;
        }
        // Others will call into this library's Runtime: keep it loaded.
        if !pin(local as *const RuntimeApi as *const c_void) {
            return local;
        }
        local
    }

    pub fn set_workgroup(_workgroup: *mut c_void) {}

    /// Audio Workgroups are macOS only.
    #[derive(Default)]
    pub struct Member(());

    impl Member {
        pub fn follow(&mut self) {}
    }

    /// Registers the worker with MMCSS as "Pro Audio", like host audio threads.
    pub fn raise_priority() {
        let task = wide("Pro Audio");
        let mut index = 0;
        unsafe {
            let handle = AvSetMmThreadCharacteristicsW(task.as_ptr(), &mut index);
            if !handle.is_null() {
                AvSetMmThreadPriority(handle, 1 /* AVRT_PRIORITY_HIGH */);
            }
        }
    }
}

#[cfg(unix)]
mod sys {
    use super::{RUNTIME_VERSION, RuntimeApi};
    use std::ffi::c_void;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering::SeqCst;

    /// Whether `api` is a live Runtime table in this process: a stale slot
    /// (left by a crashed process with the same ID) points nowhere.
    fn valid(api: *const RuntimeApi) -> bool {
        let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
        if api.is_null() || unsafe { libc::dladdr(api as *const c_void, &mut info) } == 0 {
            return false;
        }
        let api = unsafe { &*api };
        api.version == RUNTIME_VERSION
            && api.struct_size as usize >= size_of::<RuntimeApi>()
            && unsafe { libc::dladdr(api.run as *const c_void, &mut info) } != 0
            && unsafe { libc::dladdr(api.vendor as *const c_void, &mut info) } != 0
            && unsafe { (api.vendor)() } == super::vendor_key()
    }

    /// Looks up the process's Runtime in a process-local named shared memory
    /// slot, claiming it for `local` when it is empty. The publishing library
    /// pins itself so the code others call into stays loaded.
    pub fn find_or_publish(local: &'static RuntimeApi) -> &'static RuntimeApi {
        // One slot per vendor: libraries of other vendors never see this one.
        let key = format!(
            "v{RUNTIME_VERSION}-{:016x}-{}",
            super::vendor_key(),
            std::process::id()
        );
        let Ok(map) = crate::shmem::Mapping::open(
            &crate::shmem::name_for("runtime", &key),
            size_of::<usize>(),
        ) else {
            return local;
        };
        let slot = unsafe { &*(map.data() as *const AtomicUsize) };
        std::mem::forget(map); // the slot must outlive this call
        let mine = local as *const RuntimeApi as usize;
        loop {
            let existing = slot.load(SeqCst);
            if existing != 0 && valid(existing as *const RuntimeApi) {
                return unsafe { &*(existing as *const RuntimeApi) };
            }
            if !crate::os_module::pin_current_module() {
                return local; // cannot pin: do not let others depend on us
            }
            if slot
                .compare_exchange(existing, mine, SeqCst, SeqCst)
                .is_ok()
            {
                return local;
            }
        }
    }

    #[cfg(target_vendor = "apple")]
    mod apple {
        use std::ffi::c_void;
        use std::sync::Mutex;

        #[repr(C)]
        struct TimeConstraint {
            period: u32,
            computation: u32,
            constraint: u32,
            preemptible: i32,
        }

        #[repr(C)]
        struct Timebase {
            numer: u32,
            denom: u32,
        }

        /// `os_workgroup_join_token_s` (40 bytes), with room to spare.
        #[repr(C, align(8))]
        pub struct Token([u8; 64]);

        unsafe extern "C" {
            fn pthread_mach_thread_np(thread: libc::pthread_t) -> u32;
            fn thread_policy_set(
                thread: u32,
                flavor: i32,
                policy: *const TimeConstraint,
                count: u32,
            ) -> i32;
            fn mach_timebase_info(info: *mut Timebase) -> i32;
            fn os_retain(object: *mut c_void) -> *mut c_void;
            fn os_release(object: *mut c_void);
            fn os_workgroup_join(workgroup: *mut c_void, token: *mut Token) -> i32;
            fn os_workgroup_leave(workgroup: *mut c_void, token: *mut Token);
        }

        const THREAD_TIME_CONSTRAINT_POLICY: i32 = 2;

        /// A real-time policy like audio threads': about 1 ms of work every
        /// 2.9 ms (128 frames at 44.1 kHz), preemptible.
        pub fn raise_priority() {
            let mut timebase = Timebase { numer: 0, denom: 0 };
            unsafe { mach_timebase_info(&mut timebase) };
            if timebase.numer == 0 {
                return;
            }
            let ticks = |ns: u64| (ns * timebase.denom as u64 / timebase.numer as u64) as u32;
            let policy = TimeConstraint {
                period: ticks(2_900_000),
                computation: ticks(1_000_000),
                constraint: ticks(2_900_000),
                preemptible: 1,
            };
            unsafe {
                thread_policy_set(
                    pthread_mach_thread_np(libc::pthread_self()),
                    THREAD_TIME_CONSTRAINT_POLICY,
                    &policy,
                    4,
                )
            };
        }

        /// The workgroup workers should be in (retained), and a version
        /// number so workers notice changes cheaply.
        static WORKGROUP: Mutex<(usize, u64)> = Mutex::new((0, 0));

        pub fn set_workgroup(workgroup: *mut c_void) {
            let mut current = WORKGROUP
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if current.0 == workgroup as usize {
                return;
            }
            if !workgroup.is_null() {
                unsafe { os_retain(workgroup) };
            }
            if current.0 != 0 {
                unsafe { os_release(current.0 as *mut c_void) };
            }
            *current = (workgroup as usize, current.1 + 1);
        }

        /// A worker's membership in the host's workgroup.
        pub struct Member {
            version: u64,
            joined: *mut c_void,
            token: Token,
        }

        impl Default for Member {
            fn default() -> Self {
                Self {
                    version: 0,
                    joined: std::ptr::null_mut(),
                    token: Token([0; 64]),
                }
            }
        }

        impl Member {
            /// Joins the current workgroup (leaving an earlier one). Called
            /// before each job; only locks when the workgroup changed.
            pub fn follow(&mut self) {
                let Ok(current) = WORKGROUP.try_lock() else {
                    return;
                };
                if current.1 == self.version {
                    return;
                }
                self.leave();
                self.version = current.1;
                let workgroup = current.0 as *mut c_void;
                if !workgroup.is_null()
                    && unsafe { os_workgroup_join(workgroup, &mut self.token) } == 0
                {
                    unsafe { os_retain(workgroup) };
                    self.joined = workgroup;
                }
            }

            fn leave(&mut self) {
                if !self.joined.is_null() {
                    unsafe {
                        os_workgroup_leave(self.joined, &mut self.token);
                        os_release(self.joined);
                    }
                    self.joined = std::ptr::null_mut();
                }
            }
        }

        impl Drop for Member {
            fn drop(&mut self) {
                self.leave();
            }
        }
    }

    #[cfg(target_vendor = "apple")]
    pub use apple::{Member, raise_priority, set_workgroup};

    #[cfg(not(target_vendor = "apple"))]
    pub fn raise_priority() {}

    #[cfg(not(target_vendor = "apple"))]
    pub fn set_workgroup(_workgroup: *mut c_void) {}

    #[cfg(not(target_vendor = "apple"))]
    #[derive(Default)]
    pub struct Member(());

    #[cfg(not(target_vendor = "apple"))]
    impl Member {
        pub fn follow(&mut self) {}
    }
}

#[cfg(not(any(windows, unix)))]
mod sys {
    use super::RuntimeApi;
    use std::ffi::c_void;

    pub fn find_or_publish(local: &'static RuntimeApi) -> &'static RuntimeApi {
        local
    }

    pub fn raise_priority() {}

    pub fn set_workgroup(_workgroup: *mut c_void) {}

    #[derive(Default)]
    pub struct Member(());

    impl Member {
        pub fn follow(&mut self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    // The pool is global; run the pool tests one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    /// 2.1: Runtimes are shared per vendor. Keys differ between vendors, are never 0 (0 means
    /// "not known yet"), and the table carries this library's key.
    #[test]
    fn runtime_vendor_keys() {
        assert_ne!(vendor_hash("Ztraqto"), vendor_hash("Other Audio"));
        assert_eq!(vendor_hash("Ztraqto"), vendor_hash("Ztraqto"));
        assert_ne!(vendor_hash(""), 0);
        // Other tests of this process may have created instances (which set the vendor) first.
        set_vendor("Ztraqto");
        let first = vendor_key();
        set_vendor("Someone Else"); // the first call wins
        assert_eq!(vendor_key(), first);
        assert_ne!(first, vendor_hash("Someone Else"));
        assert_eq!(unsafe { (LOCAL_RUNTIME.vendor)() }, first);
        assert_eq!(LOCAL_RUNTIME.version, 2);
    }

    /// F-1: a named mutex held by someone else and a planted shared-memory pointer (the objects the old lookup
    /// used) neither block the lookup nor get called.
    #[cfg(windows)]
    #[test]
    fn runtime_lookup_ignores_named_objects_planted_by_others() {
        use std::ffi::c_void;
        unsafe extern "system" {
            fn CreateMutexW(
                attributes: *mut c_void,
                initial_owner: i32,
                name: *const u16,
            ) -> *mut c_void;
            fn CreateFileMappingW(
                file: *mut c_void,
                attributes: *mut c_void,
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
            fn GetCurrentProcessId() -> u32;
        }
        let wide = |s: String| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
        let pid = unsafe { GetCurrentProcessId() };
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let lock_name = wide(format!("Local\\ferritron-runtime-lock-{pid}"));
        std::thread::spawn(move || {
            let mutex = unsafe { CreateMutexW(std::ptr::null_mut(), 1, lock_name.as_ptr()) };
            ready_tx.send(!mutex.is_null()).unwrap();
            std::thread::park(); // holds it for the rest of the test run
        });
        assert!(ready_rx.recv().unwrap());
        let map_name = wide(format!("Local\\ferritron-runtime-v{RUNTIME_VERSION}-{pid}"));
        let mapping = unsafe {
            CreateFileMappingW(
                -1isize as *mut c_void,
                std::ptr::null_mut(),
                0x04,
                0,
                8,
                map_name.as_ptr(),
            )
        };
        assert!(!mapping.is_null());
        let slot = unsafe { MapViewOfFile(mapping, 0xF001F, 0, 0, 8) } as *mut usize;
        unsafe { *slot = 0x4141_4141 };
        let started = Instant::now();
        let found = sys::find_or_publish(&LOCAL_RUNTIME);
        assert!(started.elapsed() < Duration::from_secs(1));
        assert!(std::ptr::eq(found, &LOCAL_RUNTIME));
    }

    #[test]
    fn every_task_runs_exactly_once_on_the_pool() {
        let _serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
        acquire();
        let hits: Vec<AtomicU32> = (0..1000).map(|_| AtomicU32::new(0)).collect();
        for _ in 0..200 {
            run(None, hits.len(), &|i| {
                hits[i].fetch_add(1, Relaxed);
            });
        }
        assert!(hits.iter().all(|h| h.load(Relaxed) == 200));
        release();
        assert!(
            SHARED.load(SeqCst).is_null(),
            "pool stopped after its last user"
        );
    }

    #[test]
    fn works_without_a_pool_and_from_many_threads_at_once() {
        let _serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
        let sum = AtomicU32::new(0);
        run(None, 10, &|i| {
            sum.fetch_add(i as u32, Relaxed);
        });
        assert_eq!(sum.load(Relaxed), 45);

        acquire();
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    for _ in 0..100 {
                        let local = AtomicU32::new(0);
                        run(None, 64, &|_| {
                            local.fetch_add(1, Relaxed);
                        });
                        assert_eq!(local.load(Relaxed), 64); // busy pool -> inline, still complete
                    }
                });
            }
        });
        release();
    }

    /// A fake host pool: runs the tasks on scoped threads and counts its calls.
    struct FakeHost {
        calls: AtomicU32,
        accept: bool,
    }

    unsafe extern "C" fn fake_run(
        ctx: *mut c_void,
        count: u32,
        task: unsafe extern "C" fn(*mut c_void, u32),
        data: *mut c_void,
    ) -> bool {
        let host = unsafe { &*(ctx as *const FakeHost) };
        host.calls.fetch_add(1, Relaxed);
        if !host.accept {
            return false;
        }
        struct Data(*mut c_void);
        unsafe impl Sync for Data {}
        let data = Data(data);
        std::thread::scope(|s| {
            for i in 0..count {
                let data = &data;
                s.spawn(move || unsafe { task(data.0, i) });
            }
        });
        true
    }

    #[test]
    fn the_host_pool_is_preferred_and_declining_falls_back() {
        let _serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
        for accept in [true, false] {
            let host = FakeHost {
                calls: AtomicU32::new(0),
                accept,
            };
            let executor = Executor {
                ctx: &host as *const FakeHost as *mut c_void,
                run: fake_run,
            };
            let hits: Vec<AtomicU32> = (0..16).map(|_| AtomicU32::new(0)).collect();
            run(Some(&executor), hits.len(), &|i| {
                hits[i].fetch_add(1, Relaxed);
            });
            assert_eq!(
                host.calls.load(Relaxed),
                1,
                "host asked once (accept = {accept})"
            );
            assert!(
                hits.iter().all(|h| h.load(Relaxed) == 1),
                "every task ran once (accept = {accept})"
            );
        }
    }

    #[test]
    fn task_panics_reach_the_caller() {
        let _serial = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
        acquire();
        let result = catch_unwind(|| run(None, 8, &|i| assert!(i != 5, "boom")));
        assert!(result.is_err());
        // The pool keeps working afterwards.
        let n = AtomicU32::new(0);
        run(None, 8, &|_| {
            n.fetch_add(1, Relaxed);
        });
        assert_eq!(n.load(Relaxed), 8);
        release();
    }
}

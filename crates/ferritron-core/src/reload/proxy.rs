//! The hot-reload proxy: an ABI function table that forwards every call to
//! the latest loaded copy of the plugin library.
//!
//! Concurrency:
//! - `[main]` calls and reloads serialize on `Global::state`.
//! - `[any]`/`[audio]` calls never lock. They register in `READERS` while
//!   they use a library, and a reload swaps pointers first and then waits
//!   until `READERS` drops to zero before freeing anything old.

use super::MARKER_SUFFIX;
use crate::abi::{
    ABI_VERSION, DescribeApi, EXT_DESCRIBE, EXT_EDITOR_SIZE, EXT_HOST, EXT_HOST2, EXT_LATENCY,
    EXT_LAYOUT, EXT_MAIN, EXT_RENDER, EXT_ROLE, EXT_SLEEP, EXT_TRACK, EXT_VIEW, EXT_VIEW_ASPECT,
    EXT_VIEW_LIMITS, EXT_VOICES, EditorSizeApi, FerritronStr, HostApi, HostApi2, LatencyApi,
    LayoutApi, MainApi, ParamInfoC, PluginApi, RenderApi, RoleApi, SleepApi, TAIL_UNKNOWN,
    TrackApi, ViewApi, ViewHost, ViewLimits, ViewLimitsApi, VoicesApi,
};
use crate::abi::{EXT_PARAM_LABELS, ParamLabelsApi};
use crate::instance::{HostCallbacks, HostCallbacks2, TrackInfoC};
use crate::os_module::{Library, current_module_path};
use std::ffi::CStr;
use std::ffi::c_void;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

const POLL: Duration = Duration::from_millis(250);

/// One loaded plugin library. `library` is `None` for the code built into the
/// bundle itself, used when the watched library cannot be loaded.
struct Loaded {
    api: &'static PluginApi,
    library: Option<Library>,
}

/// One plugin instance living in a loaded library.
struct Slot {
    loaded: Arc<Loaded>,
    core: *mut c_void,
}

impl Drop for Slot {
    fn drop(&mut self) {
        unsafe { (self.loaded.api.destroy)(self.core) };
    }
}

/// What the host sees as one instance; its slot is replaced on reload.
struct Proxy {
    slot: AtomicPtr<Slot>,
    /// Last `activate` arguments, replayed on new instances.
    setup: Mutex<Option<(f64, u32)>>,
    /// Offline rendering, as last told by the shim; new code inherits it.
    offline: AtomicBool,
    /// What the shim told the instance through extensions, told again to the instance that
    /// replaces it on reload. Written on the main thread under `Global::state`.
    told: Mutex<Told>,
}

/// The shim's settings of one instance (see `Proxy::told`).
#[derive(Default)]
struct Told {
    role: Option<u32>,
    host: Option<HostCallbacks>,
    host2: Option<HostCallbacks2>,
    track_name: Option<String>,
    /// The track info with its name kept apart (`TrackInfoC::name` points into the shim's memory).
    track: Option<(TrackInfoC, String)>,
    layout: Option<Vec<u32>>,
}

// SAFETY: the callbacks are the shim's, callable from any thread (see `HostCallbacks`); the
// track info's name pointer is replaced by the kept copy before use.
unsafe impl Send for Told {}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some(Stamp {
        len: meta.len(),
        modified: meta.modified().ok()?,
    })
}

struct Watcher {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

#[derive(Default)]
struct State {
    latest: Option<Arc<Loaded>>,
    /// Kept for one more generation: strings returned by `param_info` point
    /// into it and may still be read by the shim.
    previous: Option<Arc<Loaded>>,
    stamp: Option<Stamp>,
    proxies: Vec<Weak<Proxy>>,
    watcher: Option<Watcher>,
    generation: u32,
}

struct Global {
    /// The plugin built into the bundle binary the host loaded.
    original: &'static PluginApi,
    /// The library cargo writes, e.g. `target/debug/gain.dll`.
    library: PathBuf,
    temp_dir: PathBuf,
    log: PathBuf,
    state: Mutex<State>,
}

static GLOBAL: OnceLock<Option<Global>> = OnceLock::new();
static PROXY_API: OnceLock<PluginApi> = OnceLock::new();
/// API of the latest library, for the ABI functions without an instance.
static LATEST_API: AtomicPtr<PluginApi> = AtomicPtr::new(std::ptr::null_mut());
static READERS: AtomicUsize = AtomicUsize::new(0);

struct Reading;

impl Reading {
    fn enter() -> Self {
        READERS.fetch_add(1, SeqCst);
        Reading
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        READERS.fetch_sub(1, SeqCst);
    }
}

fn wait_for_readers() {
    while READERS.load(SeqCst) != 0 {
        std::thread::yield_now();
    }
}

/// Activates the proxy if this module is part of a dev bundle.
pub fn install(original: &'static PluginApi) -> Option<&'static PluginApi> {
    GLOBAL.get_or_init(|| discover(original)).as_ref()?;
    // Own the shared Runtime here, in the library the host loaded, so that
    // temporary copies loaded for reloading never have to stay pinned. It is
    // shared per vendor: say which one first.
    if let Some(vendor) = unsafe { original.info.as_ref().and_then(|i| i.vendor.to_str()) } {
        crate::parallel::set_vendor(vendor);
    }
    crate::parallel::register();
    Some(PROXY_API.get_or_init(|| table(original)))
}

fn discover(original: &'static PluginApi) -> Option<Global> {
    let module = current_module_path()?;
    let mut marker = module.into_os_string();
    marker.push(MARKER_SUFFIX);
    let library = PathBuf::from(std::fs::read_to_string(marker).ok()?.trim());
    // Copies of the library are loaded from here: a folder only this user can write to.
    let temp_dir = crate::util::private_temp_dir("ferritron-hot-reload").ok()?;
    let stem = library.file_stem()?.to_string_lossy().into_owned();
    let global = Global {
        original,
        log: temp_dir.join(format!("{stem}.log")),
        library,
        temp_dir,
        state: Mutex::default(),
    };
    global.log(&format!(
        "hot reload enabled, watching {}",
        global.library.display()
    ));
    Some(global)
}

fn global() -> &'static Global {
    GLOBAL
        .get()
        .and_then(Option::as_ref)
        .expect("proxy used before install")
}

impl Global {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn log(&self, message: &str) {
        let secs = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
        {
            let _ = writeln!(file, "[{secs}] {message}");
        }
    }

    /// Loads a fresh copy of the watched library and checks it is this plugin.
    fn load(&self, generation: u32) -> Result<Arc<Loaded>, LoadError> {
        let stem = self
            .library
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = self
            .library
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        let copy = self
            .temp_dir
            .join(format!("{stem}-{}-{generation}.{ext}", std::process::id()));
        let library = Library::load_copy(&self.library, copy).map_err(LoadError::Transient)?;
        let entry = library.symbol(c"ferritron_plugin_entry");
        if entry.is_null() {
            return Err(LoadError::Invalid(
                "library does not export ferritron_plugin_entry".into(),
            ));
        }
        let entry: unsafe extern "C" fn() -> *const PluginApi =
            unsafe { std::mem::transmute(entry) };
        let api = unsafe { entry().as_ref() }
            .ok_or_else(|| LoadError::Invalid("plugin entry returned null".into()))?;
        // SAFETY: the table stays valid while `library` is loaded, and `Loaded` owns both.
        let api: &'static PluginApi = unsafe { &*(api as *const PluginApi) };
        if api.abi_version != ABI_VERSION || (api.struct_size as usize) < size_of::<PluginApi>() {
            return Err(LoadError::Invalid(
                "library was built with an incompatible Ferritron version".into(),
            ));
        }
        let class_id = |a: &PluginApi| unsafe { (*a.info).class_id };
        if class_id(api) != class_id(self.original) {
            return Err(LoadError::Invalid(
                "library is a different plugin (plugin.id changed?)".into(),
            ));
        }
        Ok(Arc::new(Loaded {
            api,
            library: Some(library),
        }))
    }
}

enum LoadError {
    /// May succeed on the next attempt (e.g. the linker still holds the file).
    Transient(String),
    Invalid(String),
}

impl LoadError {
    fn message(&self) -> &str {
        match self {
            LoadError::Transient(m) | LoadError::Invalid(m) => m,
        }
    }
}

fn latest_api() -> &'static PluginApi {
    let api = LATEST_API.load(SeqCst);
    if api.is_null() {
        global().original
    } else {
        unsafe { &*api }
    }
}

fn param_ids(api: &PluginApi) -> Vec<u32> {
    let mut info = ParamInfoC {
        id: 0,
        name: FerritronStr::new(""),
        unit: FerritronStr::new(""),
        step_count: 0,
        default_normalized: 0.0,
        flags: 0,
    };
    (0..unsafe { (api.param_count)() })
        .filter_map(|i| unsafe { (api.param_info)(i, &mut info) }.then_some(info.id))
        .collect()
}

/// Creates an instance in `to` that continues where `old` is.
fn migrate(old: &Slot, to: &Arc<Loaded>, proxy: &Proxy) -> Option<*mut c_void> {
    let (from, api) = (old.loaded.api, to.api);
    let setup = *proxy.setup.lock().unwrap_or_else(PoisonError::into_inner);
    let offline = proxy.offline.load(SeqCst);
    unsafe {
        let core = (api.create)();
        if core.is_null() {
            return None;
        }
        tell(
            api,
            core,
            &proxy.told.lock().unwrap_or_else(PoisonError::into_inner),
        );
        let size = (from.save_state)(old.core, std::ptr::null_mut(), 0);
        let mut state = vec![0u8; size as usize];
        (from.save_state)(old.core, state.as_mut_ptr(), size);
        (api.load_state)(core, state.as_ptr(), size);
        if let Some(render) =
            ((api.get_extension)(EXT_RENDER.as_ptr()) as *const RenderApi).as_ref()
        {
            (render.set_offline)(core, offline);
        }
        if let Some((sample_rate, max_block)) = setup {
            (api.activate)(core, sample_rate, max_block);
        }
        // Automation may have moved parameters since the state was saved.
        let old_ids = param_ids(from);
        for id in param_ids(api).into_iter().filter(|id| old_ids.contains(id)) {
            (api.set_param)(core, id, (from.get_param)(old.core, id));
        }
        Some(core)
    }
}

fn reload(g: &Global, now: Stamp) {
    let mut st = g.lock();
    let loaded = match g.load(st.generation) {
        Ok(loaded) => loaded,
        Err(err) => {
            if matches!(err, LoadError::Invalid(_)) {
                st.stamp = Some(now); // wait for the next build instead of retrying
            }
            g.log(&format!("reload skipped: {}", err.message()));
            return;
        }
    };
    st.generation += 1;

    let proxies: Vec<Arc<Proxy>> = st.proxies.iter().filter_map(Weak::upgrade).collect();
    let mut retired = Vec::new();
    for proxy in &proxies {
        let old = unsafe { &*proxy.slot.load(SeqCst) };
        match migrate(old, &loaded, proxy) {
            Some(core) => {
                let slot = Box::into_raw(Box::new(Slot { loaded: loaded.clone(), core }));
                retired.push(proxy.slot.swap(slot, SeqCst));
            }
            None => g.log("an instance could not be created in the new library; it keeps running the old code"),
        }
    }
    let params_changed = param_ids(latest_api()) != param_ids(loaded.api);
    LATEST_API.store(loaded.api as *const PluginApi as *mut PluginApi, SeqCst);
    let replaced = st.latest.replace(loaded);
    let expired = std::mem::replace(&mut st.previous, replaced);
    st.stamp = Some(now);
    let generation = st.generation;
    wait_for_readers();
    drop(st);

    // Nothing can reach the old instances any more.
    for slot in retired {
        drop(unsafe { Box::from_raw(slot) });
    }
    drop(expired);
    g.log(&format!(
        "reloaded (generation {generation}, {} instance(s))",
        proxies.len()
    ));
    if params_changed {
        g.log("the parameter list changed: re-insert the plugin in the host to see the new parameters");
    }
}

fn watch(stop: Arc<AtomicBool>) {
    let g = global();
    let mut previous_poll = None;
    while !stop.load(SeqCst) {
        std::thread::sleep(POLL);
        let Some(now) = stamp(&g.library) else {
            continue;
        };
        if Some(now) == g.lock().stamp {
            continue;
        }
        // Only reload once the file stopped changing: the linker may still be writing.
        if previous_poll != Some(now) {
            previous_poll = Some(now);
            continue;
        }
        reload(g, now);
    }
}

fn table(original: &'static PluginApi) -> PluginApi {
    PluginApi {
        struct_size: size_of::<PluginApi>() as u32,
        abi_version: ABI_VERSION,
        info: original.info,
        create,
        destroy,
        param_count,
        param_info,
        get_param,
        set_param,
        to_plain,
        to_normalized,
        format_param,
        parse_param,
        activate,
        process,
        save_state,
        load_state,
        get_extension,
        reset,
    }
}

/// A view opened from one loaded library, which stays loaded until the view closes.
/// Editors show the code that was current when they were opened.
struct ProxyView {
    loaded: Arc<Loaded>,
    api: &'static ViewApi,
    view: *mut c_void,
}

fn view_of(loaded: &Loaded) -> Option<&'static ViewApi> {
    unsafe { ((loaded.api.get_extension)(EXT_VIEW.as_ptr()) as *const ViewApi).as_ref() }
}

static PROXY_VIEW: OnceLock<ViewApi> = OnceLock::new();

static PROXY_LATENCY: LatencyApi = LatencyApi { get: proxy_latency };
static PROXY_RENDER: RenderApi = RenderApi {
    set_offline: proxy_set_offline,
};

unsafe extern "C" fn proxy_set_offline(ptr: *mut c_void, offline: bool) {
    let proxy = unsafe { &*(ptr as *const Proxy) };
    proxy.offline.store(offline, SeqCst);
    unsafe {
        with_slot(ptr, |s| {
            if let Some(render) =
                ((s.loaded.api.get_extension)(EXT_RENDER.as_ptr()) as *const RenderApi).as_ref()
            {
                (render.set_offline)(s.core, offline);
            }
        })
    }
}

/// The latency of the code an instance currently runs.
unsafe extern "C" fn proxy_latency(ptr: *mut c_void) -> u32 {
    unsafe {
        with_slot(
            ptr,
            |s| match ((s.loaded.api.get_extension)(EXT_LATENCY.as_ptr()) as *const LatencyApi)
                .as_ref()
            {
                Some(latency) => (latency.get)(s.core),
                None => 0,
            },
        )
    }
}

/// How the proxy answers each extension (a test checks that every extension of `abi` is
/// listed). `Forward`: answered with the proxy's own table while the latest library has the
/// extension; each call goes to the code the instance currently runs.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const PROXY_EXTENSIONS: &[(&CStr, crate::abi::Coverage)] = {
    use crate::abi::Coverage::{Forward, Unsupported};
    &[
        (EXT_VIEW, Forward),
        (EXT_VIEW_ASPECT, Forward),
        (EXT_VIEW_LIMITS, Forward),
        (EXT_LATENCY, Forward),
        (EXT_RENDER, Forward),
        (EXT_HOST, Forward),
        (EXT_EDITOR_SIZE, Forward),
        (
            crate::abi::EXT_ARA,
            Unsupported(
                "ARA documents keep pointers into the plugin library, which a reload unloads",
            ),
        ),
        (EXT_SLEEP, Forward),
        (EXT_HOST2, Forward),
        (EXT_TRACK, Forward),
        (EXT_MAIN, Forward),
        (EXT_LAYOUT, Forward),
        (EXT_VOICES, Forward),
        (EXT_ROLE, Forward),
        (EXT_DESCRIBE, Forward),
        (crate::abi::EXT_PARAM_LABELS, Forward),
    ]
};

/// An extension of a loaded library.
unsafe fn ext_of<T>(api: &PluginApi, id: &CStr) -> Option<&'static T> {
    unsafe { ((api.get_extension)(id.as_ptr()) as *const T).as_ref() }
}

/// Runs `f` with the extension `id` of the code the instance currently runs, or returns `default`.
unsafe fn with_ext<T: 'static, R>(
    ptr: *mut c_void,
    id: &CStr,
    default: R,
    f: impl FnOnce(&T, *mut c_void) -> R,
) -> R {
    unsafe {
        with_slot(ptr, |s| match ext_of::<T>(s.loaded.api, id) {
            Some(t) => f(t, s.core),
            None => default,
        })
    }
}

/// Tells a new instance what the shim told the one it replaces (the role first: it decides
/// what the instance registers).
unsafe fn tell(api: &PluginApi, core: *mut c_void, told: &Told) {
    unsafe {
        if let (Some(role), Some(ext)) = (told.role, ext_of::<RoleApi>(api, EXT_ROLE)) {
            (ext.set_role)(core, role);
        }
        if let (Some(host), Some(ext)) = (&told.host, ext_of::<HostApi>(api, EXT_HOST)) {
            (ext.attach)(core, host);
        }
        if let (Some(host), Some(ext)) = (&told.host2, ext_of::<HostApi2>(api, EXT_HOST2)) {
            (ext.attach)(core, host);
        }
        if let (Some(name), Some(ext)) = (&told.track_name, ext_of::<HostApi>(api, EXT_HOST)) {
            (ext.set_track_name)(
                core,
                FerritronStr {
                    ptr: name.as_ptr(),
                    len: name.len() as u32,
                },
            );
        }
        if let (Some((info, name)), Some(ext)) = (&told.track, ext_of::<TrackApi>(api, EXT_TRACK)) {
            let info = TrackInfoC {
                name: FerritronStr {
                    ptr: name.as_ptr(),
                    len: name.len() as u32,
                },
                ..*info
            };
            (ext.set_track_info)(core, &info);
        }
        if let (Some(speakers), Some(ext)) = (&told.layout, ext_of::<LayoutApi>(api, EXT_LAYOUT)) {
            (ext.set)(core, speakers.as_ptr(), speakers.len() as u32);
        }
    }
}

/// Records a setting of the shim (main thread, serialized with reloads) and passes it on.
unsafe fn remember<T: 'static>(
    ptr: *mut c_void,
    id: &CStr,
    record: impl FnOnce(&mut Told),
    f: impl FnOnce(&T, *mut c_void),
) {
    let _st = global().lock();
    let proxy = unsafe { &*(ptr as *const Proxy) };
    record(&mut proxy.told.lock().unwrap_or_else(PoisonError::into_inner));
    unsafe { with_ext(ptr, id, (), f) }
}

unsafe extern "C" fn proxy_set_role(ptr: *mut c_void, role: u32) {
    unsafe {
        remember::<RoleApi>(
            ptr,
            EXT_ROLE,
            |t| t.role = Some(role),
            |e, core| (e.set_role)(core, role),
        )
    }
}

unsafe extern "C" fn proxy_attach(ptr: *mut c_void, host: *const HostCallbacks) {
    let Some(host) = (unsafe { host.as_ref() }).copied() else {
        return;
    };
    unsafe {
        remember::<HostApi>(
            ptr,
            EXT_HOST,
            |t| t.host = Some(host),
            |e, core| (e.attach)(core, &host),
        )
    }
}

unsafe extern "C" fn proxy_set_track_name(ptr: *mut c_void, name: FerritronStr) {
    let text = unsafe { name.to_str() }.unwrap_or_default().to_owned();
    unsafe {
        remember::<HostApi>(
            ptr,
            EXT_HOST,
            |t| t.track_name = Some(text),
            |e, core| (e.set_track_name)(core, name),
        )
    }
}

unsafe extern "C" fn proxy_attach2(ptr: *mut c_void, host: *const HostCallbacks2) {
    let Some(host) = (unsafe { host.as_ref() }).copied() else {
        return;
    };
    unsafe {
        remember::<HostApi2>(
            ptr,
            EXT_HOST2,
            |t| t.host2 = Some(host),
            |e, core| (e.attach)(core, &host),
        )
    }
}

unsafe extern "C" fn proxy_set_track_info(ptr: *mut c_void, info: *const TrackInfoC) {
    let Some(info) = (unsafe { info.as_ref() }).copied() else {
        return;
    };
    let name = unsafe { info.name.to_str() }.unwrap_or_default().to_owned();
    unsafe {
        remember::<TrackApi>(
            ptr,
            EXT_TRACK,
            |t| t.track = Some((info, name)),
            |e, core| (e.set_track_info)(core, &info),
        )
    }
}

unsafe extern "C" fn proxy_set_layout(ptr: *mut c_void, speakers: *const u32, n: u32) {
    let list = if speakers.is_null() {
        Vec::new()
    } else {
        unsafe { std::slice::from_raw_parts(speakers, n as usize) }.to_vec()
    };
    unsafe {
        remember::<LayoutApi>(
            ptr,
            EXT_LAYOUT,
            |t| t.layout = Some(list),
            |e, core| (e.set)(core, speakers, n),
        )
    }
}

unsafe extern "C" fn proxy_take_requests(ptr: *mut c_void) -> u32 {
    unsafe { with_ext::<MainApi, _>(ptr, EXT_MAIN, 0, |e, core| (e.take_requests)(core)) }
}

unsafe extern "C" fn proxy_pending(ptr: *mut c_void) -> bool {
    unsafe { with_ext::<MainApi, _>(ptr, EXT_MAIN, false, |e, core| (e.pending)(core)) }
}

unsafe extern "C" fn proxy_tail(ptr: *mut c_void) -> u32 {
    unsafe { with_ext::<SleepApi, _>(ptr, EXT_SLEEP, TAIL_UNKNOWN, |e, core| (e.tail)(core)) }
}

unsafe extern "C" fn proxy_capacity(ptr: *mut c_void) -> u32 {
    unsafe { with_ext::<VoicesApi, _>(ptr, EXT_VOICES, 0, |e, core| (e.capacity)(core)) }
}

unsafe extern "C" fn proxy_get_editor_size(
    ptr: *mut c_void,
    width: *mut u32,
    height: *mut u32,
) -> bool {
    unsafe {
        with_ext::<EditorSizeApi, _>(ptr, EXT_EDITOR_SIZE, false, |e, core| {
            (e.get)(core, width, height)
        })
    }
}

unsafe extern "C" fn proxy_set_editor_size(ptr: *mut c_void, width: u32, height: u32) {
    unsafe {
        with_ext::<EditorSizeApi, _>(ptr, EXT_EDITOR_SIZE, (), |e, core| {
            (e.set)(core, width, height)
        })
    }
}

unsafe extern "C" fn proxy_label_name(ptr: *mut c_void, id: u32, buf: *mut u8, cap: u32) -> i32 {
    unsafe {
        with_ext::<ParamLabelsApi, _>(ptr, EXT_PARAM_LABELS, -1, |e, core| {
            (e.name)(core, id, buf, cap)
        })
    }
}

unsafe extern "C" fn proxy_label_flags(ptr: *mut c_void, id: u32) -> u32 {
    unsafe {
        with_ext::<ParamLabelsApi, _>(ptr, EXT_PARAM_LABELS, 0, |e, core| (e.flags)(core, id))
    }
}

unsafe extern "C" fn proxy_label_format(
    ptr: *mut c_void,
    id: u32,
    normalized: f64,
    buf: *mut u8,
    cap: u32,
) -> i32 {
    unsafe {
        with_ext::<ParamLabelsApi, _>(ptr, EXT_PARAM_LABELS, -1, |e, core| {
            (e.format)(core, id, normalized, buf, cap)
        })
    }
}

/// The description of the latest code (it has no instance).
unsafe extern "C" fn proxy_describe(buf: *mut u8, cap: u32) -> u32 {
    let _reading = Reading::enter();
    match unsafe { ext_of::<DescribeApi>(latest_api(), EXT_DESCRIBE) } {
        Some(e) => unsafe { (e.describe)(buf, cap) },
        None => 0,
    }
}

static PROXY_ROLE: RoleApi = RoleApi {
    struct_size: size_of::<RoleApi>() as u32,
    set_role: proxy_set_role,
};
static PROXY_HOST: HostApi = HostApi {
    attach: proxy_attach,
    set_track_name: proxy_set_track_name,
};
static PROXY_HOST2: HostApi2 = HostApi2 {
    attach: proxy_attach2,
};
static PROXY_TRACK: TrackApi = TrackApi {
    set_track_info: proxy_set_track_info,
};
static PROXY_LAYOUT: LayoutApi = LayoutApi {
    set: proxy_set_layout,
};
static PROXY_MAIN: MainApi = MainApi {
    take_requests: proxy_take_requests,
    pending: proxy_pending,
};
static PROXY_SLEEP: SleepApi = SleepApi { tail: proxy_tail };
static PROXY_VOICES: VoicesApi = VoicesApi {
    capacity: proxy_capacity,
};
static PROXY_EDITOR_SIZE: EditorSizeApi = EditorSizeApi {
    get: proxy_get_editor_size,
    set: proxy_set_editor_size,
};
static PROXY_DESCRIBE: DescribeApi = DescribeApi {
    describe: proxy_describe,
};
static PROXY_VIEW_LIMITS: ViewLimitsApi = ViewLimitsApi { get: view_limits };
static PROXY_LABELS: ParamLabelsApi = ParamLabelsApi {
    struct_size: size_of::<ParamLabelsApi>() as u32,
    name: proxy_label_name,
    flags: proxy_label_flags,
    format: proxy_label_format,
};

unsafe extern "C" fn get_extension(id: *const std::ffi::c_char) -> *const c_void {
    if id.is_null() {
        return std::ptr::null();
    }
    let id = unsafe { CStr::from_ptr(id) };
    let _reading = Reading::enter();
    // Offered while the latest code offers it.
    let latest = unsafe { (latest_api().get_extension)(id.as_ptr()) };
    if latest.is_null() {
        return std::ptr::null();
    }
    match id {
        id if id == EXT_MAIN => &PROXY_MAIN as *const MainApi as *const c_void,
        id if id == EXT_LATENCY => &PROXY_LATENCY as *const LatencyApi as *const c_void,
        id if id == EXT_RENDER => &PROXY_RENDER as *const RenderApi as *const c_void,
        id if id == EXT_SLEEP => &PROXY_SLEEP as *const SleepApi as *const c_void,
        id if id == EXT_HOST => &PROXY_HOST as *const HostApi as *const c_void,
        id if id == EXT_HOST2 => &PROXY_HOST2 as *const HostApi2 as *const c_void,
        id if id == EXT_TRACK => &PROXY_TRACK as *const TrackApi as *const c_void,
        id if id == EXT_LAYOUT => &PROXY_LAYOUT as *const LayoutApi as *const c_void,
        id if id == EXT_VOICES => &PROXY_VOICES as *const VoicesApi as *const c_void,
        id if id == EXT_ROLE => &PROXY_ROLE as *const RoleApi as *const c_void,
        id if id == EXT_DESCRIBE => &PROXY_DESCRIBE as *const DescribeApi as *const c_void,
        id if id == EXT_EDITOR_SIZE => &PROXY_EDITOR_SIZE as *const EditorSizeApi as *const c_void,
        id if id == EXT_VIEW_LIMITS => &PROXY_VIEW_LIMITS as *const ViewLimitsApi as *const c_void,
        id if id == EXT_PARAM_LABELS => &PROXY_LABELS as *const ParamLabelsApi as *const c_void,
        // The aspect extension hands out the editor's table for its ratio.
        id if id == EXT_VIEW || id == EXT_VIEW_ASPECT => {
            proxy_view(unsafe { &*(latest as *const ViewApi) }) as *const ViewApi as *const c_void
        }
        _ => std::ptr::null(),
    }
}

fn proxy_view(view: &ViewApi) -> &'static ViewApi {
    PROXY_VIEW.get_or_init(|| ViewApi {
        width: view.width,
        height: view.height,
        min_width: view.min_width,
        min_height: view.min_height,
        max_width: view.max_width,
        max_height: view.max_height,
        open: view_open,
        close: view_close,
        set_size: view_set_size,
    })
}

unsafe extern "C" fn view_open(
    parent: *mut c_void,
    host: *const ViewHost,
    width: u32,
    height: u32,
    scale: f64,
) -> *mut c_void {
    let st = global().lock();
    let Some(loaded) = st.latest.clone() else {
        return std::ptr::null_mut();
    };
    drop(st);
    let Some(api) = view_of(&loaded) else {
        return std::ptr::null_mut();
    };
    let view = unsafe { (api.open)(parent, host, width, height, scale) };
    if view.is_null() {
        return std::ptr::null_mut();
    }
    Box::into_raw(Box::new(ProxyView { loaded, api, view })).cast()
}

unsafe extern "C" fn view_set_size(ptr: *mut c_void, width: u32, height: u32, scale: f64) {
    if let Some(proxy) = unsafe { (ptr as *mut ProxyView).as_ref() } {
        unsafe { (proxy.api.set_size)(proxy.view, width, height, scale) };
    }
}

/// The limits of the editor a proxy view holds, asked of the library that made it.
unsafe extern "C" fn view_limits(ptr: *mut c_void, out: *mut ViewLimits) -> bool {
    let Some(proxy) = (unsafe { (ptr as *mut ProxyView).as_ref() }) else {
        return false;
    };
    let api = unsafe {
        ((proxy.loaded.api.get_extension)(EXT_VIEW_LIMITS.as_ptr()) as *const ViewLimitsApi)
            .as_ref()
    };
    api.is_some_and(|api| unsafe { (api.get)(proxy.view, out) })
}

unsafe extern "C" fn view_close(ptr: *mut c_void) {
    if ptr.is_null() {
        return;
    }
    let proxy = unsafe { Box::from_raw(ptr as *mut ProxyView) };
    unsafe { (proxy.api.close)(proxy.view) };
    drop(proxy.loaded);
}

/// Runs `f` on the instance's current slot without locking.
unsafe fn with_slot<R>(ptr: *mut c_void, f: impl FnOnce(&Slot) -> R) -> R {
    let _reading = Reading::enter();
    let proxy = unsafe { &*(ptr as *const Proxy) };
    f(unsafe { &*proxy.slot.load(SeqCst) })
}

unsafe extern "C" fn create() -> *mut c_void {
    let g = global();
    let mut st = g.lock();
    if st.latest.is_none() {
        let generation = st.generation;
        st.generation += 1;
        st.stamp = stamp(&g.library);
        let loaded = g.load(generation).unwrap_or_else(|err| {
            g.log(&format!(
                "cannot load {} ({}); using the code built into the bundle until the next build",
                g.library.display(),
                err.message()
            ));
            Arc::new(Loaded {
                api: g.original,
                library: None,
            })
        });
        if loaded.library.is_some() {
            g.log("loaded plugin library");
        }
        LATEST_API.store(loaded.api as *const PluginApi as *mut PluginApi, SeqCst);
        st.latest = Some(loaded);
    }
    let loaded = st.latest.clone().unwrap();
    let core = unsafe { (loaded.api.create)() };
    if core.is_null() {
        return std::ptr::null_mut();
    }
    let slot = Box::into_raw(Box::new(Slot { loaded, core }));
    let proxy = Arc::new(Proxy {
        slot: AtomicPtr::new(slot),
        setup: Mutex::new(None),
        offline: AtomicBool::new(false),
        told: Mutex::default(),
    });
    st.proxies.push(Arc::downgrade(&proxy));
    if st.watcher.is_none() {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        match std::thread::Builder::new()
            .name("ferritron-hot-reload".into())
            .spawn(move || watch(flag))
        {
            Ok(thread) => st.watcher = Some(Watcher { stop, thread }),
            Err(err) => g.log(&format!("cannot start the file watcher: {err}")),
        }
    }
    Arc::into_raw(proxy) as *mut c_void
}

unsafe extern "C" fn destroy(ptr: *mut c_void) {
    if ptr.is_null() {
        return;
    }
    let g = global();
    let proxy = unsafe { Arc::from_raw(ptr as *const Proxy) };
    let mut st = g.lock();
    let slot = proxy.slot.swap(std::ptr::null_mut(), SeqCst);
    st.proxies
        .retain(|w| w.strong_count() > 0 && !std::ptr::eq(w.as_ptr(), Arc::as_ptr(&proxy)));
    let last = st.proxies.is_empty();
    let (latest, previous, watcher) = if last {
        // Unload everything; the next instance loads the library again.
        LATEST_API.store(std::ptr::null_mut(), SeqCst);
        (st.latest.take(), st.previous.take(), st.watcher.take())
    } else {
        (None, None, None)
    };
    wait_for_readers();
    drop(unsafe { Box::from_raw(slot) });
    drop((latest, previous));
    drop(st);
    if let Some(watcher) = watcher {
        watcher.stop.store(true, SeqCst);
        let _ = watcher.thread.join();
    }
}

unsafe extern "C" fn param_count() -> u32 {
    let _reading = Reading::enter();
    unsafe { (latest_api().param_count)() }
}

unsafe extern "C" fn param_info(index: u32, out: *mut ParamInfoC) -> bool {
    let _reading = Reading::enter();
    unsafe { (latest_api().param_info)(index, out) }
}

unsafe extern "C" fn get_param(ptr: *mut c_void, id: u32) -> f64 {
    unsafe { with_slot(ptr, |s| (s.loaded.api.get_param)(s.core, id)) }
}

unsafe extern "C" fn set_param(ptr: *mut c_void, id: u32, normalized: f64) -> bool {
    unsafe { with_slot(ptr, |s| (s.loaded.api.set_param)(s.core, id, normalized)) }
}

unsafe extern "C" fn to_plain(id: u32, normalized: f64) -> f64 {
    let _reading = Reading::enter();
    unsafe { (latest_api().to_plain)(id, normalized) }
}

unsafe extern "C" fn to_normalized(id: u32, plain: f64) -> f64 {
    let _reading = Reading::enter();
    unsafe { (latest_api().to_normalized)(id, plain) }
}

unsafe extern "C" fn format_param(id: u32, normalized: f64, buf: *mut u8, cap: u32) -> i32 {
    let _reading = Reading::enter();
    unsafe { (latest_api().format_param)(id, normalized, buf, cap) }
}

unsafe extern "C" fn parse_param(id: u32, text: FerritronStr, out: *mut f64) -> bool {
    let _reading = Reading::enter();
    unsafe { (latest_api().parse_param)(id, text, out) }
}

unsafe extern "C" fn activate(ptr: *mut c_void, sample_rate: f64, max_block_size: u32) -> bool {
    let _st = global().lock();
    let proxy = unsafe { &*(ptr as *const Proxy) };
    *proxy.setup.lock().unwrap_or_else(PoisonError::into_inner) =
        Some((sample_rate, max_block_size));
    unsafe {
        with_slot(ptr, |s| {
            (s.loaded.api.activate)(s.core, sample_rate, max_block_size)
        })
    }
}

/// Forwards `reset` to the current library. Libraries built before 2.0.1 have no `reset` in their
/// table (smaller `struct_size`): nothing to clear there.
unsafe extern "C" fn reset(ptr: *mut c_void) {
    unsafe {
        with_slot(ptr, |s| {
            let api = s.loaded.api;
            if api.struct_size as usize
                >= std::mem::offset_of!(PluginApi, reset) + size_of::<usize>()
            {
                (api.reset)(s.core);
            }
        })
    }
}

unsafe extern "C" fn process(
    ptr: *mut c_void,
    data: *const crate::abi::ProcessData,
) -> crate::abi::ProcessResult {
    unsafe { with_slot(ptr, |s| (s.loaded.api.process)(s.core, data)) }
}

unsafe extern "C" fn save_state(ptr: *mut c_void, buf: *mut u8, cap: u32) -> u32 {
    let _st = global().lock();
    unsafe { with_slot(ptr, |s| (s.loaded.api.save_state)(s.core, buf, cap)) }
}

unsafe extern "C" fn load_state(ptr: *mut c_void, data: *const u8, len: u32) -> bool {
    let _st = global().lock();
    unsafe { with_slot(ptr, |s| (s.loaded.api.load_state)(s.core, data, len)) }
}

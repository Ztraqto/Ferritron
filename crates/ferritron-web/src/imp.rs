//! The web view inside the host's window: a WebView2 child window of the
//! host's HWND (Windows), or a WKWebView subview of the host's NSView (macOS).

use super::{BRIDGE, WebAssets, json_str, mime, param_json};
use ferritron_core::__private::{PluginMeta, UiTimer};
use ferritron_core::abi::ViewHost;
use ferritron_core::{ParamInfo, ParamSet, Process};
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use wry::http::{Request, Response};
use wry::{WebContext, WebView, WebViewId};

/// Traces editor timings to stderr when `FERRITRON_TRACE` is set.
fn trace(started: std::time::Instant, what: &str) {
    if ferritron_core::util::dev_env("FERRITRON_TRACE").is_some() {
        eprintln!(
            "ferritron: web view {what} {:.1} ms after open",
            started.elapsed().as_secs_f64() * 1e3
        );
    }
}

/// How often the UI is refreshed with values changed by the host or automation.
const REFRESH_MS: u32 = 33;

/// The page, served from the custom `ferritron` protocol: WebView2 maps
/// custom protocols to `http://<scheme>.localhost`, WebKit keeps the scheme.
#[cfg(windows)]
const START_URL: &str = "http://ferritron.localhost/index.html";
#[cfg(not(windows))]
const START_URL: &str = "ferritron://localhost/index.html";

#[cfg(windows)]
mod platform {
    use raw_window_handle::{RawWindowHandle, Win32WindowHandle};
    use std::ffi::c_void;
    use std::num::NonZeroIsize;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDpiForWindow(hwnd: *mut c_void) -> u32;
    }

    pub fn handle(parent: *mut c_void) -> Option<RawWindowHandle> {
        Some(RawWindowHandle::Win32(Win32WindowHandle::new(
            NonZeroIsize::new(parent as isize)?,
        )))
    }

    /// WebView2 already renders at the window's DPI. When the host asks for a
    /// different scale, zoom by the remaining factor.
    pub fn zoom_for(parent: *mut c_void, scale: f64) -> f64 {
        let dpi = unsafe { GetDpiForWindow(parent) };
        let window_scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
        if scale > 0.0 {
            scale / window_scale
        } else {
            1.0
        }
    }

    /// Sizes are physical pixels.
    pub fn bounds(width: u32, height: u32) -> wry::Rect {
        wry::Rect {
            position: wry::dpi::PhysicalPosition::new(0, 0).into(),
            size: wry::dpi::PhysicalSize::new(width, height).into(),
        }
    }

    /// One folder per host program. WebView2 shares a browser process per
    /// folder, which keeps later editors fast, but refuses
    /// (`ERROR_INVALID_STATE`) when two programs with different options use
    /// the same folder, for example two DAWs open at once.
    pub(crate) fn data_directory() -> Option<std::path::PathBuf> {
        let base = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("Ferritron")
            .join("WebView2");
        let host = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.file_stem().map(|s| s.to_string_lossy().into_owned()));
        let host: String = host
            .unwrap_or_else(|| "host".into())
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        Some(base.join(host))
    }

    /// Editors share the environment started ahead of time (see
    /// `environment`). Without one, wry starts its own, in a folder of this
    /// process only, as the shared folder is then probably in use with other
    /// options.
    pub fn builder(context: &mut Option<wry::WebContext>) -> wry::WebViewBuilder<'_> {
        use wry::WebViewBuilderExtWindows;
        let builder = match crate::environment::get() {
            Some(env) => wry::WebViewBuilder::new().with_environment(env),
            None => {
                let folder = data_directory().map(|d| {
                    d.with_file_name(format!(
                        "{}-{}",
                        d.file_name().unwrap_or_default().to_string_lossy(),
                        std::process::id()
                    ))
                });
                wry::WebViewBuilder::new_with_web_context(
                    context.insert(wry::WebContext::new(folder)),
                )
            }
        };
        // Reload, print, find, ...: browser keys that have no place in an editor.
        builder.with_browser_accelerator_keys(false)
    }

    /// A plugin instance: the browser starts shortly.
    pub fn retain() {
        crate::environment::retain();
    }

    /// An editor opening: the browser starts now.
    pub fn retain_now() {
        crate::environment::retain_now();
    }

    pub fn release() {
        crate::environment::release();
    }

    /// An editor closed.
    pub fn release_now() {
        crate::environment::release_now();
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use raw_window_handle::{AppKitWindowHandle, RawWindowHandle};
    use std::ffi::c_void;
    use std::ptr::NonNull;

    pub fn handle(parent: *mut c_void) -> Option<RawWindowHandle> {
        Some(RawWindowHandle::AppKit(AppKitWindowHandle::new(
            NonNull::new(parent)?,
        )))
    }

    /// WebKit renders at the screen's backing scale; sizes are points.
    pub fn zoom_for(_parent: *mut c_void, _scale: f64) -> f64 {
        1.0
    }

    /// Sizes are points (logical).
    pub fn bounds(width: u32, height: u32) -> wry::Rect {
        wry::Rect {
            position: wry::dpi::LogicalPosition::new(0, 0).into(),
            size: wry::dpi::LogicalSize::new(width, height).into(),
        }
    }

    /// WKWebView keeps its data per app (the host's): nothing to choose or share.
    pub fn builder(_context: &mut Option<wry::WebContext>) -> wry::WebViewBuilder<'_> {
        wry::WebViewBuilder::new()
    }

    pub fn retain() {}

    pub fn retain_now() {}

    pub fn release() {}

    pub fn release_now() {}
}

#[cfg(windows)]
pub(crate) use platform::data_directory;
use platform::{bounds, zoom_for};
pub(crate) use platform::{release, release_now, retain, retain_now};

struct Parent(RawWindowHandle);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: the host keeps the parent window alive while the view is open.
        Ok(unsafe { WindowHandle::borrow_raw(self.0) })
    }
}

struct View {
    /// Dropped first: no refresh may run while the web view goes away.
    timer: Option<UiTimer>,
    webview: WebView,
    parent: *mut c_void,
    zoom: f64,
    _context: Option<WebContext>,
    host: ViewHost,
    /// What the page sees: the plugin's parameters and built-in switches, by index.
    params: Vec<(usize, &'static ParamInfo)>,
    /// The values the page has (and the instance's parameter epoch then).
    watch: ferritron_core::ParamWatch,
    describe: fn(usize, &ParamInfo, f64) -> String,
    /// Parameter ID to index (the plugin's sorted ID table), for the page's edits (B-4).
    id_index: fn(u32) -> Option<usize>,
    /// The editor's instance (messages, track), when the shim links it.
    instance: Option<ferritron_core::InstanceHandle>,
    /// Its revision as last shown to the page.
    revision: u64,
    /// The data streams of `[streams]`, sent to the page when they have new values.
    streams: Vec<(&'static str, ferritron_core::StreamReader)>,
    stream_values: Vec<f32>,
    /// The refresh's script, kept for its room (a 16,384-value stream is 87 KB).
    script: String,
    /// `ferritron.settings` lives in the plugin's settings file (R4); changes
    /// from other editors and processes wait here for the next refresh.
    settings: ferritron_core::Settings,
    settings_changed: std::sync::Arc<std::sync::Mutex<Vec<(String, Option<serde_json::Value>)>>>,
    _settings_watch: ferritron_core::settings::Watch,
    refreshes: u32,
    /// A file dialog is open (`dialog:`): it runs inside a message of this view, so the
    /// refresh timer must not touch the view until it closes (see `handle_message`).
    in_dialog: Cell<bool>,
}

/// Holds `in_dialog` for the duration of a file dialog, also when it unwinds.
struct DialogOpen<'a>(&'a Cell<bool>);

impl<'a> DialogOpen<'a> {
    fn new(flag: &'a Cell<bool>) -> Self {
        flag.set(true);
        Self(flag)
    }
}

impl Drop for DialogOpen<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl View {
    /// Pushes parameters that changed since the last refresh to the page.
    fn refresh(&mut self) {
        if self.in_dialog.get() {
            return;
        }
        let mut script = std::mem::take(&mut self.script);
        script.clear();
        let epoch = self.params_epoch();
        let (host, params, describe) = (&self.host, &self.params, self.describe);
        self.watch.check(
            epoch,
            |slot| unsafe { (host.get_param)(host.ctx, params[slot].1.id) },
            |slot, normalized| {
                let (index, info) = params[slot];
                let state = describe(index, info, normalized);
                script.push_str(&format!(
                    "(p=>ferritron._update({},p.value,p.normalized,p.text))({state});",
                    json_str(info.key)
                ));
            },
        );
        if let Some(instance) = &self.instance {
            let revision = instance.revision();
            if revision != self.revision {
                self.revision = revision;
                script.push_str(&format!(
                    "ferritron._instance({});",
                    super::instance_json(Some(instance))
                ));
            }
            for message in instance.take_posted() {
                script.push_str(&format!("ferritron._message({});", json_str(&message)));
            }
        }
        for (name, reader) in &mut self.streams {
            if reader.read_new(&mut self.stream_values) {
                super::push_stream_script(&mut script, name, &self.stream_values);
            }
        }
        // Another process's changes: look at the file about once a second.
        self.refreshes = self.refreshes.wrapping_add(1);
        if self.refreshes % (1000 / REFRESH_MS).max(1) == 0 {
            self.settings.refresh();
        }
        let changed = std::mem::take(
            &mut *self
                .settings_changed
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        for (key, value) in changed {
            let value = value.map_or("undefined".to_string(), |v| v.to_string());
            script.push_str(&format!("ferritron._setting({},{value});", json_str(&key)));
        }
        if !script.is_empty() {
            let _ = self.webview.evaluate_script(&script);
        }
        self.script = script;
    }

    /// The instance's parameter epoch, when the view knows its instance (B-2): unchanged
    /// means no value moved, and the refresh reads nothing.
    fn params_epoch(&self) -> Option<u64> {
        self.instance.as_ref().map(|i| i.params_epoch())
    }

    fn handle_message(&self, message: &str) {
        if let Some(json) = message.strip_prefix("msg:") {
            if let Some(instance) = &self.instance {
                instance.deliver_message(json);
            }
            return;
        }
        if let Some(json) = message.strip_prefix("settings:") {
            // [key, value] sets, [key] removes.
            if let Ok(serde_json::Value::Array(entry)) =
                serde_json::from_str::<serde_json::Value>(json)
                && let Some(key) = entry.first().and_then(|k| k.as_str())
            {
                match entry.get(1) {
                    Some(value) => self.settings.set(key, value.clone()),
                    None => self.settings.remove(key),
                };
            }
            return;
        }
        if let Some(rest) = message.strip_prefix("dialog:") {
            if let Some(request) = super::dialog::parse(rest) {
                // Modal, owned by the host's window; the page waits for the promise. The
                // dialog runs a nested message loop, in which the refresh timer may fire.
                let path = {
                    let _open = DialogOpen::new(&self.in_dialog);
                    super::dialog::ask(&request, self.parent)
                };
                let _ = self
                    .webview
                    .evaluate_script(&super::dialog::answer_script(request.id, path.as_deref()));
            }
            return;
        }
        let mut parts = message.split(':');
        let (Some(kind), Some(id)) = (
            parts.next(),
            parts.next().and_then(|s| s.parse::<u32>().ok()),
        ) else {
            return;
        };
        // The plugin's own parameters come first, at their index; the built-in switches after.
        let found = (self.id_index)(id)
            .and_then(|i| self.params.get(i))
            .filter(|(_, info)| info.id == id);
        let Some(&(_, info)) = found.or_else(|| self.params.iter().find(|(_, info)| info.id == id))
        else {
            return;
        };
        let host = &self.host;
        unsafe {
            match kind {
                "begin" => (host.begin_edit)(host.ctx, id),
                "end" => (host.end_edit)(host.ctx, id),
                "set" => {
                    if let Some(value) = parts.next().and_then(|s| s.parse::<f64>().ok()) {
                        (host.perform_edit)(host.ctx, id, info.normalize(value));
                    }
                }
                _ => {}
            }
        }
    }
}

fn serve<P: WebAssets>(_id: WebViewId, request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let path = request.uri().path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    match P::ASSETS.iter().find(|(p, _)| *p == path) {
        Some((_, data)) => Response::builder()
            .header("Content-Type", mime(path))
            // Nothing from elsewhere: no remote scripts, frames or connections (SC-1).
            .header("Content-Security-Policy", super::CONTENT_SECURITY_POLICY)
            .body(Cow::Borrowed(*data))
            .unwrap(),
        None => Response::builder()
            .status(404)
            .body(Cow::Borrowed(&b"not found"[..]))
            .unwrap(),
    }
}

fn create<P: Process + PluginMeta + WebAssets>(
    parent: *mut c_void,
    host: ViewHost,
    width: u32,
    height: u32,
    scale: f64,
) -> Option<Box<View>> {
    let started = std::time::Instant::now();
    let parent_handle = Parent(platform::handle(parent)?);
    // Built-in switches the editor may show: bypass and (with `[quality]`)
    // quality; never AI Access, which only the user turns on.
    let params: Vec<(usize, &'static ParamInfo)> = ferritron_core::abi::all_params::<P>()
        .filter(|(_, info)| info.key != "ferritron.mcp")
        .collect();
    let own = P::Params::infos().len();
    // The shim's object for the instance is the view host's context.
    let instance = ferritron_core::InstanceHandle::for_shim_ctx(host.ctx);
    let revision = instance.as_ref().map_or(0, |i| i.revision());
    let last: Vec<f64> = params
        .iter()
        .map(|(_, i)| unsafe { (host.get_param)(host.ctx, i.id) })
        .collect();
    let json = |range: &dyn Fn(usize) -> bool| -> String {
        let entries: Vec<String> = params
            .iter()
            .zip(&last)
            .filter(|((index, _), _)| range(*index))
            .map(|(&(index, info), &normalized)| {
                format!(
                    "{}:{}",
                    json_str(info.key),
                    param_json::<P>(index, info, normalized)
                )
            })
            .collect();
        format!("{{{}}}", entries.join(","))
    };
    let localized = P::localized();
    let messages: Vec<String> = localized
        .ui_messages()
        .iter()
        .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
        .collect();
    let settings = ferritron_core::settings::<P>();
    let initial: serde_json::Map<String, serde_json::Value> = settings
        .keys()
        .into_iter()
        .filter_map(|k| Some((k.clone(), settings.get(&k)?)))
        .collect();
    let bridge = format!(
        "{BRIDGE}
{}
ferritron._settingsHost({});",
        super::EXTRAS,
        serde_json::Value::Object(initial)
    );
    let bridge = bridge
        .replace("__PARAMS__", &json(&|index| index < own))
        .replace("__BUILTINS__", &json(&|index| index >= own))
        .replace("__MESSAGES__", &format!("{{{}}}", messages.join(",")))
        .replace("__LANGUAGE__", &json_str(&localized.language))
        .replace(
            "__PLUGIN__",
            &format!(
                "{{\"id\":{},\"name\":{},\"vendor\":{}}}",
                json_str(P::INFO.id),
                json_str(P::INFO.name),
                json_str(P::INFO.vendor)
            ),
        )
        .replace("__INSTANCE__", &super::instance_json(instance.as_ref()));

    let view_cell: std::rc::Rc<RefCell<*const View>> =
        std::rc::Rc::new(RefCell::new(std::ptr::null()));
    let ipc_target = view_cell.clone();
    let mut context = None;
    let mut builder = platform::builder(&mut context)
        .with_initialization_script(bridge)
        .with_custom_protocol("ferritron".into(), serve::<P>)
        .with_ipc_handler(move |request: Request<String>| {
            // Only the plugin's own pages may talk to it (security hardening SC-1).
            if !super::own_page(&request.uri().to_string()) {
                return;
            }
            let view = *ipc_target.borrow();
            if !view.is_null() {
                let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
                    (*view).handle_message(request.body())
                }));
            }
        })
        .with_on_page_load_handler(move |event, _| {
            if matches!(event, wry::PageLoadEvent::Finished) {
                trace(started, "page loaded");
            }
        })
        // The bridge (window.ferritron) is injected into every page: never leave the plugin's own pages.
        // The host is compared exactly: `ferritron.localhost.example.com` is not ours (SC-1).
        .with_navigation_handler(|url: String| url == "about:blank" || super::own_page(&url))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_url(START_URL)
        .with_bounds(bounds(width, height));
    // Painted until the page draws itself: no white flash in a dark editor.
    if let Some([r, g, b]) = P::BACKGROUND {
        builder = builder.with_background_color((r, g, b, 255));
    }
    let webview = builder
        .build_as_child(&parent_handle)
        .map_err(|e| trace(started, &format!("failed ({e})")))
        .ok()?;
    trace(started, "built");
    let zoom = zoom_for(parent, scale);
    if zoom != 1.0 {
        let _ = webview.zoom(zoom);
    }

    if let Some(i) = &instance {
        i.editor_opened(true);
    }
    let streams = instance
        .as_ref()
        .map(|i| {
            i.streams()
                .into_iter()
                .filter(|(_, _, kind)| *kind == ferritron_core::StreamKind::Data)
                .filter_map(|(name, _, _)| Some((name, i.stream(name)?)))
                .collect()
        })
        .unwrap_or_default();
    let settings_changed = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let queue = settings_changed.clone();
    let settings_watch = settings.on_change(move |key, value| {
        queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((key.to_string(), value.cloned()));
    });
    let mut view = Box::new(View {
        timer: None,
        webview,
        parent,
        zoom,
        _context: context,
        host,
        params,
        watch: ferritron_core::ParamWatch::new(last),
        describe: param_json::<P>,
        id_index: <P::Params as ParamSet>::index_of,
        instance,
        revision,
        streams,
        stream_values: Vec::new(),
        script: String::new(),
        settings,
        settings_changed,
        _settings_watch: settings_watch,
        refreshes: 0,
        in_dialog: Cell::new(false),
    });
    *view_cell.borrow_mut() = &*view;
    let target: *mut View = &mut *view;
    // SAFETY: the timer is the view's first field: it stops before the view goes.
    // While a file dialog is open the view is borrowed by its message handler: the flag is
    // read through the raw pointer first, so no `&mut View` is made in that case.
    view.timer = UiTimer::new(
        REFRESH_MS,
        Box::new(move || unsafe {
            if !(*target).in_dialog.get() {
                (*target).refresh();
            }
        }),
    );
    Some(view)
}

pub(crate) unsafe extern "C" fn open<P: Process + PluginMeta + WebAssets>(
    parent: *mut c_void,
    host: *const ViewHost,
    width: u32,
    height: u32,
    scale: f64,
) -> *mut c_void {
    if parent.is_null() || host.is_null() {
        return std::ptr::null_mut();
    }
    let host = unsafe { *host };
    // An open editor keeps the shared browser environment.
    retain_now();
    match catch_unwind(AssertUnwindSafe(|| {
        create::<P>(parent, host, width, height, scale)
    })) {
        Ok(Some(view)) => Box::into_raw(view).cast(),
        _ => {
            release_now();
            std::ptr::null_mut()
        }
    }
}

pub(crate) unsafe extern "C" fn set_size(view: *mut c_void, width: u32, height: u32, scale: f64) {
    let Some(view) = (unsafe { (view as *mut View).as_mut() }) else {
        return;
    };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _ = view.webview.set_bounds(bounds(width, height));
        let zoom = zoom_for(view.parent, scale);
        if zoom != view.zoom {
            view.zoom = zoom;
            let _ = view.webview.zoom(zoom);
        }
    }));
}

pub(crate) unsafe extern "C" fn close(view: *mut c_void) {
    if view.is_null() {
        return;
    }
    let mut view = unsafe { Box::from_raw(view as *mut View) };
    view.timer = None;
    let _ = catch_unwind(AssertUnwindSafe(move || drop(view)));
    release_now();
}

impl Drop for View {
    fn drop(&mut self) {
        if let Some(i) = &self.instance {
            i.editor_opened(false);
        }
    }
}

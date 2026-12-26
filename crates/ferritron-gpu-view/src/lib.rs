//! GPU view backend: the plugin draws its editor itself with wgpu, in a child
//! window of the host's window (`[view] backend = "gpu"`): a child HWND on
//! Windows (Direct3D 12 or Vulkan), an NSView on macOS (Metal).
//!
//! ```ignore
//! pub struct Editor { /* pipelines, buffers, ... */ }
//!
//! impl ferritron::gpu_view::GpuEditor for Editor {
//!     fn new(gpu: &Gpu, ui: &Ui) -> Self { /* create pipelines for gpu.format */ }
//!     fn render(&mut self, gpu: &Gpu, frame: &Frame, ui: &Ui) {
//!         let gain = ui.normalized("gain");
//!         /* encode a render pass into frame.target and submit it to gpu.queue */
//!     }
//!     fn input(&mut self, event: &Input, ui: &Ui) -> bool {
//!         if let Input::Press { x, .. } = *event { ui.edit_normalized("gain", x / ui.width()); }
//!         true // redraw
//!     }
//! }
//! ```
//!
//! The project file names the type: `[view] backend = "gpu"`, `editor = "Editor"`.
//! The editor is redrawn when a parameter changes (UI, automation or host),
//! after input that asks for it, on resize, and at the pace of
//! [`GpuEditor::next_frame`] (meters, animations: 60 / 30 / 20 Hz or once per display
//! refresh). An editor that asks for nothing and has nothing that changed is not drawn at
//! all; frames never come faster than the display refreshes (read from the compositor on
//! Windows). Sizes are logical pixels
//! (points on macOS); `frame` carries the physical size and the scale factor.
//! On macOS, Command counts as `ctrl` in [`Modifiers`], and typed text arrives
//! after the keyboard layout (input methods such as Japanese composition are
//! not supported there yet).
//!
//! All views of a process share one wgpu device. Edits go to the host as
//! gestures (`begin` / `set` / `end`), so DAWs record them as automation.
//!
//! Without a usable GPU (no device can present to the window, or the device
//! was lost and could not be made again three times in a row) an editor that
//! implements [`GpuEditor::new_cpu`] and [`GpuEditor::render_cpu`] (such as
//! [`FngAdapter`] on Windows) is drawn on the CPU into the window instead. It
//! goes back to the GPU when a device can be made again; the check is made every
//! five seconds. `FERRITRON_GPU_VIEW=cpu` forces the CPU mode (for tests and
//! for users whose GPU driver misbehaves). An editor that needs the GPU does
//! not open without one.
//!
//! [`Ui::instance`] is the editor's plugin instance (identity, track, store,
//! the other instances of the plugin); the editor is also redrawn when it
//! changes, when instances come or go, and when another thread asks through
//! a [`RedrawHandle`]. [`Ui::for_tests`] makes a `Ui` without a host or GPU,
//! for unit tests of an editor's logic.

// Linux has no GPU view yet: the shared code is unused there.
#![cfg_attr(
    not(any(windows, target_os = "macos")),
    allow(dead_code, clippy::extra_unused_type_parameters)
)]

use ferritron_core::__private::PluginMeta;
use ferritron_core::abi::{ViewApi, ViewHost, ViewLimits, ViewLimitsApi};
use ferritron_core::{InstanceHandle, InstanceId, ParamInfo, ParamSet, Process, TrackInfo};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub use wgpu;
pub mod companion;

mod dialog;
mod dock;
mod external;
mod pacing;
pub use dialog::{FileDialog, FileRequest};
pub use external::{
    Decorations, DockOptions, DockTargets, Edge, HitTest, Placement, WindowError, WindowEvent,
    WindowId, WindowOptions,
};
pub use pacing::{Clock, ManualClock, SystemClock};

/// With `FERRITRON_TRACE` set, prints how long a step of opening an editor took (S12 of the
/// performance guide: instance, adapter, device, editor, renderer, first frame).
/// With `FERRITRON_TRACE` set, prints the parts of a frame's time (performance guide D-4).
pub(crate) fn trace_frame(index: u64, parts: &[(&str, std::time::Duration)]) {
    if ferritron_core::util::dev_env("FERRITRON_TRACE").is_some() {
        let text: Vec<String> = parts
            .iter()
            .map(|(n, d)| format!("{n} {:.3} ms", d.as_secs_f64() * 1e3))
            .collect();
        eprintln!("ferritron-gpu-view: frame {index}: {}", text.join(", "));
    }
}

pub(crate) fn trace(step: &str, since: std::time::Instant) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| ferritron_core::util::dev_env("FERRITRON_TRACE").is_some()) {
        eprintln!(
            "ferritron-gpu-view: {step}: {:.1} ms",
            since.elapsed().as_secs_f64() * 1e3
        );
    }
}

/// The refresh rate of the display the editors are shown on, in Hz, as the system's
/// compositor reports it (Windows: `DwmGetCompositionTimingInfo`); `None` where it cannot say
/// (editors are then paced as for 60 Hz).
pub fn display_refresh_hz() -> Option<f64> {
    #[cfg(windows)]
    {
        imp::dwm_refresh_hz()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// What draws this process's editors, for a plugin's diagnostics (an "about" or support report).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RendererInfo {
    /// The GPU adapter of the last device made for a window ("NVIDIA GeForce RTX 3060"); empty when none was made.
    pub adapter: String,
    /// The graphics API ("Dx12", "Metal", "Vulkan", "Gl").
    pub backend: String,
    /// "DiscreteGpu", "IntegratedGpu", "VirtualGpu", "Cpu" or "Other".
    pub device_type: String,
    /// The driver and its version, as the adapter reports them (may be empty).
    pub driver: String,
    /// An editor drew on the CPU because no GPU adapter could present to its window.
    pub cpu_fallback: bool,
    /// The CPU mode was asked for (`FERRITRON_GPU_VIEW=cpu`).
    pub cpu_forced: bool,
}

static RENDERER: std::sync::Mutex<Option<RendererInfo>> = std::sync::Mutex::new(None);

pub(crate) fn note_adapter(info: &wgpu::AdapterInfo) {
    let mut r = RENDERER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let r = r.get_or_insert_with(RendererInfo::default);
    r.adapter = info.name.clone();
    r.backend = format!("{:?}", info.backend);
    r.device_type = format!("{:?}", info.device_type);
    r.driver = [info.driver.as_str(), info.driver_info.as_str()]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
}

#[allow(dead_code)]
pub(crate) fn note_cpu_view(forced: bool) {
    let mut r = RENDERER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let r = r.get_or_insert_with(RendererInfo::default);
    if forced {
        r.cpu_forced = true
    } else {
        r.cpu_fallback = true
    }
}

/// What has drawn this process's editors so far; `None` before the first editor opened.
pub fn renderer_info() -> Option<RendererInfo> {
    RENDERER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// The time of the frame being drawn ([`Ui::frame_dt`]).
#[derive(Default)]
struct FrameClock {
    at: Cell<Option<std::time::Duration>>,
    dt: Cell<f32>,
}

mod ballistics;
pub use ballistics::Ballistics;

#[cfg(feature = "fng")]
mod native;
/// Ferritron Native Graphics, for editors that draw with it (feature `fng`).
#[cfg(feature = "fng")]
pub use ::fng;
#[cfg(feature = "fng")]
pub use native::{FngAdapter, FngEditor};

/// A plugin editor drawn with wgpu. Every method runs on the host's UI thread.
pub trait GpuEditor: 'static {
    /// Creates the editor when the host opens it: pipelines, buffers, textures
    /// for `gpu.format`.
    fn new(gpu: &Gpu, ui: &Ui) -> Self
    where
        Self: Sized;

    /// Draws one frame into `frame.target` (every pixel: the previous frame
    /// is not kept) and submits the work to `gpu.queue`.
    fn render(&mut self, gpu: &Gpu, frame: &Frame, ui: &Ui);

    /// Mouse input, in logical pixels. Returns whether to redraw.
    fn input(&mut self, event: &Input, ui: &Ui) -> bool {
        let _ = (event, ui);
        false
    }

    /// Whether the editor uses this key press. A key the editor does not want
    /// goes to the host's window instead, so the DAW keeps its shortcuts (space
    /// for transport, ...) while the editor has the keyboard focus. Called for
    /// each key press before [`input`](GpuEditor::input) gets it as
    /// [`Input::Key`]; characters ([`Input::Char`]) are only delivered while
    /// the editor takes keys.
    fn wants_key(&self, key: Key, modifiers: Modifiers) -> bool {
        let _ = (key, modifiers);
        false
    }

    /// Whether to redraw continuously, e.g. for meters: once per display refresh. The
    /// default of [`next_frame`](GpuEditor::next_frame) is made from this.
    fn animating(&self) -> bool {
        false
    }

    /// When the editor wants its next frame, asked after every frame and at every check:
    ///
    /// * `None`: no frame is needed (the editor is drawn again only when something changes:
    ///   parameters, input, [`Ui::request_redraw`], new stream values, resize).
    /// * `Some(Duration::ZERO)`: once per display refresh.
    /// * `Some(interval)`: a frame every `interval` (for 30 Hz: `Duration::from_secs_f64(1.0 /
    ///   30.0)`). Frames are put on a fixed grid, so the rate is exact on average; an interval
    ///   shorter than the display refresh gives one frame per refresh.
    ///
    /// The default is `Some(ZERO)` while [`animating`](GpuEditor::animating) is true and `None`
    /// otherwise, so existing editors behave as before.
    fn next_frame(&self) -> Option<std::time::Duration> {
        self.animating().then_some(std::time::Duration::ZERO)
    }

    /// Makes the editor for a window that has no usable GPU (the CPU mode, Windows only: the
    /// view then draws with [`render_cpu`](GpuEditor::render_cpu)). The default is `None`: an
    /// editor that draws with its own GPU code does not open without a GPU, and the log says so.
    fn new_cpu(ui: &Ui) -> Option<Self>
    where
        Self: Sized,
    {
        let _ = ui;
        None
    }

    /// Draws one frame on the CPU into `out`, for a window without a GPU: `size` physical pixels
    /// at `scale` physical pixels per logical pixel, 4 bytes per pixel in the order blue, green,
    /// red, alpha, with premultiplied alpha (what a Windows DIB takes). `out` may have any length
    /// on entry: the editor resizes it to `width * height * 4` bytes, and it is kept between frames
    /// so that a frame of the same size allocates nothing. Returns false when the frame could not
    /// be drawn. The default returns false (see [`new_cpu`](GpuEditor::new_cpu)).
    fn render_cpu(&mut self, ui: &Ui, size: (u32, u32), scale: f64, out: &mut Vec<u8>) -> bool {
        let _ = (ui, size, scale, out);
        false
    }

    /// (2.2) In a frameless external window ([`Decorations::Frameless`]): what the point `x`, `y`
    /// (logical pixels) is, so the window can be moved and resized without a frame. Asked often
    /// (every pointer move over the window): answer from the layout, without drawing. The
    /// resize border of the options is checked first. The default is [`HitTest::Client`]
    /// everywhere: such a window cannot be moved by the user.
    fn hit_test(&self, x: f64, y: f64, ui: &Ui) -> HitTest {
        let _ = (x, y, ui);
        HitTest::Client
    }
}

/// The GPU shared by all editors of the process.
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// The format of `Frame::target`.
    pub format: wgpu::TextureFormat,
}

/// One frame to draw.
#[derive(Debug)]
#[non_exhaustive]
pub struct Frame {
    pub target: wgpu::TextureView,
    /// Physical pixels.
    pub width: u32,
    pub height: u32,
    /// Physical pixels per logical pixel.
    pub scale: f64,
    /// When this frame started, by the view's clock ([`Ui::now`]).
    pub time: std::time::Duration,
    /// Time since the previous frame (zero for the first), so animations need no clock of
    /// their own.
    pub delta: std::time::Duration,
    /// How many frames this editor has drawn before this one.
    pub index: u64,
}

impl Frame {
    /// A frame for `target` (tests and tools that draw an editor themselves): time zero, the
    /// first frame.
    pub fn new(target: wgpu::TextureView, width: u32, height: u32, scale: f64) -> Frame {
        Frame {
            target,
            width,
            height,
            scale,
            time: std::time::Duration::ZERO,
            delta: std::time::Duration::ZERO,
            index: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// Mouse input in logical pixels from the editor's top left corner. Every
/// pointer event carries the modifier keys held at that moment.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Input {
    Press {
        x: f64,
        y: f64,
        button: Button,
        modifiers: Modifiers,
    },
    DoubleClick {
        x: f64,
        y: f64,
        button: Button,
        modifiers: Modifiers,
    },
    Move {
        x: f64,
        y: f64,
        modifiers: Modifiers,
    },
    Release {
        x: f64,
        y: f64,
        button: Button,
        modifiers: Modifiers,
    },
    /// `delta` in notches, positive away from the user; `delta_x` sideways
    /// (positive to the right; 0 where the device or platform has none).
    Wheel {
        x: f64,
        y: f64,
        delta: f64,
        delta_x: f64,
        modifiers: Modifiers,
    },
    /// A key went down (`pressed`, with `repeat` for auto-repeat) or up. Only
    /// keys the editor wants ([`GpuEditor::wants_key`]) arrive, and only while
    /// it has the keyboard focus (a click gives it the focus).
    Key {
        key: Key,
        pressed: bool,
        repeat: bool,
        modifiers: Modifiers,
    },
    /// Text typed: one character after keyboard layout and input method
    /// (so Japanese and other composed text arrive as finished characters).
    Char(char),
    /// The editor gained or lost the keyboard focus.
    Focus(bool),
    /// The mouse left the editor (no button held): hover effects end here.
    Leave,
    /// While the pointer is locked ([`Ui::lock_pointer`]): how far the mouse moved, in logical
    /// pixels (positive right and down). No `Move` events arrive during the lock.
    PointerDelta {
        dx: f64,
        dy: f64,
        modifiers: Modifiers,
    },
    /// The system switched between a light (`false`) and a dark (`true`) theme.
    ThemeChanged(bool),
    /// (2.2) Files were dropped on the editor at `x`, `y` (Windows; dragged from Explorer or a
    /// host's browser, taken through the view's OLE drop target). Their paths:
    /// [`Ui::take_dropped_files`].
    FilesDropped { x: f64, y: f64 },
    /// (2.2) The window moved to a screen with another scale, or the scaling changed: physical
    /// pixels per logical pixel. Sent to the editors of external windows ([`Ui::open_window`]);
    /// the window keeps its logical size.
    ScaleChanged(f64),
}

/// The shape of the mouse pointer over the editor ([`Ui::set_cursor`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Cursor {
    #[default]
    Arrow,
    /// A pointing hand: something to click.
    Hand,
    /// An open hand: something to drag.
    Grab,
    /// A closed hand: dragging.
    Grabbing,
    /// A text cursor.
    Text,
    Crosshair,
    /// Moves in every direction.
    Move,
    ResizeHorizontal,
    ResizeVertical,
    NotAllowed,
    /// No pointer (while the editor draws its own).
    Hidden,
}

/// Asks an editor to redraw from any thread ([`Ui::redraw_handle`]): for
/// changes the editor cannot see in its own parameters, such as another
/// instance moving. Cheap; several requests before the next frame make one
/// redraw. Does nothing once the editor is closed.
#[derive(Clone, Debug)]
pub struct RedrawHandle(Arc<AtomicBool>);

impl RedrawHandle {
    pub fn request(&self) {
        self.0.store(true, Ordering::Release);
    }

    /// Redraws the editor whenever an instance event passes `filter` (another instance of the
    /// plugin moved, opened its editor, ...; see `ferritron::instances_watch`). Keep the
    /// returned watch as long as the editor wants the redraws.
    pub fn wake_on(
        &self,
        filter: impl Fn(&ferritron_core::InstanceEvent) -> bool + Send + 'static,
    ) -> ferritron_core::Watch {
        let me = self.clone();
        ferritron_core::instances_watch(move |event| {
            if filter(event) {
                me.request();
            }
        })
    }
}

/// A key, by what it does rather than the layout under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Backspace,
    Delete,
    Enter,
    Escape,
    Tab,
    Space,
    /// A letter or digit key, as the upper-case letter or digit.
    Character(char),
    /// Any other key, by the operating system's key code.
    Other(u32),
}

/// Modifier keys held during a key event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// The editor's link to the plugin: parameters, gestures and messages.
pub struct Ui {
    host: ViewHost,
    infos: &'static [ParamInfo],
    /// Key to index: a binary search in the plugin's sorted key table (B-4).
    key_index: fn(&str) -> Option<usize>,
    format: fn(usize, &ParamInfo, f64) -> String,
    messages: HashMap<String, String>,
    language: String,
    size: Cell<(f64, f64)>,
    instance: Option<InstanceHandle>,
    cursor: Cell<Cursor>,
    redraw: Arc<AtomicBool>,
    /// The parameter values of a `Ui` made by [`Ui::for_tests`].
    test_values: Option<Box<TestValues>>,
    /// The instance's data streams (`[streams]`), refreshed once per frame.
    streams: Vec<StreamBuf>,
    /// The time source of the view (replaceable in tests).
    clock: Arc<dyn Clock>,
    /// Set for a `for_tests` `Ui`: the same clock, to be moved by hand.
    test_clock: Option<ManualClock>,
    /// Physical pixels per logical pixel.
    scale: Cell<f64>,
    /// When the frame being drawn started, and the time since the one before (`frame_dt`).
    frame: FrameClock,
    /// A change of the pointer lock the editor asked for and the view has not applied yet.
    lock_request: Cell<Option<bool>>,
    locked: Cell<bool>,
    /// Set while the editor takes typed text: the caret, in logical pixels (see `set_text_input`).
    text_caret: Cell<Option<(f64, f64)>>,
    /// The native window of the view (a `HWND` on Windows; 0 while unknown or in tests).
    window: Cell<usize>,
    /// [`track_screen_position`](Ui::track_screen_position): on, and the place last seen.
    track_screen: Cell<bool>,
    last_screen: Cell<Option<[f64; 4]>>,
    /// The window and monitor rectangles a test set ([`set_screen_for_tests`](Ui::set_screen_for_tests)).
    test_screen: Cell<Option<([f64; 4], [f64; 4])>>,
    /// Set for a `Ui` made by [`Ui::for_instance`]: what its host callbacks reach.
    peer: Option<Box<PeerCtx>>,
    /// The limits the editor gave itself ([`set_size_limits`](Ui::set_size_limits)), logical.
    size_limits: Cell<Option<ViewLimits>>,
    /// (2.2) The paths of the last [`Input::FilesDropped`], until the editor takes them.
    dropped: RefCell<Vec<std::path::PathBuf>>,
    /// (2.2) Files the editor asked to drag out ([`Ui::drag_files`]), until the view starts it.
    drag_out: RefCell<Vec<std::path::PathBuf>>,
    /// (2.2) The external windows of the editor, shared by its `Ui` and theirs.
    windows: Rc<external::Windows>,
    /// (2.2) The external window this `Ui` draws in; `None` for the editor's own.
    window_id: Option<WindowId>,
}

/// The other instance a [`Ui::for_instance`] `Ui` works on, and its parameters by ID.
struct PeerCtx {
    handle: InstanceHandle,
    infos: &'static [ParamInfo],
    by_id: HashMap<u32, usize>,
}

impl PeerCtx {
    fn key(&self, id: u32) -> Option<&'static str> {
        self.by_id.get(&id).map(|&i| self.infos[i].key)
    }
}

unsafe extern "C" fn peer_get(ctx: *mut c_void, id: u32) -> f64 {
    let p = unsafe { &*(ctx as *const PeerCtx) };
    p.by_id
        .get(&id)
        .and_then(|&i| p.handle.normalized_at(i))
        .unwrap_or(0.0)
}

unsafe extern "C" fn peer_begin(ctx: *mut c_void, id: u32) {
    let p = unsafe { &*(ctx as *const PeerCtx) };
    if let Some(k) = p.key(id) {
        p.handle.begin(k);
    }
}

unsafe extern "C" fn peer_perform(ctx: *mut c_void, id: u32, normalized: f64) {
    let p = unsafe { &*(ctx as *const PeerCtx) };
    if let Some(k) = p.key(id) {
        p.handle.set_normalized(k, normalized);
    }
}

unsafe extern "C" fn peer_end(ctx: *mut c_void, id: u32) {
    let p = unsafe { &*(ctx as *const PeerCtx) };
    if let Some(k) = p.key(id) {
        p.handle.end(k);
    }
}

/// Where the mouse pointer is on the screen, in physical pixels (Windows; `None` elsewhere).
/// With [`Ui::screen_rect`] an editor can tell which of the plugin's windows a drag ends over.
pub fn cursor_screen() -> Option<(f64, f64)> {
    #[cfg(windows)]
    {
        imp::cursor_screen()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The newest values of one data stream, as of the last refresh.
struct StreamBuf {
    name: String,
    reader: RefCell<Option<ferritron_core::StreamReader>>,
    /// Written only by `Ui::refresh_streams`, which the frame driver calls while no editor
    /// code runs; `Ui::stream` hands out shared references to it.
    data: std::cell::UnsafeCell<Vec<f32>>,
    has: Cell<bool>,
}

/// Parameter values behind a test `Ui`, by ID (normalized).
/// The values of a test `Ui`, and a count of their changes (its parameter epoch).
struct TestValues(RefCell<HashMap<u32, f64>>, Cell<u64>);

unsafe extern "C" fn test_get(ctx: *mut c_void, id: u32) -> f64 {
    unsafe { &*(ctx as *const TestValues) }
        .0
        .borrow()
        .get(&id)
        .copied()
        .unwrap_or(0.0)
}

unsafe extern "C" fn test_set(ctx: *mut c_void, id: u32, normalized: f64) {
    let values = unsafe { &*(ctx as *const TestValues) };
    if values.0.borrow_mut().insert(id, normalized) != Some(normalized) {
        values.1.set(values.1.get() + 1);
    }
}

unsafe extern "C" fn test_gesture(_ctx: *mut c_void, _id: u32) {}

impl Ui {
    pub(crate) fn new<P: Process + PluginMeta>(host: ViewHost, size: (f64, f64)) -> Self {
        let localized = P::localized();
        let mut ui = Self::base(
            host,
            size,
            P::Params::infos(),
            <P::Params as ParamSet>::index_of_key,
        );
        ui.format = |index, info, plain| P::localized().format(index, info, plain);
        ui.messages = localized.ui_messages().iter().cloned().collect();
        ui.language = localized.language.clone();
        ui.instance = InstanceHandle::for_shim_ctx(host.ctx);
        if let Some(i) = &ui.instance {
            i.editor_opened(true);
        }
        ui.with_streams()
    }

    fn base(
        host: ViewHost,
        size: (f64, f64),
        infos: &'static [ParamInfo],
        key_index: fn(&str) -> Option<usize>,
    ) -> Self {
        let redraw = Arc::new(AtomicBool::new(false));
        Self {
            host,
            infos,
            key_index,
            format: |_, info, plain| info.format(plain),
            messages: HashMap::new(),
            language: String::new(),
            size: Cell::new(size),
            instance: None,
            cursor: Cell::new(Cursor::Arrow),
            windows: Rc::new(external::Windows::new(redraw.clone())),
            window_id: None,
            redraw,
            test_values: None,
            streams: Vec::new(),
            clock: Arc::new(SystemClock),
            test_clock: None,
            scale: Cell::new(1.0),
            frame: FrameClock::default(),
            lock_request: Cell::new(None),
            locked: Cell::new(false),
            text_caret: Cell::new(None),
            window: Cell::new(0),
            track_screen: Cell::new(false),
            last_screen: Cell::new(None),
            test_screen: Cell::new(None),
            size_limits: Cell::new(None),
            dropped: RefCell::new(Vec::new()),
            drag_out: RefCell::new(Vec::new()),
            peer: None,
        }
    }

    fn with_streams(mut self) -> Self {
        self.load_streams();
        self
    }

    fn load_streams(&mut self) {
        if let Some(i) = &self.instance {
            self.streams = i
                .streams()
                .into_iter()
                .filter(|(_, _, kind)| *kind == ferritron_core::StreamKind::Data)
                .filter_map(|(name, _, _)| {
                    Some(StreamBuf {
                        name: name.to_string(),
                        reader: RefCell::new(Some(i.stream(name)?)),
                        data: Default::default(),
                        has: Cell::new(false),
                    })
                })
                .collect();
        }
    }

    /// The newest values of data stream `name` (`[streams]` in the project file), or `None`
    /// when there is no such stream or nothing was written yet. The values are those of the
    /// start of the frame. The audio thread writes only while an editor is open, so a stream
    /// starts to fill when the editor opens. A new frame is drawn whenever new values arrive.
    pub fn stream(&self, name: &str) -> Option<&[f32]> {
        let b = self.streams.iter().find(|b| b.name == name)?;
        if !b.has.get() {
            return None;
        }
        // SAFETY: `refresh_streams` is the only writer and never runs while editor code does.
        Some(unsafe { &*b.data.get() })
    }

    /// Takes the newest stream values; true when any stream had new values. Called by the
    /// frame driver before it asks the editor to draw.
    #[doc(hidden)]
    pub fn refresh_streams(&self) -> bool {
        let mut any = false;
        for b in &self.streams {
            let mut reader = b.reader.borrow_mut();
            let Some(reader) = reader.as_mut() else {
                continue;
            };
            // SAFETY: see `stream`.
            let data = unsafe { &mut *b.data.get() };
            if reader.read_new(data) {
                b.has.set(true);
                any = true;
            }
        }
        any
    }

    /// Links `instance` to a [`for_tests`](Self::for_tests) `Ui` as a host shim links the editor's
    /// instance: the editor counts as open and the instance's data streams reach
    /// [`stream`](Self::stream) (after `refresh_streams`, which the frame driver calls).
    pub fn attach_instance_for_tests(&mut self, instance: InstanceHandle) {
        instance.editor_opened(true);
        self.instance = Some(instance);
        self.load_streams();
    }

    /// Gives a [`for_tests`](Self::for_tests) `Ui` the values of stream `name`, as if the
    /// audio thread had written them.
    pub fn set_stream_for_tests(&mut self, name: &str, values: &[f32]) {
        match self.streams.iter().find(|b| b.name == name) {
            Some(b) => {
                // SAFETY: `&mut self`: no references are out.
                let data = unsafe { &mut *b.data.get() };
                data.clear();
                data.extend_from_slice(values);
                b.has.set(true);
            }
            None => self.streams.push(StreamBuf {
                name: name.to_string(),
                reader: RefCell::new(None),
                data: std::cell::UnsafeCell::new(values.to_vec()),
                has: Cell::new(true),
            }),
        }
    }

    /// A `Ui` for unit tests of an editor's logic: no host, no window, no
    /// GPU. Parameters start at their defaults; edits change them at once
    /// (gestures are accepted and ignored). [`instance`](Self::instance) is
    /// `None`.
    ///
    /// ```ignore
    /// let ui = Ui::for_tests::<MyPlugin>(480.0, 240.0);
    /// my_editor_logic.click(&ui, 10.0, 20.0);
    /// assert_eq!(ui.value("gain"), -6.0);
    /// ```
    pub fn for_tests<P: Process + PluginMeta>(width: f64, height: f64) -> Self {
        let values = Box::new(TestValues(
            RefCell::new(
                P::Params::infos()
                    .iter()
                    .map(|i| (i.id, i.normalize(i.default)))
                    .collect(),
            ),
            Cell::new(0),
        ));
        let host = ViewHost {
            ctx: &*values as *const TestValues as *mut c_void,
            get_param: test_get,
            begin_edit: test_gesture,
            perform_edit: test_set,
            end_edit: test_gesture,
            request_resize: None,
        };
        let mut ui = Self::new::<P>(host, (width, height));
        ui.instance = None;
        ui.test_values = Some(values);
        let clock = ManualClock::new();
        ui.clock = Arc::new(clock.clone());
        ui.test_clock = Some(clock);
        ui
    }

    /// The clock of a [`for_tests`](Self::for_tests) `Ui`: it starts at zero and moves only when
    /// told to (`advance`), and [`now`](Self::now) follows it. `None` for a real editor.
    pub fn test_clock(&self) -> Option<&ManualClock> {
        self.test_clock.as_ref()
    }

    /// A `Ui` for another instance of the same plugin in this process: its parameters are read
    /// and changed through it (with gestures, so the other instance's host records automation on
    /// its own track), its parameter epoch drives `params_changed`, and the rest (size, scale,
    /// clock, redraws, the window) is this `Ui`'s. `None` when `handle` is another plugin or gone.
    /// For an editor that shows other instances (tabs); it never marks their editors open.
    pub fn for_instance(&self, handle: &InstanceHandle) -> Option<Ui> {
        if !handle.is_alive()
            || !std::ptr::eq(handle.param_infos(), self.infos)
            || ferritron_core::companion::editor_parameters(self.infos).is_some()
        {
            return None;
        }
        let peer = Box::new(PeerCtx {
            handle: handle.clone(),
            infos: self.infos,
            by_id: self
                .infos
                .iter()
                .enumerate()
                .map(|(i, p)| (p.id, i))
                .collect(),
        });
        let host = ViewHost {
            ctx: &*peer as *const PeerCtx as *mut c_void,
            get_param: peer_get,
            begin_edit: peer_begin,
            perform_edit: peer_perform,
            end_edit: peer_end,
            request_resize: None,
        };
        Some(Ui {
            host,
            infos: self.infos,
            key_index: self.key_index,
            format: self.format,
            messages: self.messages.clone(),
            language: self.language.clone(),
            size: Cell::new(self.size.get()),
            instance: Some(handle.clone()),
            cursor: Cell::new(self.cursor.get()),
            redraw: self.redraw.clone(),
            test_values: None,
            streams: Vec::new(),
            clock: self.clock.clone(),
            test_clock: self.test_clock.clone(),
            scale: Cell::new(self.scale.get()),
            frame: FrameClock::default(),
            lock_request: Cell::new(None),
            locked: Cell::new(false),
            text_caret: Cell::new(None),
            window: Cell::new(self.window.get()),
            track_screen: Cell::new(false),
            last_screen: Cell::new(None),
            test_screen: Cell::new(None),
            size_limits: Cell::new(None),
            dropped: RefCell::new(Vec::new()),
            drag_out: RefCell::new(Vec::new()),
            peer: Some(peer),
            windows: self.windows.clone(),
            window_id: self.window_id,
        })
    }

    /// The `Ui` of external window `id`: the same plugin, parameters, instance, clock and
    /// external windows as this one; its own size, scale, redraws and native window.
    #[cfg_attr(
        not(any(windows, target_os = "macos")),
        expect(dead_code, reason = "no external windows on this platform")
    )]
    pub(crate) fn for_window(&self, id: WindowId, size: (f64, f64), scale: f64) -> Ui {
        let mut ui = Ui {
            host: self.host,
            infos: self.infos,
            key_index: self.key_index,
            format: self.format,
            messages: self.messages.clone(),
            language: self.language.clone(),
            size: Cell::new(size),
            instance: self.instance.clone(),
            cursor: Cell::new(Cursor::Arrow),
            redraw: Arc::new(AtomicBool::new(false)),
            test_values: None,
            streams: Vec::new(),
            clock: self.clock.clone(),
            test_clock: self.test_clock.clone(),
            scale: Cell::new(scale),
            frame: FrameClock::default(),
            lock_request: Cell::new(None),
            locked: Cell::new(false),
            text_caret: Cell::new(None),
            window: Cell::new(0),
            track_screen: Cell::new(false),
            last_screen: Cell::new(None),
            test_screen: Cell::new(None),
            size_limits: Cell::new(None),
            dropped: RefCell::new(Vec::new()),
            drag_out: RefCell::new(Vec::new()),
            peer: None,
            windows: self.windows.clone(),
            window_id: Some(id),
        };
        ui.load_streams();
        ui
    }

    /// Copies the size, the scale and the window of `from` (the editor's own `Ui`) into this
    /// one (a [`for_instance`](Self::for_instance) `Ui`), before handing it to editor code.
    pub fn follow(&self, from: &Ui) {
        self.size.set(from.size.get());
        self.scale.set(from.scale.get());
        self.window.set(from.window.get());
    }

    /// The text caret a [`for_instance`](Self::for_instance) `Ui` was given, moved to `to`.
    pub fn take_text_input_into(&self, to: &Ui) {
        to.text_caret.set(self.text_caret.get());
    }

    /// The editor window's client area on the screen, in physical pixels: left, top, right,
    /// bottom (Windows and macOS; `None` elsewhere, in tests and before the window exists).
    pub fn screen_rect(&self) -> Option<[f64; 4]> {
        if let Some((window, _)) = self.test_screen.get() {
            return Some(window);
        }
        #[cfg(windows)]
        {
            imp::client_screen_rect(self.window.get())
        }
        #[cfg(target_os = "macos")]
        {
            mac::view_screen_rect(self.window.get())
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            None
        }
    }

    /// The monitor the editor window is on (the one it overlaps most), on the screen in
    /// physical pixels: left, top, right, bottom (Windows and macOS; `None` elsewhere and before
    /// the window exists). With [`screen_rect`](Self::screen_rect) an editor knows where on its
    /// monitor it sits, for example to light a drawn faceplate from a lamp above the screen.
    pub fn monitor_rect(&self) -> Option<[f64; 4]> {
        if let Some((_, monitor)) = self.test_screen.get() {
            return Some(monitor);
        }
        #[cfg(windows)]
        {
            imp::monitor_rect(self.window.get())
        }
        #[cfg(target_os = "macos")]
        {
            mac::view_monitor_rect(self.window.get())
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            None
        }
    }

    /// Redraws the editor whenever its window moves on the screen. A plugin's window is a child
    /// of the host's, so it is not told when the host's window is dragged; with this on, the
    /// view compares [`screen_rect`](Self::screen_rect) at each check of its timer (about every
    /// 16 ms; two system calls) and draws a frame when it changed. For editors whose picture
    /// depends on where they are (reflections of a light above the screen). Off by default.
    /// Windows and macOS (elsewhere `screen_rect` is `None` and nothing is redrawn).
    pub fn track_screen_position(&self, on: bool) {
        self.track_screen.set(on);
        if !on {
            self.last_screen.set(None);
        }
    }

    /// For tests: where the window and its monitor are (both in physical pixels, left, top,
    /// right, bottom); [`screen_rect`](Self::screen_rect) and [`monitor_rect`](Self::monitor_rect)
    /// return them from now on.
    pub fn set_screen_for_tests(&self, window: [f64; 4], monitor: [f64; 4]) {
        self.test_screen.set(Some((window, monitor)));
    }

    /// Whether the window moved on the screen since the last look (only while
    /// [`track_screen_position`](Self::track_screen_position) is on).
    pub(crate) fn take_screen_moved(&self) -> bool {
        if !self.track_screen.get() {
            return false;
        }
        let now = self.screen_rect();
        let moved = now.is_some() && now != self.last_screen.get();
        self.last_screen.set(now);
        moved
    }

    pub(crate) fn set_window(&self, raw: usize) {
        self.window.set(raw);
        if self.window_id.is_none() && self.peer.is_none() {
            self.windows.editor.set(raw);
        }
    }

    /// The external windows this `Ui` shares with its editor.
    #[cfg_attr(
        not(any(windows, target_os = "macos")),
        expect(dead_code, reason = "no external windows on this platform")
    )]
    pub(crate) fn windows(&self) -> &Rc<external::Windows> {
        &self.windows
    }

    /// (2.2) Opens external window `id`: a top-level window of its own beside the editor, drawn
    /// by editor `E` (made like the editor itself, with its own [`Ui`] on the same parameters,
    /// instance and GPU device). Call it on the UI thread, from the editor's code (`new`,
    /// `input`, `render`) or an external window's. Any number of windows may be open at once.
    ///
    /// The window closes with [`close_window`](Self::close_window), when the user closes it (the
    /// editor then gets [`WindowEvent::Closed`]) and when the editor closes. Keys its editor
    /// does not want ([`GpuEditor::wants_key`]) go to the host, as from the editor window.
    ///
    /// Windows: everything in [`WindowOptions`]. macOS (type-checked only, untested): no docking
    /// and no taskbar option. Elsewhere, and in an app extension (AUv3): [`WindowError::Unsupported`].
    pub fn open_window<E: GpuEditor>(
        &self,
        id: WindowId,
        options: WindowOptions,
    ) -> Result<(), WindowError> {
        options.validate()?;
        self.windows.registry.borrow().check_id(id)?;
        #[cfg(windows)]
        {
            imp::top::open::<E>(self, id, &options)
        }
        #[cfg(target_os = "macos")]
        {
            mac::top::open::<E>(self, id, &options)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            Err(WindowError::Unsupported)
        }
    }

    /// (2.2) Closes external window `id`: it disappears at once and is destroyed after the
    /// current message (so a window may close itself from its own editor). False when no such
    /// window is open.
    pub fn close_window(&self, id: WindowId) -> bool {
        self.windows.close(id)
    }

    /// (2.2) Whether external window `id` is open.
    pub fn is_window_open(&self, id: WindowId) -> bool {
        self.windows.registry.borrow().is_open(id)
    }

    /// (2.2) The open external windows, in the order they opened.
    pub fn window_ids(&self) -> Vec<WindowId> {
        self.windows
            .registry
            .borrow()
            .open()
            .filter_map(|e| e.id)
            .collect()
    }

    /// (2.2) What happened to the external windows since the last call ([`WindowEvent`]). The
    /// editor is redrawn when something happens, so it can look here when it draws.
    pub fn take_window_events(&self) -> Vec<WindowEvent> {
        self.windows.registry.borrow_mut().take_events()
    }

    /// (2.2) The external window this `Ui` draws in; `None` for the editor's own window.
    pub fn window_id(&self) -> Option<WindowId> {
        self.window_id
    }

    /// (2.2) Window `id` on the screen (its visible bounds, without the system's invisible resize
    /// border), physical pixels: left, top, right, bottom. [`WindowId::EDITOR`] is the editor
    /// window. `None` when it is not open, and where there are no external windows.
    pub fn window_rect(&self, id: WindowId) -> Option<[f64; 4]> {
        self.windows.rect(id).map(dock::Rect::to_array)
    }

    /// (2.2) Moves external window `id` so that its visible top left corner is at `x`, `y` on the
    /// screen (physical pixels), without snapping. False when it is not open (or on a platform
    /// without external windows).
    pub fn move_window(&self, id: WindowId, x: f64, y: f64) -> bool {
        self.windows.move_to(id, x, y)
    }

    /// (2.2) The windows docked to window `id`, directly or through others, `id` included, in the
    /// order they opened ([`WindowId::EDITOR`] first when the editor window is among them). Only
    /// windows with docking on count. Empty when `id` is not open or takes no part in docking.
    pub fn window_group(&self, id: WindowId) -> Vec<WindowId> {
        self.windows.group(id)
    }

    /// (2.2) The view's native window: a `HWND` on Windows, the `NSView` on macOS; 0 before the
    /// window exists and in tests. For editors that place a native window of their own inside
    /// the view (a child window, a plugin hosted by the plugin). It belongs to the UI thread:
    /// call into it from there, and keep a child window above the view's drawing yourself.
    pub fn window(&self) -> usize {
        self.window.get()
    }

    /// The current time by the view's clock. Use it instead of `Instant::now()` for anything an
    /// editor decides by time, so tests can move the clock ([`test_clock`](Self::test_clock)).
    pub fn now(&self) -> std::time::Duration {
        self.clock.now()
    }

    /// Seconds since the previous frame started, for animation that must not depend on the
    /// display's refresh rate (see [`Ballistics`]): 0 for the first frame, at most 0.25 (a pause,
    /// a hidden window or a breakpoint does not make things jump). Set when a frame starts
    /// ([`begin_frame`](Self::begin_frame), called by [`FngAdapter`] before `draw`).
    pub fn frame_dt(&self) -> f32 {
        self.frame.dt.get()
    }

    /// Starts a frame: measures [`frame_dt`](Self::frame_dt) on the view's clock. The frame
    /// driver calls it; an editor's own tests may call it before `draw` to step time.
    pub fn begin_frame(&self) {
        let now = self.clock.now();
        let dt = self
            .frame
            .at
            .get()
            .map_or(0.0, |at| now.saturating_sub(at).as_secs_f32().min(0.25));
        self.frame.at.set(Some(now));
        self.frame.dt.set(dt);
    }

    /// Physical pixels per logical pixel (the DPI scale) of the window now. It changes when the
    /// window moves to another monitor or the user changes the scaling.
    pub fn scale_factor(&self) -> f64 {
        self.scale.get()
    }

    /// Locks (`true`) or unlocks the mouse pointer, for knobs and faders that turn endlessly: the
    /// pointer is hidden and stays where it is, and the editor gets [`Input::PointerDelta`] for
    /// every movement instead of `Move`. The pointer comes back to where it was when the lock ends
    /// (also when the editor closes). Windows only so far; elsewhere the call is ignored. Call it
    /// from `input`, for example on `Press`, and unlock on `Release`.
    pub fn lock_pointer(&self, lock: bool) {
        self.lock_request.set(Some(lock));
    }

    /// Whether the pointer is locked now (the lock takes effect right after the call returns).
    pub fn is_pointer_locked(&self) -> bool {
        self.locked.get() || self.lock_request.get() == Some(true)
    }

    pub(crate) fn take_lock_request(&self) -> Option<bool> {
        self.lock_request.take()
    }

    pub(crate) fn set_locked(&self, locked: bool) {
        self.locked.set(locked);
    }

    pub(crate) fn set_scale_factor(&self, scale: f64) {
        self.scale.set(scale);
    }

    pub(crate) fn set_clock(&mut self, clock: Arc<dyn Clock>) {
        self.clock = clock;
    }

    pub(crate) fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    /// Changes the size of a [`for_tests`](Self::for_tests) `Ui` (logical pixels).
    pub fn resize_for_tests(&self, width: f64, height: f64) {
        self.set_size(width, height);
    }

    /// The editor's plugin instance: its identity, track, store and the
    /// other instances of the plugin ([`ferritron::instances`]). `None` when
    /// the host links no instance to the editor (the editor in a process of
    /// its own, hot reload, [`for_tests`](Self::for_tests)).
    ///
    /// [`ferritron::instances`]: ferritron_core::instances
    pub fn instance(&self) -> Option<&InstanceHandle> {
        self.instance.as_ref()
    }

    /// The instance's identity (see [`InstanceId`]).
    pub fn instance_id(&self) -> Option<InstanceId> {
        self.instance.as_ref().map(InstanceHandle::id)
    }

    /// The track the instance sits on, as far as the host says.
    pub fn track(&self) -> TrackInfo {
        self.instance
            .as_ref()
            .map(InstanceHandle::track)
            .unwrap_or_default()
    }

    /// The track's name, if the host says it.
    pub fn track_name(&self) -> Option<String> {
        self.track().name
    }

    /// Sets the mouse pointer's shape over the editor; it stays until set
    /// again (typically from [`GpuEditor::input`] on `Move`).
    pub fn set_cursor(&self, cursor: Cursor) {
        self.cursor.set(cursor);
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor.get()
    }

    /// Shows the system's file dialog (open, save or folder, see [`FileDialog`]) without blocking the
    /// editor: the answer arrives in the returned request, and the editor is redrawn then, so
    /// it can look at [`FileRequest::take`] when it draws.
    pub fn file_dialog(&self, dialog: FileDialog) -> FileRequest {
        let redraw = self.redraw_handle();
        dialog::ask(dialog, move || redraw.request())
    }

    /// A handle another thread may use to ask for a redraw.
    pub fn redraw_handle(&self) -> RedrawHandle {
        RedrawHandle(self.redraw.clone())
    }

    /// Asks for a redraw at the next tick (on the UI thread).
    pub fn request_redraw(&self) {
        self.redraw.store(true, Ordering::Release);
    }

    /// Tells the view that the editor takes typed text (a text field has the focus): `Some` with
    /// the caret's position in logical pixels, where the Japanese (or other) input method shows
    /// its composition window, and text the input method finishes arrives as [`Input::Char`].
    /// `None` when the editor takes no text. Call it from `render` or `input`; the view reads it
    /// on the UI thread.
    pub fn set_text_input(&self, caret: Option<(f64, f64)>) {
        self.text_caret.set(caret);
    }

    /// (2.2) The files of the [`Input::FilesDropped`] being handled (empty after the first call).
    pub fn take_dropped_files(&self) -> Vec<std::path::PathBuf> {
        std::mem::take(&mut *self.dropped.borrow_mut())
    }

    /// (2.2) Sets the files the next [`Input::FilesDropped`] carries: the view calls it before it
    /// sends the event; tests call it to drop files on an editor.
    pub fn set_dropped_files(&self, paths: Vec<std::path::PathBuf>) {
        *self.dropped.borrow_mut() = paths;
    }

    /// (2.2) Drags these files out of the editor, as Explorer does: onto a host's track or
    /// browser, onto the desktop. Call it from `input` while the left button is held (a press or a
    /// move); the drag starts after the event and follows the pointer until the button goes up,
    /// and the editor then gets [`Input::Release`] (and [`Input::Leave`]). The files must exist
    /// and lie in one folder; the host copies or links them. Windows only (elsewhere nothing
    /// happens). A drop back on the editor itself is not an [`Input::FilesDropped`].
    pub fn drag_files(&self, paths: Vec<std::path::PathBuf>) {
        *self.drag_out.borrow_mut() = paths;
    }

    /// (2.2) The files of [`drag_files`](Ui::drag_files) not started yet (empty after the first
    /// call): the view takes them to start the drag; tests read what an editor asked to drag.
    pub fn take_drag_files(&self) -> Vec<std::path::PathBuf> {
        std::mem::take(&mut *self.drag_out.borrow_mut())
    }

    pub(crate) fn drag_pending(&self) -> bool {
        !self.drag_out.borrow().is_empty()
    }

    /// The caret set by [`set_text_input`](Ui::set_text_input), if the editor takes text.
    pub(crate) fn text_input(&self) -> Option<(f64, f64)> {
        self.text_caret.get()
    }

    /// Takes a pending redraw request.
    pub(crate) fn take_redraw(&self) -> bool {
        self.redraw.swap(false, Ordering::AcqRel)
    }

    fn info(&self, key: &str) -> Option<(usize, &'static ParamInfo)> {
        let i = (self.key_index)(key)?;
        Some((i, self.infos.get(i)?))
    }

    /// The index (position in the project file) of parameter `key`. Look it up once (when
    /// the editor is made) and read with [`value_at`](Self::value_at) and the other `*_at`
    /// methods: no key is compared then.
    pub fn index(&self, key: &str) -> Option<usize> {
        (self.key_index)(key)
    }

    /// The value of the parameter at `index`, 0..1 (0 out of range).
    pub fn normalized_at(&self, index: usize) -> f64 {
        self.infos.get(index).map_or(0.0, |i| unsafe {
            (self.host.get_param)(self.host.ctx, i.id)
        })
    }

    /// The plain value of the parameter at `index` (0 out of range).
    pub fn value_at(&self, index: usize) -> f64 {
        self.infos
            .get(index)
            .map_or(0.0, |i| i.denormalize(self.normalized_at(index)))
    }

    /// A one-shot change of the parameter at `index` to a plain value (begin, set, end).
    pub fn edit_at(&self, index: usize, plain: f64) {
        if let Some(i) = self.infos.get(index) {
            unsafe {
                (self.host.begin_edit)(self.host.ctx, i.id);
                (self.host.perform_edit)(self.host.ctx, i.id, i.normalize(plain));
                (self.host.end_edit)(self.host.ctx, i.id);
            }
        }
    }

    /// The plugin's parameters, in project-file order.
    pub fn params(&self) -> &'static [ParamInfo] {
        self.infos
    }

    /// The value of parameter `key` (from the project file), 0..1.
    /// Unknown keys read as 0.
    pub fn normalized(&self, key: &str) -> f64 {
        self.info(key).map_or(0.0, |(_, i)| unsafe {
            (self.host.get_param)(self.host.ctx, i.id)
        })
    }

    /// The plain value (e.g. dB) of parameter `key`.
    pub fn value(&self, key: &str) -> f64 {
        self.info(key)
            .map_or(0.0, |(n, i)| i.denormalize(self.normalized_at(n)))
    }

    /// The display text of parameter `key` in the user's language, without the unit.
    pub fn text(&self, key: &str) -> String {
        self.info(key)
            .map_or_else(String::new, |(n, i)| (self.format)(n, i, self.value(key)))
    }

    /// Starts a gesture (e.g. a drag) on parameter `key`.
    pub fn begin(&self, key: &str) {
        if let Some((_, i)) = self.info(key) {
            unsafe { (self.host.begin_edit)(self.host.ctx, i.id) };
        }
    }

    /// Sets parameter `key` to a plain value during a gesture.
    pub fn set(&self, key: &str, plain: f64) {
        if let Some((_, i)) = self.info(key) {
            unsafe { (self.host.perform_edit)(self.host.ctx, i.id, i.normalize(plain)) };
        }
    }

    /// Sets parameter `key` to a normalized value (0..1) during a gesture.
    pub fn set_normalized(&self, key: &str, normalized: f64) {
        if let Some((_, i)) = self.info(key) {
            let value = if i.step_count() > 0
                && ferritron_core::companion::editor_parameters(self.infos).is_some()
            {
                i.normalize(i.denormalize(normalized))
            } else {
                normalized.clamp(0.0, 1.0)
            };
            unsafe { (self.host.perform_edit)(self.host.ctx, i.id, value) };
        }
    }

    /// Ends the gesture on parameter `key`.
    pub fn end(&self, key: &str) {
        if let Some((_, i)) = self.info(key) {
            unsafe { (self.host.end_edit)(self.host.ctx, i.id) };
        }
    }

    /// A one-shot change: begin, set, end.
    pub fn edit(&self, key: &str, plain: f64) {
        self.begin(key);
        self.set(key, plain);
        self.end(key);
    }

    /// A one-shot change to a normalized value.
    pub fn edit_normalized(&self, key: &str, normalized: f64) {
        self.begin(key);
        self.set_normalized(key, normalized);
        self.end(key);
    }

    /// Whether the built-in bypass (`ferritron.bypass`, the switch every plugin gets) is on.
    pub fn bypassed(&self) -> bool {
        unsafe { (self.host.get_param)(self.host.ctx, ferritron_core::__private::BYPASS_ID) >= 0.5 }
    }

    /// Switches the built-in bypass, as one gesture the host records like any parameter change.
    /// Ferritron does the bypass itself: the dry signal is delayed by the plugin's latency and
    /// crossfaded in, and the plugin is reset before it runs again.
    pub fn set_bypassed(&self, on: bool) {
        let id = ferritron_core::__private::BYPASS_ID;
        unsafe {
            (self.host.begin_edit)(self.host.ctx, id);
            (self.host.perform_edit)(self.host.ctx, id, if on { 1.0 } else { 0.0 });
            (self.host.end_edit)(self.host.ctx, id);
        }
    }

    /// A message from `locales/<language>/*.ftl` in the user's language;
    /// `{ $name }` is filled from `args`. Unknown keys return the key.
    pub fn t(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut text = self
            .messages
            .get(key)
            .cloned()
            .unwrap_or_else(|| key.to_string());
        for (name, value) in args {
            text = text.replace(&format!("{{${name}}}"), value);
        }
        text
    }

    /// The user's language, e.g. `"ja"`.
    /// The editor's own resize limits from now on, in place of the `[view]` ones: what the
    /// user can drag the window to, and the width : height it keeps (`None`: none), e.g. a
    /// compact layout that only scales. `None` goes back to the `[view]` limits.
    ///
    /// Set them before [`request_resize`](Self::request_resize) to a size outside the old
    /// limits: the host checks the size it is asked for against them. VST3, CLAP and the
    /// standalone window follow them; an editor in a process of its own (`[view] process`) and
    /// Audio Units keep the `[view]` limits.
    pub fn set_size_limits(&self, limits: Option<SizeLimits>) {
        self.size_limits.set(limits.map(|l| {
            let px = |v: f64| v.round().clamp(1.0, 16_384.0) as u32;
            let (min_w, min_h) = (px(l.min.0), px(l.min.1));
            let aspect = l.aspect.filter(|(w, h)| *w > 0.0 && *h > 0.0);
            // A ratio as whole numbers precise enough for any window (x 1000).
            let (aw, ah) = aspect.map_or((0, 0), |(w, h)| {
                let k = 1000.0 / w.min(h);
                ((w * k).round() as u32, (h * k).round() as u32)
            });
            ViewLimits {
                min_width: min_w,
                min_height: min_h,
                max_width: px(l.max.0).max(min_w),
                max_height: px(l.max.1).max(min_h),
                aspect_width: aw,
                aspect_height: ah,
            }
        }));
    }

    /// The limits given with [`set_size_limits`](Self::set_size_limits) (the ratio as whole numbers).
    pub fn size_limits(&self) -> Option<ViewLimits> {
        self.size_limits.get()
    }

    /// Asks the host to make the editor window `width` x `height` logical
    /// pixels. Returns whether the request was passed on; the host decides and
    /// answers with the new size (the editor is resized then). Formats that
    /// cannot resize on request (or a test `Ui`) return false.
    pub fn request_resize(&self, width: f64, height: f64) -> bool {
        let Some(resize) = self.host.request_resize else {
            return false;
        };
        // Cocoa host callbacks use points. The backing scale only sizes the drawable.
        let scale = if cfg!(target_os = "macos") { 1.0 } else { self.scale_factor() };
        // SAFETY: the shim's callback, called on the UI thread with its own context.
        unsafe {
            resize(
                self.host.ctx,
                (width * scale).round().max(1.0) as u32,
                (height * scale).round().max(1.0) as u32,
            )
        }
    }

    /// Whether the system is set to a dark theme (light where it cannot be
    /// told). [`Input::ThemeChanged`] arrives when it changes (Windows: only
    /// where the host passes the message on; not verified in a host).
    pub fn system_dark(&self) -> bool {
        #[cfg(windows)]
        {
            imp::system_dark()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    /// The editor's size in logical pixels.
    pub fn width(&self) -> f64 {
        self.size.get().0
    }

    pub fn height(&self) -> f64 {
        self.size.get().1
    }

    pub(crate) fn set_size(&self, width: f64, height: f64) {
        self.size.set((width, height));
    }

    /// The normalized values of all parameters, to notice changes.
    pub(crate) fn snapshot(&self) -> Vec<f64> {
        self.infos
            .iter()
            .map(|i| unsafe { (self.host.get_param)(self.host.ctx, i.id) })
            .collect()
    }

    /// A watch on the parameter values as they are now (see [`params_changed`](Self::params_changed)).
    #[doc(hidden)]
    pub fn param_watch(&self) -> ferritron_core::ParamWatch {
        ferritron_core::ParamWatch::new(self.snapshot())
    }

    /// The check the view makes every frame period: whether a parameter value moved since the
    /// last check of `watch`. Public for the benchmarks (S11).
    #[doc(hidden)]
    pub fn params_changed(&self, watch: &mut ferritron_core::ParamWatch) -> bool {
        let epoch = self.params_epoch();
        watch.check(
            epoch,
            |slot| unsafe { (self.host.get_param)(self.host.ctx, self.infos[slot].id) },
            |_, _| {},
        )
    }

    /// The instance's parameter epoch, when the editor knows its instance (B-2): unchanged
    /// means no value moved, and the check reads nothing.
    fn params_epoch(&self) -> Option<u64> {
        match (&self.instance, &self.test_values) {
            (Some(instance), _) => Some(instance.params_epoch()),
            (None, Some(values)) => Some(values.1.get()),
            (None, None) => None,
        }
    }
}

/// What an editor may drag its window to ([`Ui::set_size_limits`]), in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SizeLimits {
    pub min: (f64, f64),
    pub max: (f64, f64),
    /// The width : height the window keeps, if any.
    pub aspect: Option<(f64, f64)>,
}

/// The `ferritron.view-limits.v1` table of GPU views (`PluginMeta::view_limits`).
pub static VIEW_LIMITS: ViewLimitsApi = ViewLimitsApi { get: view_limits };

/// The `ferritron.view.v1` table for plugin `P` with editor `E`: default size
/// and resize limits in logical pixels.
pub const fn view_api<P: Process + PluginMeta, E: GpuEditor>(
    size: (u32, u32),
    min: (u32, u32),
    max: (u32, u32),
) -> ViewApi {
    make_view::<companion::RustSource<P>, E>(size, min, max)
}

const fn make_view<P: companion::Source, E: GpuEditor>(
    size: (u32, u32),
    min: (u32, u32),
    max: (u32, u32),
) -> ViewApi {
    ViewApi {
        width: size.0,
        height: size.1,
        min_width: min.0,
        min_height: min.1,
        max_width: max.0,
        max_height: max.1,
        open: open::<P, E>,
        close,
        set_size,
    }
}

#[cfg(any(windows, target_os = "macos"))]
mod common;

thread_local! {
    /// While the view makes an editor: the number of the device it made (the key of the shared
    /// FNG pipelines, D-2). A `Gpu` made anywhere else has none, and its renderer shares nothing
    /// (wgpu device handles of separate instances can compare equal, so the device is not the key).
    static DEVICE_KEY: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Runs `f` (which makes an editor) with the key of the view's device set.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn with_device_key<R>(key: u64, f: impl FnOnce() -> R) -> R {
    let before = DEVICE_KEY.replace(Some(key));
    let r = f();
    DEVICE_KEY.set(before);
    r
}

/// The key set by `with_device_key`, while an editor of the view is being made.
#[cfg(feature = "fng")]
pub(crate) fn device_key() -> Option<u64> {
    DEVICE_KEY.get()
}

/// `[view] preload` for GPU views (see the generated `preload_view`): makes the wgpu instance,
/// adapter and device (and the FNG pipelines) on a thread when the first instance is created.
pub fn preload(created: bool) {
    #[cfg(any(windows, target_os = "macos"))]
    common::preload(created);
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = created;
}
#[cfg(windows)]
mod imp;
#[cfg(target_os = "macos")]
mod mac;

#[cfg(windows)]
use imp::{close, open, set_size, view_limits};
#[cfg(target_os = "macos")]
use mac::{close, open, set_size, view_limits};

#[cfg(not(any(windows, target_os = "macos")))]
unsafe extern "C" fn view_limits(_view: *mut std::ffi::c_void, _out: *mut ViewLimits) -> bool {
    false
}

#[cfg(not(any(windows, target_os = "macos")))]
unsafe extern "C" fn open<P: companion::Source, E: GpuEditor>(
    _parent: *mut std::ffi::c_void,
    _host: *const ViewHost,
    _width: u32,
    _height: u32,
    _scale: f64,
) -> *mut std::ffi::c_void {
    std::ptr::null_mut()
}

#[cfg(not(any(windows, target_os = "macos")))]
unsafe extern "C" fn close(_view: *mut std::ffi::c_void) {}

#[cfg(not(any(windows, target_os = "macos")))]
unsafe extern "C" fn set_size(
    _view: *mut std::ffi::c_void,
    _width: u32,
    _height: u32,
    _scale: f64,
) {
}

impl Drop for Ui {
    fn drop(&mut self) {
        if self.peer.is_some() || self.window_id.is_some() {
            return;
        }
        // The editor closes: its external windows close with it.
        self.windows.close_all();
        if let Some(i) = &self.instance {
            i.editor_opened(false);
        }
    }
}

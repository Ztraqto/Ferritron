//! (2.2) External windows: top-level windows an editor opens beside its own, each with its own
//! content (a [`GpuEditor`](crate::GpuEditor) of its own, on the same GPU device and the same
//! plugin parameters), framed or frameless, docking magnetically to each other, to the editor
//! window and to the screen's edges. See [`Ui::open_window`](crate::Ui::open_window).
//!
//! | Platform | External windows |
//! |---|---|
//! | Windows | Everything below (tested) |
//! | macOS | Framed and frameless windows, options, close notice, caption regions, frameless resizing by the border and `HitTest::Resize`; no docking, no taskbar option (type-checked only, untested) |
//! | Linux, iOS, AUv3 in an app extension, the web | [`WindowError::Unsupported`] |

use crate::dock::{self, Rect};
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// An external window, named by the editor that opens it. [`WindowId::EDITOR`] stands for the
/// editor's own window and cannot be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u32);

impl WindowId {
    /// The editor's own window (the host's view), in [`Ui::window_group`](crate::Ui::window_group).
    pub const EDITOR: WindowId = WindowId(u32::MAX);
}

/// Where an external window opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    /// Centered over the editor window.
    CenterOnEditor,
    /// The window's top left corner at `x`, `y` logical pixels from the editor window's top left
    /// corner (negative: left of or above it).
    Editor { x: f64, y: f64 },
    /// The window's top left corner at `x`, `y` on the screen, in physical pixels (the units of
    /// [`Ui::screen_rect`](crate::Ui::screen_rect)).
    Screen { x: f64, y: f64 },
}

/// The window's frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Decorations {
    /// The system's title bar and border.
    Framed,
    /// No title bar and no border: the editor says which parts move or resize the window
    /// ([`GpuEditor::hit_test`](crate::GpuEditor::hit_test)).
    Frameless {
        /// Rounded corners (Windows 11; ignored where the system has none).
        rounded: bool,
        /// The system's drop shadow around the window.
        shadow: bool,
        /// Logical pixels along the edges that resize a resizable window, before the editor's
        /// own hit test is asked.
        resize_border: f64,
    },
}

/// What a window docks to ([`DockOptions`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DockTargets {
    /// The other external windows of the editor (those with docking on).
    pub windows: bool,
    /// The editor window.
    pub editor: bool,
    /// The edges of the screen's work area (the screen without the taskbar).
    pub screen: bool,
}

/// Magnetic docking of a window (see the `dock` module for the rules).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockOptions {
    pub enabled: bool,
    /// How near an edge must come to snap, in logical pixels (scaled for the screen the window
    /// is on).
    pub threshold: f64,
    pub targets: DockTargets,
}

impl Default for DockOptions {
    /// On, 12 logical pixels, to every target.
    fn default() -> Self {
        DockOptions {
            enabled: true,
            threshold: 12.0,
            targets: DockTargets {
                windows: true,
                editor: true,
                screen: true,
            },
        }
    }
}

/// How an external window looks and behaves ([`Ui::open_window`](crate::Ui::open_window)).
/// Sizes are logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowOptions {
    pub title: String,
    /// The size of the window's content (without a frame).
    pub size: (f64, f64),
    pub placement: Placement,
    pub min_size: Option<(f64, f64)>,
    pub max_size: Option<(f64, f64)>,
    pub resizable: bool,
    pub decorations: Decorations,
    /// Above every other window, the host's too.
    pub always_on_top: bool,
    /// Owned by the host's window: it stays above it, and is minimized and hidden with it.
    pub owned: bool,
    /// A taskbar button of its own (Windows).
    pub taskbar: bool,
    pub docking: DockOptions,
}

impl Default for WindowOptions {
    /// A framed, resizable 320 × 240 window centered over the editor, owned by the host's window,
    /// without a taskbar button, docking to everything.
    fn default() -> Self {
        WindowOptions {
            title: String::new(),
            size: (320.0, 240.0),
            placement: Placement::CenterOnEditor,
            min_size: None,
            max_size: None,
            resizable: true,
            decorations: Decorations::Framed,
            always_on_top: false,
            owned: true,
            taskbar: false,
            docking: DockOptions::default(),
        }
    }
}

/// The largest side of a window, in logical pixels.
const MAX_SIDE: f64 = 16_384.0;

fn valid_size((w, h): (f64, f64)) -> bool {
    w.is_finite() && h.is_finite() && (1.0..=MAX_SIDE).contains(&w) && (1.0..=MAX_SIDE).contains(&h)
}

impl WindowOptions {
    /// Checks the options: sizes between 1 and 16384, `min_size` ≤ `size` ≤ `max_size`, finite
    /// numbers, a threshold and resize border of 0 or more.
    pub fn validate(&self) -> Result<(), WindowError> {
        let bad = |what: &'static str| Err(WindowError::InvalidOptions(what));
        if !valid_size(self.size) {
            return bad("size must be finite, from 1 to 16384");
        }
        if self.min_size.is_some_and(|s| !valid_size(s))
            || self.max_size.is_some_and(|s| !valid_size(s))
        {
            return bad("min_size and max_size must be finite, from 1 to 16384");
        }
        let (w, h) = self.size;
        if self.min_size.is_some_and(|(mw, mh)| mw > w || mh > h) {
            return bad("min_size is larger than size");
        }
        if self.max_size.is_some_and(|(mw, mh)| mw < w || mh < h) {
            return bad("max_size is smaller than size");
        }
        let finite_place = match self.placement {
            Placement::CenterOnEditor => true,
            Placement::Editor { x, y } | Placement::Screen { x, y } => {
                x.is_finite() && y.is_finite()
            }
        };
        if !finite_place {
            return bad("the placement must be finite");
        }
        let threshold = self.docking.threshold;
        if !threshold.is_finite() || threshold < 0.0 {
            return bad("the docking threshold must be finite and 0 or more");
        }
        if let Decorations::Frameless { resize_border, .. } = self.decorations
            && (!resize_border.is_finite() || resize_border < 0.0)
        {
            return bad("the resize border must be finite and 0 or more");
        }
        Ok(())
    }
}

/// Why an external window did not open.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowError {
    /// The platform (or this kind of editor) has no external windows.
    Unsupported,
    /// The options are not valid; the text says which.
    InvalidOptions(&'static str),
    /// A window with this ID is open (or the ID is [`WindowId::EDITOR`]).
    IdInUse,
    /// The editor's window does not exist yet (or the `Ui` is a test's).
    NoEditorWindow,
    /// The system did not make the window, or no editor could be made for it (no GPU and no CPU
    /// drawing, or its `new` panicked).
    Failed,
}

impl std::fmt::Display for WindowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WindowError::Unsupported => f.write_str("external windows are not supported here"),
            WindowError::InvalidOptions(what) => write!(f, "invalid window options: {what}"),
            WindowError::IdInUse => f.write_str("a window with this ID is open"),
            WindowError::NoEditorWindow => f.write_str("the editor window does not exist yet"),
            WindowError::Failed => f.write_str("the window could not be made"),
        }
    }
}

impl std::error::Error for WindowError {}

/// What happened to an external window, for the editor that opened it
/// ([`Ui::take_window_events`](crate::Ui::take_window_events)).
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum WindowEvent {
    /// The user closed the window (its close button, Alt+F4), or the system destroyed it with the
    /// host's window. It is gone.
    Closed(WindowId),
    /// The window moved to a screen with another scale (or the scaling changed): physical pixels
    /// per logical pixel. The window's own editor gets [`Input::ScaleChanged`](crate::Input::ScaleChanged).
    ScaleChanged { id: WindowId, scale: f64 },
}

/// The part of a frameless window under the pointer ([`GpuEditor::hit_test`](crate::GpuEditor::hit_test)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HitTest {
    /// The editor's content: it gets the mouse.
    #[default]
    Client,
    /// Drags move the window (and its docked group); a double click does nothing.
    Caption,
    /// Drags resize the window from this edge or corner (resizable windows).
    Resize(Edge),
}

/// An edge or corner of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// The edge within `border` of point `x`, `y` in a window of `width` × `height` (all logical).
#[cfg_attr(
    not(any(windows, target_os = "macos", test)),
    expect(
        dead_code,
        reason = "only Windows and macOS have frameless external windows"
    )
)]
pub(crate) fn edge_at(x: f64, y: f64, width: f64, height: f64, border: f64) -> Option<Edge> {
    let (left, right) = (x < border, x >= width - border);
    let (top, bottom) = (y < border, y >= height - border);
    match (left, right, top, bottom) {
        (true, _, true, _) => Some(Edge::TopLeft),
        (_, true, true, _) => Some(Edge::TopRight),
        (true, _, _, true) => Some(Edge::BottomLeft),
        (_, true, _, true) => Some(Edge::BottomRight),
        (true, ..) => Some(Edge::Left),
        (_, true, ..) => Some(Edge::Right),
        (_, _, true, _) => Some(Edge::Top),
        (.., true) => Some(Edge::Bottom),
        _ => None,
    }
}

/// What point `x`, `y` of a frameless window of `width` × `height` is (all logical): the resize
/// border of the options first (resizable windows only), then the editor's own answer (`editor`,
/// asked only off the border). A window that is not resizable has no `Resize` parts: they are
/// `Client`. Windows and macOS answer the same.
#[cfg_attr(
    not(any(windows, target_os = "macos", test)),
    expect(
        dead_code,
        reason = "only Windows and macOS have frameless external windows"
    )
)]
pub(crate) fn frameless_hit(
    (x, y): (f64, f64),
    (width, height): (f64, f64),
    border: f64,
    resizable: bool,
    editor: impl FnOnce() -> HitTest,
) -> HitTest {
    let hit = match edge_at(x, y, width, height, border).filter(|_| resizable) {
        Some(edge) => HitTest::Resize(edge),
        None => editor(),
    };
    match hit {
        HitTest::Resize(_) if !resizable => HitTest::Client,
        hit => hit,
    }
}

/// Window `start` (logical, y downwards) resized from `edge` by a pointer moved `dx`, `dy` since
/// the drag began: the edges `edge` names follow the pointer, the others stay, and each side that
/// changes keeps within `min` and `max` (and 1 to 16384), the moving edge stopping at the limit.
/// Used where the window system does not resize a frameless window itself (macOS).
#[cfg_attr(
    not(any(target_os = "macos", test)),
    expect(
        dead_code,
        reason = "Windows resizes frameless windows itself (WM_NCHITTEST)"
    )
)]
pub(crate) fn resized(
    start: Rect,
    edge: Edge,
    (dx, dy): (f64, f64),
    min: Option<(f64, f64)>,
    max: Option<(f64, f64)>,
) -> Rect {
    let (min_w, min_h) = min.unwrap_or((1.0, 1.0));
    let (max_w, max_h) = max.unwrap_or((MAX_SIDE, MAX_SIDE));
    let width = |w: f64| w.min(max_w.min(MAX_SIDE)).max(min_w.max(1.0));
    let height = |h: f64| h.min(max_h.min(MAX_SIDE)).max(min_h.max(1.0));
    let left = matches!(edge, Edge::Left | Edge::TopLeft | Edge::BottomLeft);
    let right = matches!(edge, Edge::Right | Edge::TopRight | Edge::BottomRight);
    let top = matches!(edge, Edge::Top | Edge::TopLeft | Edge::TopRight);
    let bottom = matches!(edge, Edge::Bottom | Edge::BottomLeft | Edge::BottomRight);
    let mut r = start;
    if left {
        r.left = start.right - width(start.right - (start.left + dx));
    } else if right {
        r.right = start.left + width(start.right + dx - start.left);
    }
    if top {
        r.top = start.bottom - height(start.bottom - (start.top + dy));
    } else if bottom {
        r.bottom = start.top + height(start.bottom + dy - start.top);
    }
    r
}

/// One open window of an editor.
pub(crate) struct Entry<V> {
    /// `None` once the window is closing (its ID can be used again at once).
    pub id: Option<WindowId>,
    /// The native window (a `HWND`, an `NSWindow`), to find the entry and read its place.
    pub native: usize,
    pub docking: DockOptions,
    /// Released by `take`; never dereferenced through the registry while the window handles a
    /// message (the window's own code holds it then).
    view: Option<Box<V>>,
}

/// The external windows of one editor, in the order they opened, and what happened to them.
/// `V` is the platform's window (tests use their own).
pub(crate) struct Registry<V> {
    entries: Vec<Entry<V>>,
    events: Vec<WindowEvent>,
}

impl<V> Registry<V> {
    pub fn new() -> Self {
        Registry {
            entries: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn is_open(&self, id: WindowId) -> bool {
        self.entries.iter().any(|e| e.id == Some(id))
    }

    /// Checks that `id` can be opened.
    pub fn check_id(&self, id: WindowId) -> Result<(), WindowError> {
        if id == WindowId::EDITOR || self.is_open(id) {
            return Err(WindowError::IdInUse);
        }
        Ok(())
    }

    pub fn insert(
        &mut self,
        id: WindowId,
        native: usize,
        docking: DockOptions,
        view: Box<V>,
    ) -> Result<(), WindowError> {
        self.check_id(id)?;
        self.entries.push(Entry {
            id: Some(id),
            native,
            docking,
            view: Some(view),
        });
        Ok(())
    }

    /// Marks window `id` as closing; its native window, to hide it and finish the close later
    /// ([`take`](Self::take)).
    pub fn begin_close(&mut self, id: WindowId) -> Option<usize> {
        let entry = self.entries.iter_mut().find(|e| e.id == Some(id))?;
        entry.id = None;
        Some(entry.native)
    }

    /// The system destroyed native window `native`: its window counts as closed and is dropped
    /// with the others ([`take_all`](Self::take_all)); the old handle, which the system may give
    /// to a new window, no longer finds it.
    #[cfg_attr(
        not(windows),
        expect(
            dead_code,
            reason = "only the Windows windows draw their own resize border and lose their handle to the system"
        )
    )]
    pub fn orphan(&mut self, native: usize) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.native == native) {
            entry.id = None;
            entry.native = 0;
        }
    }

    /// Takes the window of `native` out (to drop it).
    pub fn take(&mut self, native: usize) -> Option<Box<V>> {
        let at = self.entries.iter().position(|e| e.native == native)?;
        self.entries.remove(at).view
    }

    /// Takes every window out, the closing ones too (the editor closes).
    pub fn take_all(&mut self) -> Vec<Box<V>> {
        self.entries.drain(..).filter_map(|e| e.view).collect()
    }

    /// The ID of the open window of `native`.
    #[cfg_attr(
        not(windows),
        expect(
            dead_code,
            reason = "only the Windows windows draw their own resize border and lose their handle to the system"
        )
    )]
    pub fn id_of(&self, native: usize) -> Option<WindowId> {
        self.entries.iter().find(|e| e.native == native)?.id
    }

    /// The open windows (not closing), in the order they opened.
    pub fn open(&self) -> impl Iterator<Item = &Entry<V>> {
        self.entries.iter().filter(|e| e.id.is_some())
    }

    pub fn push_event(&mut self, event: WindowEvent) {
        self.events.push(event);
    }

    pub fn take_events(&mut self) -> Vec<WindowEvent> {
        std::mem::take(&mut self.events)
    }
}

// The platform's side: its window type, and the few calls the shared code needs, on native
// windows given as `usize` (rectangles are visible bounds in physical screen pixels).
#[cfg(windows)]
use crate::imp::top as native;
#[cfg(target_os = "macos")]
use crate::mac::top as native;

#[cfg(not(any(windows, target_os = "macos")))]
mod native {
    use super::Rect;

    /// No external windows here: a window that cannot exist.
    pub enum Window {}

    pub fn frame_rect(_native: usize) -> Option<Rect> {
        None
    }

    pub fn editor_rect(_editor: usize) -> Option<Rect> {
        None
    }

    pub fn move_frame(_native: usize, _x: f64, _y: f64) -> bool {
        false
    }

    pub fn close_later(_native: usize) {}
}

/// A drag of an external window in progress (see [`dock::Drag`]).
pub(crate) struct DragState {
    /// The dragged window.
    native: usize,
    /// The native windows of the drag's rectangles (the editor's first when it takes part).
    natives: Vec<usize>,
    drag: dock::Drag,
    docking: DockOptions,
    /// The dragged window's visible bounds when the drag started.
    start: Rect,
}

/// Moves a window of a docked group; a window that cannot move (the system refused) stays where
/// it is, and the log says so.
fn move_or_log(native: usize, x: f64, y: f64) {
    if !native::move_frame(native, x, y) {
        ferritron_core::log!(
            "gpu-view",
            "a docked window could not be moved with its group"
        );
    }
}

/// The windows that take part in docking: the editor window first (when it exists), then the
/// open windows with docking on, in the order they opened.
struct Layout {
    ids: Vec<WindowId>,
    natives: Vec<usize>,
    rects: Vec<Rect>,
    editor: Option<usize>,
}

/// What an editor and its external windows share: the windows, the editor's window, and the
/// state of a drag. Each of their `Ui`s holds it; the editor's `Ui` closes the windows when it
/// goes (which also ends the cycle window → `Ui` → `Windows`).
pub(crate) struct Windows {
    pub registry: RefCell<Registry<native::Window>>,
    /// The editor's native window (0 until it exists).
    pub editor: Cell<usize>,
    /// The editor's redraw flag: events wake it.
    editor_redraw: Arc<AtomicBool>,
    /// Where the editor window was at the last look (its group follows when it moves).
    editor_last: Cell<Option<Rect>>,
    drag: RefCell<Option<DragState>>,
}

impl Windows {
    pub fn new(editor_redraw: Arc<AtomicBool>) -> Self {
        Windows {
            registry: RefCell::new(Registry::new()),
            editor: Cell::new(0),
            editor_redraw,
            editor_last: Cell::new(None),
            drag: RefCell::new(None),
        }
    }

    fn layout(&self) -> Layout {
        let mut layout = Layout {
            ids: Vec::new(),
            natives: Vec::new(),
            rects: Vec::new(),
            editor: None,
        };
        let editor = self.editor.get();
        if let Some(rect) = native::editor_rect(editor) {
            layout.ids.push(WindowId::EDITOR);
            layout.natives.push(editor);
            layout.rects.push(rect);
            layout.editor = Some(0);
        }
        let registry = self.registry.borrow();
        for entry in registry.open().filter(|e| e.docking.enabled) {
            let (Some(id), Some(rect)) = (entry.id, native::frame_rect(entry.native)) else {
                continue;
            };
            layout.ids.push(id);
            layout.natives.push(entry.native);
            layout.rects.push(rect);
        }
        layout
    }

    /// See [`Ui::window_group`](crate::Ui::window_group).
    pub fn group(&self, id: WindowId) -> Vec<WindowId> {
        let layout = self.layout();
        let Some(at) = layout.ids.iter().position(|&i| i == id) else {
            return Vec::new();
        };
        dock::group(&layout.rects, at)
            .into_iter()
            .map(|i| layout.ids[i])
            .collect()
    }

    fn native_of(&self, id: WindowId) -> Option<usize> {
        let registry = self.registry.borrow();
        let entry = registry.open().find(|e| e.id == Some(id))?;
        Some(entry.native)
    }

    /// See [`Ui::window_rect`](crate::Ui::window_rect).
    pub fn rect(&self, id: WindowId) -> Option<Rect> {
        if id == WindowId::EDITOR {
            return native::editor_rect(self.editor.get());
        }
        native::frame_rect(self.native_of(id)?)
    }

    /// See [`Ui::move_window`](crate::Ui::move_window).
    pub fn move_to(&self, id: WindowId, x: f64, y: f64) -> bool {
        self.native_of(id)
            .is_some_and(|native| native::move_frame(native, x, y))
    }

    /// The user starts to move window `native` (its title bar or caption region): remembers where
    /// every docking window is. Nothing when the window does not dock.
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "docking is implemented on Windows only")
    )]
    pub fn begin_drag(&self, native: usize) {
        let docking = {
            let registry = self.registry.borrow();
            let Some(entry) = registry.open().find(|e| e.native == native) else {
                return;
            };
            entry.docking
        };
        if !docking.enabled {
            return;
        }
        let layout = self.layout();
        let Some(dragged) = layout.natives.iter().position(|&n| n == native) else {
            return;
        };
        let start = layout.rects[dragged];
        let drag = dock::Drag::begin(layout.rects, layout.editor, dragged);
        self.drag.replace(Some(DragState {
            native,
            natives: layout.natives,
            drag,
            docking,
            start,
        }));
    }

    /// The window being dragged is to move by `dx`, `dy` (physical pixels) from where the drag
    /// started, on a screen at `scale` whose work area is `area`. Moves the windows it carries
    /// and returns the dragged window's visible bounds after snapping; `None` when no drag of
    /// `native` is in progress (the window then goes where the system puts it).
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "docking is implemented on Windows only")
    )]
    pub fn drag_to(
        &self,
        native: usize,
        dx: f64,
        dy: f64,
        scale: f64,
        area: Option<Rect>,
    ) -> Option<Rect> {
        let state = self.drag.borrow();
        let state = state.as_ref().filter(|s| s.native == native)?;
        let targets = state.docking.targets;
        let to = dock::SnapTo {
            threshold: dock::threshold_px(state.docking.threshold, scale),
            windows: targets.windows,
            editor: targets.editor,
            screen: targets.screen,
        };
        let areas: Vec<Rect> = area.into_iter().collect();
        let mut dragged = state.start.offset(dx, dy);
        for (i, rect) in state.drag.moved(dx, dy, to, &areas) {
            let other = state.natives[i];
            if other == native {
                dragged = rect;
            } else {
                move_or_log(other, rect.left, rect.top);
            }
        }
        Some(dragged)
    }

    /// The drag ended.
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "docking is implemented on Windows only")
    )]
    pub fn end_drag(&self) {
        self.drag.replace(None);
        self.editor_last.set(native::editor_rect(self.editor.get()));
    }

    /// Called at the editor's checks (about every 16 ms) while external windows are open: when
    /// the editor window moved since the last look (the host's window was moved), the windows of
    /// its group follow. A change of the editor's size moves nothing.
    #[cfg_attr(
        not(windows),
        expect(
            dead_code,
            reason = "macOS child windows follow the host's window themselves"
        )
    )]
    pub fn follow_editor(&self) {
        if self.registry.borrow().open().next().is_none() || self.drag.borrow().is_some() {
            self.editor_last.set(None);
            return;
        }
        let now = native::editor_rect(self.editor.get());
        let Some((old, now)) = self.editor_last.replace(now).zip(now) else {
            return;
        };
        let (dx, dy) = (now.left - old.left, now.top - old.top);
        let resized =
            (now.width() - old.width()).abs() > 0.5 || (now.height() - old.height()).abs() > 0.5;
        if (dx == 0.0 && dy == 0.0) || resized {
            return;
        }
        let mut layout = self.layout();
        if layout.editor.is_some() {
            // The rectangles of the windows only (the editor's is the new one).
            layout.rects.remove(0);
            layout.natives.remove(0);
        }
        for i in dock::followers(old, &layout.rects) {
            let rect = layout.rects[i];
            move_or_log(layout.natives[i], rect.left + dx, rect.top + dy);
        }
    }

    /// Tells the editor something happened ([`WindowEvent`]) and wakes it.
    pub fn notify(&self, event: WindowEvent) {
        self.registry.borrow_mut().push_event(event);
        self.editor_redraw.store(true, Ordering::Release);
    }

    /// See [`Ui::close_window`](crate::Ui::close_window).
    pub fn close(&self, id: WindowId) -> bool {
        let Some(native) = self.registry.borrow_mut().begin_close(id) else {
            return false;
        };
        native::close_later(native);
        // The editor may show which windows are open.
        self.editor_redraw.store(true, Ordering::Release);
        true
    }

    /// Closes every window at once (the editor closes): each is dropped outside the borrow.
    pub fn close_all(&self) {
        let views = self.registry.borrow_mut().take_all();
        drop(views);
        self.drag.replace(None);
    }

    /// Finishes the close of the window of `native` (posted by `close`): drops it.
    pub fn finish_close(&self, native: usize) {
        let view = self.registry.borrow_mut().take(native);
        drop(view);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    /// A window that counts its drops.
    struct Counted(Rc<Cell<u32>>);

    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.set(self.0.get() + 1);
        }
    }

    fn registry(n: u32, dropped: &Rc<Cell<u32>>) -> Registry<Counted> {
        let mut r = Registry::new();
        for i in 0..n {
            r.insert(
                WindowId(i),
                100 + i as usize,
                DockOptions::default(),
                Box::new(Counted(dropped.clone())),
            )
            .unwrap();
        }
        r
    }

    #[test]
    fn closing_the_editor_drops_every_window_closing_ones_too() {
        let dropped = Rc::new(Cell::new(0));
        let mut r = registry(3, &dropped);
        assert_eq!(r.begin_close(WindowId(1)), Some(101));
        drop(r.take_all());
        assert_eq!(dropped.get(), 3);
        assert_eq!(r.open().count(), 0);
    }

    #[test]
    fn a_closing_window_frees_its_id_at_once_and_goes_when_taken() {
        let dropped = Rc::new(Cell::new(0));
        let mut r = registry(2, &dropped);
        assert!(r.is_open(WindowId(0)));
        r.begin_close(WindowId(0));
        assert!(!r.is_open(WindowId(0)));
        assert_eq!(r.id_of(100), None);
        assert_eq!(r.begin_close(WindowId(0)), None, "closed once");
        r.insert(
            WindowId(0),
            200,
            DockOptions::default(),
            Box::new(Counted(dropped.clone())),
        )
        .unwrap();
        assert_eq!(dropped.get(), 0);
        drop(r.take(100));
        assert_eq!(dropped.get(), 1);
        let open: Vec<_> = r.open().map(|e| e.id).collect();
        assert_eq!(open, vec![Some(WindowId(1)), Some(WindowId(0))]);
    }

    #[test]
    fn ids_in_use_and_the_editor_id_are_refused() {
        let dropped = Rc::new(Cell::new(0));
        let mut r = registry(1, &dropped);
        assert_eq!(r.check_id(WindowId(0)), Err(WindowError::IdInUse));
        assert_eq!(r.check_id(WindowId::EDITOR), Err(WindowError::IdInUse));
        let refused = r.insert(
            WindowId(0),
            300,
            DockOptions::default(),
            Box::new(Counted(dropped.clone())),
        );
        assert_eq!(refused, Err(WindowError::IdInUse));
        assert_eq!(dropped.get(), 1, "the refused window is dropped");
    }

    #[test]
    fn events_are_kept_until_taken() {
        let w = Windows::new(Arc::new(AtomicBool::new(false)));
        w.notify(WindowEvent::Closed(WindowId(4)));
        assert!(
            w.editor_redraw.load(Ordering::Acquire),
            "the editor is woken"
        );
        assert_eq!(
            w.registry.borrow_mut().take_events(),
            vec![WindowEvent::Closed(WindowId(4))]
        );
        assert!(w.registry.borrow_mut().take_events().is_empty());
    }

    #[test]
    fn options_are_validated() {
        assert_eq!(WindowOptions::default().validate(), Ok(()));
        let invalid =
            |o: WindowOptions| matches!(o.validate(), Err(WindowError::InvalidOptions(_)));
        let base = WindowOptions::default;
        assert!(invalid(WindowOptions {
            size: (0.0, 10.0),
            ..base()
        }));
        assert!(invalid(WindowOptions {
            size: (f64::NAN, 10.0),
            ..base()
        }));
        assert!(invalid(WindowOptions {
            size: (20_000.0, 10.0),
            ..base()
        }));
        assert!(invalid(WindowOptions {
            min_size: Some((400.0, 10.0)),
            ..base()
        }));
        assert!(invalid(WindowOptions {
            max_size: Some((100.0, 1000.0)),
            ..base()
        }));
        assert!(invalid(WindowOptions {
            placement: Placement::Screen {
                x: f64::INFINITY,
                y: 0.0
            },
            ..base()
        }));
        let docking = DockOptions {
            threshold: -1.0,
            ..Default::default()
        };
        assert!(invalid(WindowOptions { docking, ..base() }));
        assert!(invalid(WindowOptions {
            decorations: Decorations::Frameless {
                rounded: true,
                shadow: true,
                resize_border: f64::NAN
            },
            ..base()
        }));
        assert_eq!(
            WindowOptions {
                min_size: Some((320.0, 240.0)),
                max_size: Some((320.0, 240.0)),
                placement: Placement::Editor { x: -10.0, y: 0.0 },
                ..base()
            }
            .validate(),
            Ok(())
        );
    }

    #[test]
    fn the_resize_border_finds_edges_and_corners() {
        let at = |x, y| edge_at(x, y, 100.0, 50.0, 6.0);
        assert_eq!(at(50.0, 25.0), None);
        assert_eq!(at(2.0, 25.0), Some(Edge::Left));
        assert_eq!(at(97.0, 25.0), Some(Edge::Right));
        assert_eq!(at(50.0, 1.0), Some(Edge::Top));
        assert_eq!(at(50.0, 49.0), Some(Edge::Bottom));
        assert_eq!(at(1.0, 1.0), Some(Edge::TopLeft));
        assert_eq!(at(99.0, 1.0), Some(Edge::TopRight));
        assert_eq!(at(1.0, 49.0), Some(Edge::BottomLeft));
        assert_eq!(at(99.0, 49.0), Some(Edge::BottomRight));
        assert_eq!(edge_at(1.0, 1.0, 100.0, 50.0, 0.0), None);
    }

    #[test]
    fn the_border_comes_before_the_editor_and_needs_a_resizable_window() {
        let size = (100.0, 50.0);
        let caption = || HitTest::Caption;
        assert_eq!(
            frameless_hit((2.0, 2.0), size, 6.0, true, caption),
            HitTest::Resize(Edge::TopLeft)
        );
        assert_eq!(
            frameless_hit((50.0, 2.0), size, 6.0, false, caption),
            HitTest::Caption,
            "no border on a fixed window"
        );
        assert_eq!(
            frameless_hit((50.0, 25.0), size, 0.0, true, || HitTest::Resize(
                Edge::Bottom
            )),
            HitTest::Resize(Edge::Bottom),
            "the editor's own grip"
        );
        assert_eq!(
            frameless_hit((50.0, 25.0), size, 6.0, false, || HitTest::Resize(
                Edge::Bottom
            )),
            HitTest::Client,
            "a fixed window does not resize"
        );
        let mut asked = false;
        frameless_hit((99.0, 25.0), size, 6.0, true, || {
            asked = true;
            HitTest::Client
        });
        assert!(!asked, "the editor is not asked on the border");
    }

    #[test]
    fn resizing_moves_only_the_dragged_edges_within_the_limits() {
        let start = Rect::new(100.0, 200.0, 400.0, 400.0); // 300 × 200
        let r = |edge, d| resized(start, edge, d, Some((200.0, 150.0)), Some((500.0, 300.0)));
        assert_eq!(
            r(Edge::Right, (50.0, 30.0)),
            Rect::new(100.0, 200.0, 450.0, 400.0)
        );
        assert_eq!(
            r(Edge::Left, (-40.0, 0.0)),
            Rect::new(60.0, 200.0, 400.0, 400.0)
        );
        assert_eq!(
            r(Edge::Top, (0.0, 20.0)),
            Rect::new(100.0, 220.0, 400.0, 400.0)
        );
        assert_eq!(
            r(Edge::BottomRight, (10.0, 10.0)),
            Rect::new(100.0, 200.0, 410.0, 410.0)
        );
        assert_eq!(
            r(Edge::TopLeft, (-10.0, -10.0)),
            Rect::new(90.0, 190.0, 400.0, 400.0)
        );
        // Limits: the moving edge stops, the opposite one stays.
        assert_eq!(
            r(Edge::Left, (250.0, 0.0)),
            Rect::new(200.0, 200.0, 400.0, 400.0),
            "min width"
        );
        assert_eq!(
            r(Edge::Right, (900.0, 0.0)),
            Rect::new(100.0, 200.0, 600.0, 400.0),
            "max width"
        );
        assert_eq!(
            r(Edge::Top, (0.0, -500.0)),
            Rect::new(100.0, 100.0, 400.0, 400.0),
            "max height"
        );
        assert_eq!(
            r(Edge::BottomLeft, (500.0, -500.0)),
            Rect::new(200.0, 200.0, 400.0, 350.0),
            "both minimums"
        );
        // Without limits: 1 to 16384.
        assert_eq!(
            resized(start, Edge::Right, (-1000.0, 0.0), None, None),
            Rect::new(100.0, 200.0, 101.0, 400.0)
        );
        assert_eq!(
            resized(start, Edge::Bottom, (0.0, 1.0e6), None, None),
            Rect::new(100.0, 200.0, 400.0, 200.0 + MAX_SIDE)
        );
    }
}

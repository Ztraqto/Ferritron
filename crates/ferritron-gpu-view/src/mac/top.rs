//! (2.2) External windows on macOS: an `NSWindow` of a subclass of this library (its own
//! delegate) whose content view holds the editor view of `super` (the same input and drawing).
//! Type-checked only: never run on a Mac. No docking (the windows are where the user puts them;
//! owned windows are child windows of the host's window and move with it) and no taskbar option.
//! A frameless window is moved by AppKit (`performWindowDragWithEvent:` on a caption part) and
//! resized by its view: a press on a resize part (the options' border, or the editor's
//! `HitTest::Resize`) starts a resize that follows the pointer on the screen until the release.

use super::{Canvas, View, backing_scale, make_view, primary_height, view_screen_rect, yes};
use crate::dock::Rect;
use crate::external::{
    Decorations, Edge, HitTest, Placement, WindowError, WindowEvent, WindowId, WindowOptions,
    Windows, frameless_hit, resized,
};
use crate::{GpuEditor, Input, Ui};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::{Rc, Weak};
use std::sync::OnceLock;

// NSWindowStyleMask
const TITLED: usize = 1 << 0;
const CLOSABLE: usize = 1 << 1;
const MINIATURIZABLE: usize = 1 << 2;
const RESIZABLE: usize = 1 << 3;
/// NSBackingStoreBuffered.
const BUFFERED: usize = 2;
/// NSFloatingWindowLevel.
const FLOATING: isize = 3;
/// NSWindowAbove.
const ABOVE: isize = 1;
/// NSViewWidthSizable | NSViewHeightSizable.
const SIZABLE: usize = 2 | 16;
const CORNER_RADIUS: f64 = 10.0;

thread_local! {
    /// The external windows by their `NSWindow`: the editor's windows and the view inside.
    static WINDOWS: RefCell<HashMap<usize, (Weak<Windows>, *mut View)>> = RefCell::new(HashMap::new());
}

/// What makes a view an external window.
pub(crate) struct Top {
    /// The resize border (logical pixels) of a frameless window; `None` for a framed one.
    frameless: Option<f64>,
    resizable: bool,
    min: Option<(f64, f64)>,
    max: Option<(f64, f64)>,
    /// The resize the user is dragging (frameless windows resize here, not in AppKit).
    resizing: Option<Resizing>,
    /// The pointer is over a resize part: the editor was told it left.
    on_border: bool,
}

/// A resize of a frameless window, from the press on one of its resize parts.
#[derive(Clone, Copy)]
struct Resizing {
    edge: Edge,
    /// The window's frame at the press: points, y downwards (AppKit's y negated).
    frame: Rect,
    /// The pointer at the press, in the same units.
    pointer: (f64, f64),
}

/// What the view does with a pointer move over an external window.
pub(super) enum Moved {
    /// A resize goes on: the window takes this frame (AppKit's points), outside the view's code.
    Resize(CGRect),
    /// Over a resize part: the pointer shows it, the editor gets nothing.
    Border,
}

// NSCursorFrameResizePosition and NSCursorFrameResizeDirectionsAll (macOS 15).
const POSITION_TOP: usize = 1 << 0;
const POSITION_LEFT: usize = 1 << 1;
const POSITION_BOTTOM: usize = 1 << 2;
const POSITION_RIGHT: usize = 1 << 3;
const DIRECTIONS_ALL: usize = (1 << 0) | (1 << 1);

/// An external window held by the editor's `Windows`: closed when dropped.
pub(crate) struct Window {
    view: *mut View,
    window: Retained<AnyObject>,
}

impl Drop for Window {
    fn drop(&mut self) {
        let native = Retained::as_ptr(&self.window) as usize;
        WINDOWS.with(|w| w.borrow_mut().remove(&native));
        // SAFETY: the view was made by `open` with `Box::into_raw` and is closed only here.
        unsafe { super::close(self.view.cast()) };
        unsafe {
            let window = &*self.window;
            let _: () = msg_send![window, setDelegate: std::ptr::null_mut::<AnyObject>()];
            let parent: *mut AnyObject = msg_send![window, parentWindow];
            if let Some(parent) = parent.as_ref() {
                let _: () = msg_send![parent, removeChildWindow: window];
            }
            let _: () = msg_send![window, orderOut: std::ptr::null_mut::<AnyObject>()];
            let _: () = msg_send![window, close];
        }
    }
}

/// What point `x`, `y` (logical) of `view` is: the resize border of a resizable frameless
/// window first, then the editor's `hit_test`, as on Windows (`frameless_hit`). `Client` for
/// the editor's own view and framed windows.
pub(super) fn hit(view: &mut View, x: f64, y: f64) -> HitTest {
    let Some((border, resizable)) = view
        .top
        .as_ref()
        .and_then(|t| Some((t.frameless?, t.resizable)))
    else {
        return HitTest::Client;
    };
    let size = (view.canvas.ui().width(), view.canvas.ui().height());
    let canvas = &mut view.canvas;
    frameless_hit((x, y), size, border, resizable, || {
        canvas
            .editor(|editor, _, ui| editor.hit_test(x, y, ui))
            .unwrap_or_default()
    })
}

/// The pointer on the screen: points, y downwards (AppKit's y negated: one system over every
/// screen, without the primary screen's height).
fn pointer() -> Option<(f64, f64)> {
    let point: CGPoint = unsafe { msg_send![AnyClass::get(c"NSEvent")?, mouseLocation] };
    Some((point.x, -point.y))
}

/// The frame of `window` in points, y downwards (see `pointer`).
fn frame_down(window: &AnyObject) -> Rect {
    let f: CGRect = unsafe { msg_send![window, frame] };
    Rect::new(
        f.origin.x,
        -(f.origin.y + f.size.height),
        f.origin.x + f.size.width,
        -f.origin.y,
    )
}

/// A press on resize part `edge` of `view`'s window `window`: the resize starts.
pub(super) fn begin_resize(view: &mut View, window: &AnyObject, edge: Edge) {
    let Some(top) = view.top.as_mut() else {
        return;
    };
    let Some(pointer) = pointer() else {
        return;
    };
    top.resizing = Some(Resizing {
        edge,
        frame: frame_down(window),
        pointer,
    });
    edge_cursor(edge);
}

/// The press of a resize ends: whether there was one (the release is then not the editor's).
pub(super) fn end_resize(view: &mut View) -> bool {
    view.top
        .as_mut()
        .is_some_and(|top| top.resizing.take().is_some())
}

/// A pointer move at `x`, `y` (logical) over `view`: a resize going on, a resize part under the
/// pointer, or `None` (the editor's move).
pub(super) fn moved(view: &mut View, x: f64, y: f64) -> Option<Moved> {
    let top = view.top.as_ref()?;
    if let Some(r) = top.resizing {
        let (px, py) = pointer()?;
        let to = resized(
            r.frame,
            r.edge,
            (px - r.pointer.0, py - r.pointer.1),
            top.min,
            top.max,
        );
        edge_cursor(r.edge);
        // Back to AppKit's points (y upwards).
        return Some(Moved::Resize(CGRect::new(
            CGPoint::new(to.left, -to.bottom),
            CGSize::new(to.right - to.left, to.bottom - to.top),
        )));
    }
    if top.frameless.is_none() || !top.resizable {
        return None;
    }
    match hit(view, x, y) {
        HitTest::Resize(edge) => {
            edge_cursor(edge);
            let top = view.top.as_mut()?;
            if !std::mem::replace(&mut top.on_border, true) {
                view.canvas.input(Input::Leave);
            }
            Some(Moved::Border)
        }
        _ => {
            if let Some(top) = view.top.as_mut() {
                top.on_border = false;
            }
            None
        }
    }
}

/// Window `window` takes frame `frame` (AppKit's points) from a resize: `windowDidResize:` then
/// gives the view (and the editor) the new size; the backing scale does not change.
pub(super) fn set_frame(window: &AnyObject, frame: CGRect) {
    unsafe {
        let _: () = msg_send![window, setFrame: frame, display: Bool::YES];
    }
}

/// Shows the pointer for resizing from `edge`: the system's frame resize pointers from macOS 15
/// (`frameResizeCursorFromPosition:inDirections:`); before, the left-right and up-down pointers
/// for the sides and the crosshair for the corners (AppKit had no public diagonal pointer).
fn edge_cursor(edge: Edge) {
    let Some(class) = AnyClass::get(c"NSCursor") else {
        return;
    };
    let position = match edge {
        Edge::Left => POSITION_LEFT,
        Edge::Right => POSITION_RIGHT,
        Edge::Top => POSITION_TOP,
        Edge::Bottom => POSITION_BOTTOM,
        Edge::TopLeft => POSITION_TOP | POSITION_LEFT,
        Edge::TopRight => POSITION_TOP | POSITION_RIGHT,
        Edge::BottomLeft => POSITION_BOTTOM | POSITION_LEFT,
        Edge::BottomRight => POSITION_BOTTOM | POSITION_RIGHT,
    };
    unsafe {
        let frame_resize: Bool = msg_send![
            class,
            respondsToSelector: sel!(frameResizeCursorFromPosition:inDirections:)
        ];
        let shape: *mut AnyObject = if frame_resize.as_bool() {
            msg_send![class, frameResizeCursorFromPosition: position, inDirections: DIRECTIONS_ALL]
        } else {
            match edge {
                Edge::Left | Edge::Right => msg_send![class, resizeLeftRightCursor],
                Edge::Top | Edge::Bottom => msg_send![class, resizeUpDownCursor],
                _ => msg_send![class, crosshairCursor],
            }
        };
        if let Some(shape) = shape.as_ref() {
            let _: () = msg_send![shape, set];
        }
    }
}

/// Where the keys an external window's editor does not want go: the responder after the
/// editor's view (the host's). `None` for the editor's own view.
pub(super) fn key_responder(view: &View) -> Option<Retained<AnyObject>> {
    view.top.as_ref()?;
    let editor = view.canvas.ui().windows().editor.get() as *mut AnyObject;
    let editor = unsafe { editor.as_ref() }?;
    let next: *mut AnyObject = unsafe { msg_send![editor, nextResponder] };
    // SAFETY: a live responder; retained for the call.
    unsafe { Retained::retain(next) }
}

/// The backing scale of an external window changed: its editor and the editor that opened it
/// are told.
pub(super) fn scale_changed(view: &mut View) {
    let scale = view.canvas.scale;
    let Some(id) = view.canvas.ui().window_id() else {
        return;
    };
    view.canvas.input(Input::ScaleChanged(scale));
    view.canvas
        .ui()
        .windows()
        .notify(WindowEvent::ScaleChanged { id, scale });
}

fn window_of(native: usize) -> Option<&'static AnyObject> {
    unsafe { (native as *const AnyObject).as_ref() }
}

fn scale_of(window: &AnyObject) -> f64 {
    let scale: f64 = unsafe { msg_send![window, backingScaleFactor] };
    if scale > 0.0 { scale } else { 1.0 }
}

/// The frame of window `native` on the screen: physical pixels from the top left.
pub(crate) fn frame_rect(native: usize) -> Option<Rect> {
    let window = window_of(native)?;
    let frame: CGRect = unsafe { msg_send![window, frame] };
    let scale = scale_of(window);
    Some(Rect::from_array(super::flipped(
        frame,
        primary_height()?,
        scale,
    )))
}

/// The editor view `editor` on the screen.
pub(crate) fn editor_rect(editor: usize) -> Option<Rect> {
    view_screen_rect(editor).map(Rect::from_array)
}

/// Moves window `native` so that its top left corner is at `x`, `y` (physical pixels from the
/// top left of the screen).
pub(crate) fn move_frame(native: usize, x: f64, y: f64) -> bool {
    let (Some(window), Some(primary)) = (window_of(native), primary_height()) else {
        return false;
    };
    let scale = scale_of(window);
    let frame: CGRect = unsafe { msg_send![window, frame] };
    let origin = CGPoint::new(x / scale, primary - y / scale - frame.size.height);
    unsafe {
        let _: () = msg_send![window, setFrameOrigin: origin];
    }
    true
}

/// Hides window `native` now and finishes its close from the run loop.
pub(crate) fn close_later(native: usize) {
    let Some(window) = window_of(native) else {
        return;
    };
    unsafe {
        let _: () = msg_send![window, orderOut: std::ptr::null_mut::<AnyObject>()];
        let _: () = msg_send![window, performSelector: sel!(ferritronCloseLater), withObject: std::ptr::null_mut::<AnyObject>(), afterDelay: 0.0f64];
    }
}

/// The editor's windows and view of external window `this`.
fn entry(this: &AnyObject) -> Option<(Rc<Windows>, *mut View)> {
    let native = this as *const AnyObject as usize;
    let (windows, view) = WINDOWS.with(|w| w.borrow().get(&native).cloned())?;
    Some((windows.upgrade()?, view))
}

/// `ferritronCloseLater`: the close started by `close_later` ends here.
extern "C-unwind" fn close_now(this: &AnyObject, _cmd: Sel) {
    let Some((windows, _)) = entry(this) else {
        return;
    };
    let native = this as *const AnyObject as usize;
    if catch_unwind(AssertUnwindSafe(|| windows.finish_close(native))).is_err() {
        ferritron_core::log!("gpu-view", "an external window panicked while it closed");
    }
}

/// `windowShouldClose:`: the user closed the window. The editor is told, and the window goes
/// after this event (so the answer is no).
extern "C-unwind" fn should_close(this: &AnyObject, _cmd: Sel, _sender: *mut AnyObject) -> Bool {
    let Some((windows, view)) = entry(this) else {
        return Bool::YES;
    };
    // SAFETY: the view lives while its window is in `WINDOWS`.
    if let Some(id) = unsafe { view.as_ref() }.and_then(|v| v.canvas.ui().window_id()) {
        windows.close(id);
        windows.notify(WindowEvent::Closed(id));
    }
    Bool::NO
}

/// `windowDidResize:`: the view takes the content view's new size.
extern "C-unwind" fn did_resize(this: &AnyObject, _cmd: Sel, _notification: *mut AnyObject) {
    let Some((_, view)) = entry(this) else {
        return;
    };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: as in `should_close`; AppKit calls this on the main thread, outside the view's code.
        let Some(view) = (unsafe { view.as_mut() }) else {
            return;
        };
        let content: *mut AnyObject = unsafe { msg_send![this, contentView] };
        let Some(content) = (unsafe { content.as_ref() }) else {
            return;
        };
        let bounds: CGRect = unsafe { msg_send![content, bounds] };
        view.points = (
            bounds.size.width.round().max(1.0) as u32,
            bounds.size.height.round().max(1.0) as u32,
        );
        view.layout();
    }));
}

/// The NSWindow subclass of this copy of the backend (named after a function's address, as the
/// view's class).
fn window_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let superclass = AnyClass::get(c"NSWindow")?;
        let name = CString::new(format!(
            "FerritronExternalWindow{:x}",
            close_now as *const () as usize
        ))
        .ok()?;
        let mut builder = ClassBuilder::new(&name, superclass)?;
        unsafe {
            // Frameless windows are not key windows otherwise (no keys, no text).
            builder.add_method(
                sel!(canBecomeKeyWindow),
                yes as extern "C-unwind" fn(_, _) -> _,
            );
            builder.add_method(
                sel!(windowShouldClose:),
                should_close as extern "C-unwind" fn(_, _, _) -> _,
            );
            builder.add_method(
                sel!(windowDidResize:),
                did_resize as extern "C-unwind" fn(_, _, _),
            );
            builder.add_method(
                sel!(ferritronCloseLater),
                close_now as extern "C-unwind" fn(_, _),
            );
        }
        Some(builder.register())
    })
}

/// Whether this process is an app extension (an AUv3's): it cannot show windows of its own.
fn in_app_extension() -> bool {
    unsafe {
        let Some(class) = AnyClass::get(c"NSBundle") else {
            return false;
        };
        let bundle: *mut AnyObject = msg_send![class, mainBundle];
        let Some(bundle) = bundle.as_ref() else {
            return false;
        };
        let path: *mut AnyObject = msg_send![bundle, bundlePath];
        let Some(path) = path.as_ref() else {
            return false;
        };
        let utf8: *const c_char = msg_send![path, UTF8String];
        !utf8.is_null() && CStr::from_ptr(utf8).to_bytes().ends_with(b".appex")
    }
}

fn ns_string(text: &str) -> Option<Retained<AnyObject>> {
    let text = CString::new(text.replace('\0', "")).ok()?;
    unsafe { msg_send![AnyClass::get(c"NSString")?, stringWithUTF8String: text.as_ptr()] }
}

/// The editor view on the screen in AppKit's points (from the bottom left).
fn editor_points(editor: &AnyObject) -> Option<CGRect> {
    unsafe {
        let window: *mut AnyObject = msg_send![editor, window];
        let window = window.as_ref()?;
        let bounds: CGRect = msg_send![editor, bounds];
        let in_window: CGRect =
            msg_send![editor, convertRect: bounds, toView: std::ptr::null_mut::<AnyObject>()];
        Some(msg_send![window, convertRectToScreen: in_window])
    }
}

/// The content rectangle of a window with `options` in AppKit's points.
fn content_rect(options: &WindowOptions, editor: CGRect, scale: f64) -> Option<CGRect> {
    let (w, h) = options.size;
    let (x, y) = match options.placement {
        Placement::CenterOnEditor => (
            editor.origin.x + (editor.size.width - w) / 2.0,
            editor.origin.y + (editor.size.height - h) / 2.0,
        ),
        Placement::Editor { x, y } => (
            editor.origin.x + x,
            editor.origin.y + editor.size.height - y - h,
        ),
        Placement::Screen { x, y } => (x / scale, primary_height()? - y / scale - h),
    };
    Some(CGRect::new(CGPoint::new(x, y), CGSize::new(w, h)))
}

/// See [`Ui::open_window`](crate::Ui::open_window).
pub(crate) fn open<E: GpuEditor>(
    ui: &Ui,
    id: WindowId,
    options: &WindowOptions,
) -> Result<(), WindowError> {
    if in_app_extension() {
        return Err(WindowError::Unsupported);
    }
    let windows = ui.windows().clone();
    let editor = unsafe { (windows.editor.get() as *const AnyObject).as_ref() }
        .ok_or(WindowError::NoEditorWindow)?;
    let editor_window: *mut AnyObject = unsafe { msg_send![editor, window] };
    let editor_window = unsafe { editor_window.as_ref() }.ok_or(WindowError::NoEditorWindow)?;
    let class = window_class().ok_or(WindowError::Failed)?;
    let scale = backing_scale(editor);
    let rect = editor_points(editor)
        .and_then(|e| content_rect(options, e, scale))
        .ok_or(WindowError::Failed)?;
    let resizable = if options.resizable { RESIZABLE } else { 0 };
    let (mask, frameless) = match options.decorations {
        Decorations::Framed => {
            let minimize = if options.owned { 0 } else { MINIATURIZABLE };
            (TITLED | CLOSABLE | minimize | resizable, None)
        }
        // NSWindowStyleMaskBorderless (0), without NSWindowStyleMaskResizable: AppKit's own
        // edges of a borderless window are a few points outside it, of a fixed width, and know
        // nothing of the editor's `hit_test`. The view resizes the window itself instead
        // (`moved`), from the options' border and the editor's `Resize` parts, as on Windows.
        Decorations::Frameless { resize_border, .. } => (0, Some(resize_border)),
    };
    let window: Option<Retained<AnyObject>> = unsafe {
        let allocated: Allocated<AnyObject> = msg_send![class, alloc];
        msg_send![allocated, initWithContentRect: rect, styleMask: mask, backing: BUFFERED, defer: Bool::NO]
    };
    let window = window.ok_or(WindowError::Failed)?;
    unsafe {
        let w = &*window;
        let _: () = msg_send![w, setReleasedWhenClosed: Bool::NO];
        let _: () = msg_send![w, setDelegate: w];
        if let Some(title) = ns_string(&options.title) {
            let _: () = msg_send![w, setTitle: &*title];
        }
        if let Some((mw, mh)) = options.min_size {
            let _: () = msg_send![w, setContentMinSize: CGSize::new(mw, mh)];
        }
        if let Some((mw, mh)) = options.max_size {
            let _: () = msg_send![w, setContentMaxSize: CGSize::new(mw, mh)];
        }
        if options.always_on_top {
            let _: () = msg_send![w, setLevel: FLOATING];
        }
        if let Decorations::Frameless {
            rounded, shadow, ..
        } = options.decorations
        {
            style_frameless(w, rounded, shadow);
        }
    }
    let content: *mut AnyObject = unsafe { msg_send![&*window, contentView] };
    let content = unsafe { content.as_ref() }.ok_or(WindowError::Failed)?;
    let points = (options.size.0.round() as u32, options.size.1.round() as u32);
    let view = make_view(
        content,
        points,
        Some(Top {
            frameless,
            resizable: options.resizable,
            min: options.min_size,
            max: options.max_size,
            resizing: None,
            on_border: false,
        }),
        |surface, again, pixels, backing, raw| {
            let window_ui = ui.for_window(id, options.size, backing);
            Canvas::with_ui::<E>(surface, again, window_ui, pixels, backing, raw)
        },
    )
    .ok_or(WindowError::Failed)?;
    unsafe {
        let _: () = msg_send![&*view.ns_view, setAutoresizingMask: SIZABLE];
    }
    let native = Retained::as_ptr(&window) as usize;
    let view = Box::into_raw(view);
    WINDOWS.with(|w| {
        w.borrow_mut()
            .insert(native, (Rc::downgrade(&windows), view))
    });
    let external = Window {
        view,
        window: window.clone(),
    };
    windows
        .registry
        .borrow_mut()
        .insert(id, native, options.docking, Box::new(external))?;
    unsafe {
        if options.owned {
            let _: () = msg_send![editor_window, addChildWindow: &*window, ordered: ABOVE];
        }
        // Shown without taking the keyboard from the host.
        let _: () = msg_send![&*window, orderFront: std::ptr::null_mut::<AnyObject>()];
    }
    Ok(())
}

/// A frameless window's shadow and corners (the content view's layer, clipped, on a clear window).
unsafe fn style_frameless(window: &AnyObject, rounded: bool, shadow: bool) {
    unsafe {
        let _: () = msg_send![window, setHasShadow: Bool::new(shadow)];
        if !rounded {
            return;
        }
        let Some(color) = AnyClass::get(c"NSColor") else {
            return;
        };
        let clear: *mut AnyObject = msg_send![color, clearColor];
        let _: () = msg_send![window, setOpaque: Bool::NO];
        let _: () = msg_send![window, setBackgroundColor: clear];
        let content: *mut AnyObject = msg_send![window, contentView];
        let Some(content) = content.as_ref() else {
            return;
        };
        let _: () = msg_send![content, setWantsLayer: Bool::YES];
        let layer: *mut AnyObject = msg_send![content, layer];
        if let Some(layer) = layer.as_ref() {
            let _: () = msg_send![layer, setCornerRadius: CORNER_RADIUS];
            let _: () = msg_send![layer, setMasksToBounds: Bool::YES];
        }
    }
}

//! macOS implementation: an NSView subview of the host's NSView with a wgpu
//! (Metal) surface. Its event methods turn mouse and key events into
//! [`Input`], and a run loop timer redraws when parameters change.
//!
//! Sizes from the host are points (logical); the surface is the size in
//! pixels at the window's backing scale (2 on Retina screens).
//!
//! The surface draws into a plain `CAMetalLayer` this view makes, a sublayer of
//! the view's own layer. (wgpu's own way from an NSView, raw-window-metal,
//! registers an Objective-C class under a fixed name: a second copy of that
//! code in the process, such as the same plugin as AU and VST3, panicked and
//! its editor stayed empty.) Without Metal (most virtual machines) the editor
//! draws on the CPU and each frame becomes the view layer's contents.

use super::common::{Canvas, MakeSurface, instance, open_view};
use super::{Button, GpuEditor, Input, Key, Modifiers};
use ferritron_core::__private::{PluginMeta, UiTimer};
use ferritron_core::Process;
use ferritron_core::abi::ViewHost;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

pub(crate) mod top;

/// About 60 redraw checks per second.
const TICK_MS: u32 = 16;

// NSEventModifierFlags
const SHIFT: usize = 1 << 17;
const CONTROL: usize = 1 << 18;
const OPTION: usize = 1 << 19;
const COMMAND: usize = 1 << 20;

// NSTrackingAreaOptions: mouse moves (and leaving) whenever the view is visible.
const TRACKING_MOUSE_ENTERED_AND_EXITED: usize = 0x01;
const TRACKING_MOUSE_MOVED: usize = 0x02;
const TRACKING_ACTIVE_ALWAYS: usize = 0x80;
const TRACKING_IN_VISIBLE_RECT: usize = 0x200;

thread_local! {
    /// Views by their NSView. Events arrive on the main thread.
    static VIEWS: RefCell<HashMap<usize, *mut View>> = RefCell::new(HashMap::new());
    /// Whether the last key press was one the editor wanted (its characters then are text for it).
    static TAKES_TEXT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct View {
    /// Stops first: no tick may run while the view goes away.
    timer: Option<UiTimer>,
    canvas: Canvas,
    /// Points in the host's units (`set_size`).
    points: (u32, u32),
    /// The surface's layer, a sublayer of the view's layer (hidden while the editor draws on
    /// the CPU).
    metal_layer: Retained<AnyObject>,
    /// Released last, after the surface drawn into it.
    ns_view: Retained<AnyObject>,
    /// (2.2) Set for an external window (`Ui::open_window`).
    top: Option<top::Top>,
}

impl View {
    /// Applies the size in points and the window's current backing scale.
    fn layout(&mut self) {
        let (w, h) = self.points;
        let backing = backing_scale(&self.ns_view);
        unsafe {
            let _: () = msg_send![&*self.ns_view, setFrameSize: CGSize::new(w as f64, h as f64)];
            let layer: *mut AnyObject = msg_send![&*self.ns_view, layer];
            if let Some(layer) = layer.as_ref() {
                let _: () = msg_send![layer, setContentsScale: backing];
            }
            let bounds = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64));
            let _: () = msg_send![&*self.metal_layer, setFrame: bounds];
            let _: () = msg_send![&*self.metal_layer, setContentsScale: backing];
        }
        self.canvas
            .resize(to_pixels(w, backing), to_pixels(h, backing), backing);
        self.show_cpu_frame();
    }

    /// In the CPU mode, shows a frame the canvas drew since the last call: it becomes the view
    /// layer's contents (stretched to the view), and the Metal layer above it is hidden.
    fn show_cpu_frame(&mut self) {
        let on_cpu = self.canvas.on_cpu();
        unsafe {
            let hidden: Bool = msg_send![&*self.metal_layer, isHidden];
            if hidden.as_bool() != on_cpu {
                let _: () = msg_send![&*self.metal_layer, setHidden: Bool::new(on_cpu)];
            }
        }
        if !self.canvas.take_paint_request() {
            return;
        }
        let Some((pixels, (w, h), _)) = self.canvas.cpu_pixels() else {
            return;
        };
        let Some(image) = cg::image(pixels, w, h) else {
            return;
        };
        unsafe {
            let layer: *mut AnyObject = msg_send![&*self.ns_view, layer];
            if let Some(layer) = layer.as_ref() {
                let _: () = msg_send![layer, setContents: image as *mut AnyObject];
            }
            cg::CGImageRelease(image);
        }
    }
}

/// Core Graphics, for the CPU mode's frames.
mod cg {
    use std::ffi::c_void;

    pub type CGImageRef = *mut c_void;

    // CGBitmapInfo: BGRA in memory with premultiplied alpha, as the CPU frames are.
    const ALPHA_PREMULTIPLIED_FIRST: u32 = 2;
    const BYTE_ORDER_32_LITTLE: u32 = 2 << 12;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize)
        -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
        fn CGColorSpaceRelease(space: *mut c_void);
        fn CGDataProviderCreateWithCFData(data: *const c_void) -> *mut c_void;
        fn CGDataProviderRelease(provider: *mut c_void);
        fn CGImageCreate(
            width: usize,
            height: usize,
            bits_per_component: usize,
            bits_per_pixel: usize,
            bytes_per_row: usize,
            space: *mut c_void,
            bitmap_info: u32,
            provider: *mut c_void,
            decode: *const f64,
            should_interpolate: bool,
            intent: i32,
        ) -> CGImageRef;
        pub fn CGImageRelease(image: CGImageRef);
    }

    /// An image of a copy of `pixels` (BGRA, premultiplied, `w` x `h`), or None.
    pub fn image(pixels: &[u8], w: u32, h: u32) -> Option<CGImageRef> {
        let (w, h) = (w as usize, h as usize);
        if w == 0 || h == 0 || pixels.len() < w * h * 4 {
            return None;
        }
        unsafe {
            let data = CFDataCreate(std::ptr::null(), pixels.as_ptr(), (w * h * 4) as isize);
            if data.is_null() {
                return None;
            }
            let provider = CGDataProviderCreateWithCFData(data);
            CFRelease(data);
            if provider.is_null() {
                return None;
            }
            let space = CGColorSpaceCreateDeviceRGB();
            let image = CGImageCreate(
                w,
                h,
                8,
                32,
                w * 4,
                space,
                ALPHA_PREMULTIPLIED_FIRST | BYTE_ORDER_32_LITTLE,
                provider,
                std::ptr::null(),
                false,
                0,
            );
            CGColorSpaceRelease(space);
            CGDataProviderRelease(provider);
            (!image.is_null()).then_some(image)
        }
    }
}

fn to_pixels(points: u32, backing: f64) -> u32 {
    (points as f64 * backing).round() as u32
}

/// Pixels per point of the view's window (or the main screen's).
fn backing_scale(view: &AnyObject) -> f64 {
    unsafe {
        let window: *mut AnyObject = msg_send![view, window];
        let scale: f64 = match window.as_ref() {
            Some(window) => msg_send![window, backingScaleFactor],
            None => {
                let screen: *mut AnyObject =
                    msg_send![AnyClass::get(c"NSScreen").unwrap(), mainScreen];
                match screen.as_ref() {
                    Some(screen) => msg_send![screen, backingScaleFactor],
                    None => 1.0,
                }
            }
        };
        if scale > 0.0 { scale } else { 1.0 }
    }
}

fn with_view(this: &AnyObject, f: impl FnOnce(&mut View)) {
    let view = VIEWS.with(|v| {
        v.borrow()
            .get(&(this as *const AnyObject as usize))
            .copied()
    });
    if let Some(view) = view {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let view = unsafe { &mut *view };
            f(view);
            view.show_cpu_frame();
        }));
    }
}

/// An event's position in the view, in points from the top left (the view is flipped).
fn position(this: &AnyObject, event: *mut AnyObject) -> (f64, f64) {
    unsafe {
        let window_point: CGPoint = msg_send![event, locationInWindow];
        let point: CGPoint = msg_send![this, convertPoint: window_point, fromView: std::ptr::null_mut::<AnyObject>()];
        (point.x, point.y)
    }
}

fn button_of(event: *mut AnyObject) -> Button {
    match unsafe { msg_send![event, buttonNumber] } {
        0isize => Button::Left,
        1isize => Button::Right,
        _ => Button::Middle,
    }
}

fn modifiers_of(event: *mut AnyObject) -> Modifiers {
    let flags: usize = unsafe { msg_send![event, modifierFlags] };
    // Command is the shortcut key on macOS: it counts as ctrl.
    Modifiers {
        shift: flags & SHIFT != 0,
        ctrl: flags & (CONTROL | COMMAND) != 0,
        alt: flags & OPTION != 0,
    }
}

/// The event's text (`characters` or `charactersIgnoringModifiers`).
fn text_of(event: *mut AnyObject, ignoring_modifiers: bool) -> String {
    unsafe {
        let string: *mut AnyObject = if ignoring_modifiers {
            msg_send![event, charactersIgnoringModifiers]
        } else {
            msg_send![event, characters]
        };
        let Some(string) = string.as_ref() else {
            return String::new();
        };
        let utf8: *const std::ffi::c_char = msg_send![string, UTF8String];
        if utf8.is_null() {
            String::new()
        } else {
            CStr::from_ptr(utf8).to_string_lossy().into_owned()
        }
    }
}

/// Virtual key codes of the keys with a meaning; letters and digits by their character.
fn key_of(event: *mut AnyObject) -> Key {
    let code: u16 = unsafe { msg_send![event, keyCode] };
    match code {
        123 => Key::Left,
        124 => Key::Right,
        125 => Key::Down,
        126 => Key::Up,
        115 => Key::Home,
        119 => Key::End,
        116 => Key::PageUp,
        121 => Key::PageDown,
        51 => Key::Backspace,
        117 => Key::Delete,
        36 | 76 => Key::Enter,
        53 => Key::Escape,
        48 => Key::Tab,
        49 => Key::Space,
        other => match text_of(event, true).chars().next() {
            Some(c) if c.is_ascii_alphanumeric() => Key::Character(c.to_ascii_uppercase()),
            _ => Key::Other(other as u32),
        },
    }
}

extern "C-unwind" fn yes(_this: &AnyObject, _cmd: Sel) -> Bool {
    Bool::YES
}

extern "C-unwind" fn yes_for(_this: &AnyObject, _cmd: Sel, _event: *mut AnyObject) -> Bool {
    Bool::YES
}

extern "C-unwind" fn mouse_down(this: &AnyObject, _cmd: Sel, event: *mut AnyObject) {
    let window: *mut AnyObject = unsafe { msg_send![this, window] };
    if let Some(window) = unsafe { window.as_ref() } {
        let _: Bool = unsafe { msg_send![window, makeFirstResponder: this] };
    }
    let (x, y) = position(this, event);
    let button = button_of(event);
    let mut hit = crate::HitTest::Client;
    with_view(this, |view| hit = top::hit(view, x, y));
    if let Some(window) = unsafe { window.as_ref() } {
        match hit {
            crate::HitTest::Client => {}
            // A caption region of a frameless external window: the system moves the window.
            crate::HitTest::Caption => {
                let _: () = unsafe { msg_send![window, performWindowDragWithEvent: event] };
                return;
            }
            // A resize part: the drags until the release resize the window (`mouse_moved`).
            crate::HitTest::Resize(edge) => {
                if button == Button::Left {
                    with_view(this, |view| top::begin_resize(view, window, edge));
                }
                return;
            }
        }
    }
    let clicks: isize = unsafe { msg_send![event, clickCount] };
    with_view(this, |view| {
        view.canvas.input(if clicks == 2 {
            Input::DoubleClick {
                x,
                y,
                button,
                modifiers: modifiers_of(event),
            }
        } else {
            Input::Press {
                x,
                y,
                button,
                modifiers: modifiers_of(event),
            }
        })
    });
}

extern "C-unwind" fn mouse_up(this: &AnyObject, _cmd: Sel, event: *mut AnyObject) {
    let (x, y) = position(this, event);
    let button = button_of(event);
    let mut resized = false;
    with_view(this, |view| resized = top::end_resize(view));
    if resized {
        // The press was the resize's, not the editor's.
        return;
    }
    with_view(this, |view| {
        view.canvas.input(Input::Release {
            x,
            y,
            button,
            modifiers: modifiers_of(event),
        })
    });
}

/// Moves, with or without buttons held (AppKit keeps sending drags to the
/// view the press started in, also outside it).
extern "C-unwind" fn mouse_moved(this: &AnyObject, _cmd: Sel, event: *mut AnyObject) {
    let (x, y) = position(this, event);
    let mut frame = None;
    with_view(this, |view| match top::moved(view, x, y) {
        Some(top::Moved::Resize(to)) => frame = Some(to),
        Some(top::Moved::Border) => {}
        None => {
            view.canvas.input(Input::Move {
                x,
                y,
                modifiers: modifiers_of(event),
            });
            apply_cursor(view.canvas.cursor());
        }
    });
    // Outside the view's code: `windowDidResize:` resizes the view while the frame changes.
    let window: *mut AnyObject = unsafe { msg_send![this, window] };
    if let (Some(frame), Some(window)) = (frame, unsafe { window.as_ref() }) {
        top::set_frame(window, frame);
    }
}

extern "C-unwind" fn mouse_exited(this: &AnyObject, _cmd: Sel, _event: *mut AnyObject) {
    with_view(this, |view| view.canvas.input(Input::Leave));
}

/// Shows the pointer shape the editor asked for (`NSCursor`).
fn apply_cursor(cursor: crate::Cursor) {
    use crate::Cursor;
    let Some(class) = AnyClass::get(c"NSCursor") else {
        return;
    };
    unsafe {
        if cursor == Cursor::Hidden {
            let _: () = msg_send![class, setHiddenUntilMouseMoves: Bool::YES];
            return;
        }
        let shape: *mut AnyObject = match cursor {
            Cursor::Hand => msg_send![class, pointingHandCursor],
            Cursor::Grab => msg_send![class, openHandCursor],
            Cursor::Grabbing | Cursor::Move => msg_send![class, closedHandCursor],
            Cursor::Text => msg_send![class, IBeamCursor],
            Cursor::Crosshair => msg_send![class, crosshairCursor],
            Cursor::ResizeHorizontal => msg_send![class, resizeLeftRightCursor],
            Cursor::ResizeVertical => msg_send![class, resizeUpDownCursor],
            Cursor::NotAllowed => msg_send![class, operationNotAllowedCursor],
            _ => msg_send![class, arrowCursor],
        };
        if let Some(shape) = shape.as_ref() {
            let _: () = msg_send![shape, set];
        }
    }
}

extern "C-unwind" fn scroll_wheel(this: &AnyObject, _cmd: Sel, event: *mut AnyObject) {
    let (x, y) = position(this, event);
    let (dy, dx, precise): (f64, f64, Bool) = unsafe {
        (
            msg_send![event, scrollingDeltaY],
            msg_send![event, scrollingDeltaX],
            msg_send![event, hasPreciseScrollingDeltas],
        )
    };
    // Trackpads report points; a wheel notch is about 10 of them.
    let scale = if precise.as_bool() { 10.0 } else { 1.0 };
    let (delta, delta_x) = (dy / scale, dx / scale);
    if delta != 0.0 || delta_x != 0.0 {
        let modifiers = modifiers_of(event);
        with_view(this, |view| {
            view.canvas.input(Input::Wheel {
                x,
                y,
                delta,
                delta_x,
                modifiers,
            })
        });
    }
}

extern "C-unwind" fn magnify(this: &AnyObject, _cmd: Sel, event: *mut AnyObject) {
    let magnification: f64 = unsafe { msg_send![event, magnification] };
    let factor = 1.0 + magnification;
    if factor == 1.0 || factor <= 0.0 || !factor.is_finite() {
        return;
    }
    let (x, y) = position(this, event);
    let modifiers = modifiers_of(event);
    with_view(this, |view| {
        view.canvas.input(Input::Pinch {
            x,
            y,
            factor,
            modifiers,
        });
    });
}

fn key(this: &AnyObject, event: *mut AnyObject, pressed: bool, superclass: &AnyClass) {
    let (key, modifiers) = (key_of(event), modifiers_of(event));
    let mut wanted = false;
    with_view(this, |view| {
        wanted = view
            .canvas
            .editor(|editor, _, _| editor.wants_key(key, modifiers))
            .unwrap_or(false)
    });
    if pressed {
        TAKES_TEXT.with(|t| t.set(wanted));
    }
    if !wanted {
        let mut host: Option<Retained<AnyObject>> = None;
        with_view(this, |view| host = top::key_responder(view));
        // NSView passes keys it does not handle up the responder chain to the host; an external
        // window's go to the responder after the editor's view.
        unsafe {
            match (host, pressed) {
                (Some(host), true) => {
                    let _: () = msg_send![&*host, keyDown: event];
                }
                (Some(host), false) => {
                    let _: () = msg_send![&*host, keyUp: event];
                }
                (None, true) => {
                    let _: () = msg_send![super(this, superclass), keyDown: event];
                }
                (None, false) => {
                    let _: () = msg_send![super(this, superclass), keyUp: event];
                }
            }
        }
        return;
    }
    let repeat: Bool = unsafe { msg_send![event, isARepeat] };
    with_view(this, |view| {
        view.canvas.input(Input::Key {
            key,
            pressed,
            repeat: pressed && repeat.as_bool(),
            modifiers,
        });
        // With Command (or Control) held a letter is a shortcut, not text.
        if pressed && !modifiers.ctrl && TAKES_TEXT.with(|t| t.get()) {
            // Text after the keyboard layout; control characters are keys, not text.
            for ch in text_of(event, false)
                .chars()
                .filter(|c| !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(c))
            {
                view.canvas.input(Input::Char(ch));
            }
        }
    });
}

extern "C-unwind" fn key_down(this: &AnyObject, _cmd: Sel, event: *mut AnyObject) {
    key(this, event, true, view_class().superclass);
}

/// A key with Command goes to the views before the application's menu, and only what no view takes
/// comes as a key press: without this the host's Edit menu had Command+C, V and the like.
extern "C-unwind" fn key_equivalent(this: &AnyObject, _cmd: Sel, event: *mut AnyObject) -> Bool {
    let (key_pressed, modifiers) = (key_of(event), modifiers_of(event));
    let focused = unsafe {
        let window: *mut AnyObject = msg_send![this, window];
        let first: *mut AnyObject = if window.is_null() {
            std::ptr::null_mut()
        } else {
            msg_send![window, firstResponder]
        };
        std::ptr::eq(first, this)
    };
    let mut wanted = false;
    if focused && modifiers.ctrl {
        with_view(this, |view| {
            wanted = view
                .canvas
                .editor(|editor, _, _| editor.wants_key(key_pressed, modifiers))
                .unwrap_or(false)
        });
    }
    if wanted {
        key(this, event, true, view_class().superclass);
        return Bool::YES;
    }
    unsafe { msg_send![super(this, view_class().superclass), performKeyEquivalent: event] }
}

extern "C-unwind" fn key_up(this: &AnyObject, _cmd: Sel, event: *mut AnyObject) {
    key(this, event, false, view_class().superclass);
}

extern "C-unwind" fn become_first_responder(this: &AnyObject, _cmd: Sel) -> Bool {
    with_view(this, |view| view.canvas.input(Input::Focus(true)));
    Bool::YES
}

extern "C-unwind" fn resign_first_responder(this: &AnyObject, _cmd: Sel) -> Bool {
    with_view(this, |view| view.canvas.input(Input::Focus(false)));
    Bool::YES
}

/// Moved to a screen with another backing scale.
extern "C-unwind" fn backing_changed(this: &AnyObject, _cmd: Sel) {
    with_view(this, |view| {
        let before = view.canvas.scale;
        view.layout();
        if view.canvas.scale != before {
            top::scale_changed(view);
        }
    });
}

struct ViewClass {
    class: &'static AnyClass,
    superclass: &'static AnyClass,
}

/// The NSView subclass of this copy of the backend. The name includes a
/// function's address: two plugins with their own copies never share (and
/// never call into an unloaded) class.
fn view_class() -> &'static ViewClass {
    static CLASS: OnceLock<ViewClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        let superclass = AnyClass::get(c"NSView").expect("AppKit is loaded");
        let name = CString::new(format!(
            "FerritronGpuView{:x}",
            mouse_down as *const () as usize
        ))
        .unwrap();
        let mut builder =
            ClassBuilder::new(&name, superclass).expect("the class name is unique to this library");
        unsafe {
            builder.add_method(sel!(isFlipped), yes as extern "C-unwind" fn(_, _) -> _);
            builder.add_method(
                sel!(acceptsFirstResponder),
                yes as extern "C-unwind" fn(_, _) -> _,
            );
            builder.add_method(
                sel!(acceptsFirstMouse:),
                yes_for as extern "C-unwind" fn(_, _, _) -> _,
            );
            for sel in [
                sel!(mouseDown:),
                sel!(rightMouseDown:),
                sel!(otherMouseDown:),
            ] {
                builder.add_method(sel, mouse_down as extern "C-unwind" fn(_, _, _));
            }
            for sel in [sel!(mouseUp:), sel!(rightMouseUp:), sel!(otherMouseUp:)] {
                builder.add_method(sel, mouse_up as extern "C-unwind" fn(_, _, _));
            }
            for sel in [
                sel!(mouseMoved:),
                sel!(mouseDragged:),
                sel!(rightMouseDragged:),
                sel!(otherMouseDragged:),
            ] {
                builder.add_method(sel, mouse_moved as extern "C-unwind" fn(_, _, _));
            }
            builder.add_method(
                sel!(scrollWheel:),
                scroll_wheel as extern "C-unwind" fn(_, _, _),
            );
            builder.add_method(
                sel!(magnifyWithEvent:),
                magnify as extern "C-unwind" fn(_, _, _),
            );
            builder.add_method(
                sel!(mouseExited:),
                mouse_exited as extern "C-unwind" fn(_, _, _),
            );
            builder.add_method(sel!(keyDown:), key_down as extern "C-unwind" fn(_, _, _));
            builder.add_method(
                sel!(performKeyEquivalent:),
                key_equivalent as extern "C-unwind" fn(_, _, _) -> _,
            );
            builder.add_method(sel!(keyUp:), key_up as extern "C-unwind" fn(_, _, _));
            builder.add_method(
                sel!(becomeFirstResponder),
                become_first_responder as extern "C-unwind" fn(_, _) -> _,
            );
            builder.add_method(
                sel!(resignFirstResponder),
                resign_first_responder as extern "C-unwind" fn(_, _) -> _,
            );
            builder.add_method(
                sel!(viewDidChangeBackingProperties),
                backing_changed as extern "C-unwind" fn(_, _),
            );
        }
        ViewClass {
            class: builder.register(),
            superclass,
        }
    })
}

fn create<P: Process + PluginMeta, E: GpuEditor>(
    parent: *mut c_void,
    host: ViewHost,
    width: u32,
    height: u32,
) -> Option<Box<View>> {
    let parent = unsafe { (parent as *mut AnyObject).as_ref() }?;
    make_view(
        parent,
        (width, height),
        None,
        |surface, again, pixels, backing, raw| {
            Canvas::new::<P, E>(surface, again, host, pixels, backing, raw)
        },
    )
}

/// Makes the view inside `parent`, `points` large, drawn by the canvas `canvas` makes for its
/// surface (with what makes it again, the size in pixels, the backing scale and the `NSView`);
/// `top` for an external window. `None` (and nothing left in `parent`) when the surface or the
/// canvas cannot be made.
fn make_view(
    parent: &AnyObject,
    (width, height): (u32, u32),
    top: Option<top::Top>,
    canvas: impl FnOnce(
        wgpu::Surface<'static>,
        MakeSurface,
        (u32, u32),
        f64,
        usize,
    ) -> Option<Canvas>,
) -> Option<Box<View>> {
    let frame = CGRect::new(
        CGPoint::new(0.0, 0.0),
        CGSize::new(width as f64, height as f64),
    );
    let ns_view: Retained<AnyObject> = unsafe {
        let allocated: Allocated<AnyObject> = msg_send![view_class().class, alloc];
        msg_send![allocated, initWithFrame: frame]
    };
    unsafe {
        let _: () = msg_send![&*ns_view, setWantsLayer: Bool::YES];
        let tracking: Allocated<AnyObject> = msg_send![AnyClass::get(c"NSTrackingArea")?, alloc];
        let options = TRACKING_MOUSE_ENTERED_AND_EXITED
            | TRACKING_MOUSE_MOVED
            | TRACKING_ACTIVE_ALWAYS
            | TRACKING_IN_VISIBLE_RECT;
        let tracking: Retained<AnyObject> = msg_send![tracking, initWithRect: frame, options: options, owner: &*ns_view, userInfo: std::ptr::null_mut::<AnyObject>()];
        let _: () = msg_send![&*ns_view, addTrackingArea: &*tracking];
        let _: () = msg_send![parent, addSubview: &*ns_view];
    }
    let made = (|| {
        let metal_layer = metal_layer(&ns_view, frame)?;
        let layer = metal_layer.clone();
        let make_surface = move || {
            let target = wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(
                Retained::as_ptr(&layer) as *mut c_void
            );
            // SAFETY: a CAMetalLayer; the surface retains it.
            unsafe { instance().create_surface_unsafe(target) }.ok()
        };
        let surface = make_surface()?;
        let backing = backing_scale(&ns_view);
        let canvas = canvas(
            surface,
            Box::new(make_surface),
            (to_pixels(width, backing), to_pixels(height, backing)),
            backing,
            Retained::as_ptr(&ns_view) as usize,
        )?;
        Some((canvas, metal_layer))
    })();
    let Some((canvas, metal_layer)) = made else {
        unsafe {
            let _: () = msg_send![&*ns_view, removeFromSuperview];
        }
        return None;
    };
    let mut view = Box::new(View {
        timer: None,
        canvas,
        points: (width, height),
        metal_layer,
        ns_view,
        top,
    });
    let ptr: *mut View = &mut *view;
    VIEWS.with(|v| {
        v.borrow_mut()
            .insert(&*view.ns_view as *const AnyObject as usize, ptr)
    });
    // SAFETY: the timer is the view's first field: it stops before the view goes.
    view.timer = UiTimer::new(
        TICK_MS,
        Box::new(move || unsafe {
            let _ = (*ptr).canvas.tick();
            (*ptr).show_cpu_frame();
        }),
    );
    view.layout();
    Some(view)
}

/// The height of the primary screen (points): AppKit's screen coordinates start at its bottom
/// left, `Ui`'s at the top left.
fn primary_height() -> Option<f64> {
    unsafe {
        let screens: *mut AnyObject = msg_send![AnyClass::get(c"NSScreen")?, screens];
        let first: *mut AnyObject = msg_send![screens.as_ref()?, firstObject];
        let frame: CGRect = msg_send![first.as_ref()?, frame];
        Some(frame.size.height)
    }
}

/// An AppKit screen rectangle (points, bottom left) as `Ui`'s: left, top, right, bottom in
/// pixels at `scale`.
fn flipped(r: CGRect, primary: f64, scale: f64) -> [f64; 4] {
    let top = primary - (r.origin.y + r.size.height);
    [
        r.origin.x * scale,
        top * scale,
        (r.origin.x + r.size.width) * scale,
        (top + r.size.height) * scale,
    ]
}

/// The window of view `raw` and its backing scale.
fn window_of(raw: usize) -> Option<(&'static AnyObject, f64)> {
    let view = unsafe { (raw as *const AnyObject).as_ref() }?;
    let window: *mut AnyObject = unsafe { msg_send![view, window] };
    let window = unsafe { window.as_ref() }?;
    let scale: f64 = unsafe { msg_send![window, backingScaleFactor] };
    Some((window, if scale > 0.0 { scale } else { 1.0 }))
}

/// The view `raw` (an NSView) on the screen: left, top, right, bottom in pixels (`Ui::screen_rect`).
pub(crate) fn view_screen_rect(raw: usize) -> Option<[f64; 4]> {
    let view = unsafe { (raw as *const AnyObject).as_ref() }?;
    let (window, scale) = window_of(raw)?;
    unsafe {
        let bounds: CGRect = msg_send![view, bounds];
        let in_window: CGRect =
            msg_send![view, convertRect: bounds, toView: std::ptr::null_mut::<AnyObject>()];
        let on_screen: CGRect = msg_send![window, convertRectToScreen: in_window];
        Some(flipped(on_screen, primary_height()?, scale))
    }
}

/// The screen the view's window is on: left, top, right, bottom in pixels (`Ui::monitor_rect`).
pub(crate) fn view_monitor_rect(raw: usize) -> Option<[f64; 4]> {
    let (window, scale) = window_of(raw)?;
    unsafe {
        let mut screen: *mut AnyObject = msg_send![window, screen];
        if screen.is_null() {
            screen = msg_send![AnyClass::get(c"NSScreen")?, mainScreen];
        }
        let frame: CGRect = msg_send![screen.as_ref()?, frame];
        Some(flipped(frame, primary_height()?, scale))
    }
}

/// A plain `CAMetalLayer` over the whole of `ns_view` (layer-backed), resized with it.
fn metal_layer(ns_view: &AnyObject, frame: CGRect) -> Option<Retained<AnyObject>> {
    // CALayerAutoresizingMask: kCALayerWidthSizable | kCALayerHeightSizable.
    const SIZABLE: u32 = (1 << 1) | (1 << 4);
    unsafe {
        let root: *mut AnyObject = msg_send![ns_view, layer];
        let root = root.as_ref()?;
        let layer: Retained<AnyObject> = msg_send![AnyClass::get(c"CAMetalLayer")?, new];
        let _: () = msg_send![&*layer, setFrame: frame];
        let _: () = msg_send![&*layer, setAutoresizingMask: SIZABLE];
        let _: () = msg_send![&*layer, setContentsScale: backing_scale(ns_view)];
        let _: () = msg_send![root, addSublayer: &*layer];
        Some(layer)
    }
}

pub(crate) unsafe extern "C" fn open<P: Process + PluginMeta, E: GpuEditor>(
    parent: *mut c_void,
    host: *const ViewHost,
    width: u32,
    height: u32,
    _scale: f64,
) -> *mut c_void {
    open_view(parent, host, |host| {
        create::<P, E>(parent, host, width, height)
    })
}

/// `width` and `height` are points; the backing scale comes from the window.
pub(crate) unsafe extern "C" fn set_size(view: *mut c_void, width: u32, height: u32, _scale: f64) {
    let Some(view) = (unsafe { (view as *mut View).as_mut() }) else {
        return;
    };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        view.points = (width, height);
        view.layout();
    }));
}

/// `ferritron.view-limits.v1`: the limits the editor gave itself.
pub(crate) unsafe extern "C" fn view_limits(
    view: *mut c_void,
    out: *mut ferritron_core::abi::ViewLimits,
) -> bool {
    let (Some(view), false) = ((unsafe { (view as *mut View).as_ref() }), out.is_null()) else {
        return false;
    };
    match view.canvas.ui().size_limits() {
        Some(limits) => {
            unsafe { out.write(limits) };
            true
        }
        None => false,
    }
}

pub(crate) unsafe extern "C" fn close(view: *mut c_void) {
    if view.is_null() {
        return;
    }
    let mut view = unsafe { Box::from_raw(view as *mut View) };
    view.timer = None;
    VIEWS.with(|v| {
        v.borrow_mut()
            .remove(&(&*view.ns_view as *const AnyObject as usize))
    });
    let ns_view = view.ns_view.clone();
    view.canvas.close_editor();
    let _ = catch_unwind(AssertUnwindSafe(move || drop(view)));
    unsafe {
        let _: () = msg_send![&*ns_view, removeFromSuperview];
    }
}

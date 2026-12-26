//! (2.2) External windows on Windows: top-level windows of the view's own class (the same
//! window procedure, input and drawing as the editor view), with what a top-level window needs
//! on top: a frame or none, hit testing, size limits, per-monitor DPI, closing, and docking.
//!
//! Every geometry call runs with the thread's DPI awareness set to per-monitor (v2), so
//! rectangles are physical pixels whatever the host's own awareness is; the windows are made
//! per-monitor aware too (mixed-mode DPI, Windows 10 1607 and later).

use super::{
    GWLP_USERDATA, GetClientRect, GetMonitorInfoW, GetWindowLongPtrW, Hwnd, MonitorInfoExW, Point,
    PostMessageW, SWP_NOACTIVATE, SWP_NOZORDER, ScreenToClient, SetWindowPos, View, attach,
    class_name, client_screen_rect, instance,
};
use crate::common::Canvas;
use crate::dock::Rect;
use crate::external::{
    Decorations, Edge, HitTest, Placement, WindowError, WindowEvent, WindowId, WindowOptions,
    frameless_hit,
};
use crate::{GpuEditor, Input, Ui};
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
};
use std::ffi::c_void;
use std::num::NonZeroIsize;

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: *mut c_void,
        instance: *mut c_void,
        param: *mut c_void,
    ) -> Hwnd;
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn GetAncestor(hwnd: Hwnd, flags: u32) -> Hwnd;
    fn GetWindowRect(hwnd: Hwnd, rect: *mut [i32; 4]) -> i32;
    fn ShowWindow(hwnd: Hwnd, cmd: i32) -> i32;
    fn GetDpiForWindow(hwnd: Hwnd) -> u32;
    fn SetThreadDpiAwarenessContext(context: isize) -> isize;
    fn MonitorFromRect(rect: *const [i32; 4], flags: u32) -> *mut c_void;
    fn KillTimer(hwnd: Hwnd, id: usize) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmGetWindowAttribute(hwnd: Hwnd, attribute: u32, value: *mut c_void, size: u32) -> i32;
    fn DwmSetWindowAttribute(hwnd: Hwnd, attribute: u32, value: *const c_void, size: u32) -> i32;
    fn DwmExtendFrameIntoClientArea(hwnd: Hwnd, margins: *const [i32; 4]) -> i32;
}

/// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`.
const PER_MONITOR_AWARE_V2: isize = -4;
const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWCP_DONOTROUND: u32 = 1;
const DWMWCP_ROUND: u32 = 2;
const GA_ROOT: u32 = 2;
const MONITOR_DEFAULTTONEAREST: u32 = 2;
const SW_HIDE: i32 = 0;
const SW_SHOWNA: i32 = 8;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_FRAMECHANGED: u32 = 0x0020;

const WS_POPUP: u32 = 0x8000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_MINIMIZEBOX: u32 = 0x0002_0000;
const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const WS_CLIPCHILDREN: u32 = 0x0200_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_APPWINDOW: u32 = 0x0004_0000;

const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_CLOSE: u32 = 0x0010;
const WM_GETMINMAXINFO: u32 = 0x0024;
const WM_NCCALCSIZE: u32 = 0x0083;
const WM_NCHITTEST: u32 = 0x0084;
const WM_NCLBUTTONDBLCLK: u32 = 0x00A3;
const WM_MOVING: u32 = 0x0216;
const WM_ENTERSIZEMOVE: u32 = 0x0231;
const WM_EXITSIZEMOVE: u32 = 0x0232;
const WM_DPICHANGED: u32 = 0x02E0;
/// Posted by `close_later`: the window's close is finished from its own message loop.
pub(super) const WM_CLOSE_LATER: u32 = 0x8004; // WM_APP + 4

const HTCLIENT: isize = 1;
const HTCAPTION: isize = 2;

/// `MINMAXINFO`.
#[repr(C)]
struct MinMaxInfo {
    reserved: Point,
    max_size: Point,
    max_position: Point,
    min_track: Point,
    max_track: Point,
}

/// What makes a view an external window.
pub(crate) struct Top {
    decorations: Decorations,
    resizable: bool,
    min: Option<(f64, f64)>,
    max: Option<(f64, f64)>,
    /// The window rectangle when the user started to move it (the system's moves are relative
    /// to it).
    moving_from: Option<[i32; 4]>,
}

impl Top {
    fn frameless(&self) -> Option<f64> {
        match self.decorations {
            Decorations::Frameless { resize_border, .. } => Some(resize_border),
            Decorations::Framed => None,
        }
    }
}

/// An external window held by the editor's `Windows`: closed (as a view) when dropped.
pub(crate) struct Window(*mut View);

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: the view was made by `open` with `Box::into_raw` and is closed only here.
        unsafe { super::close(self.0.cast()) };
    }
}

/// Runs `f` with this thread's DPI awareness set to per-monitor (v2): window rectangles are then
/// physical pixels. The awareness before is set back.
fn physical<R>(f: impl FnOnce() -> R) -> R {
    // SAFETY: changes only this thread's awareness, and puts it back.
    let before = unsafe { SetThreadDpiAwarenessContext(PER_MONITOR_AWARE_V2) };
    let result = f();
    if before != 0 {
        unsafe { SetThreadDpiAwarenessContext(before) };
    }
    result
}

fn to_rect(r: [i32; 4]) -> Rect {
    Rect::new(r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64)
}

/// The visible bounds of top-level window `hwnd` (without the invisible resize border of a
/// framed window) and its window rectangle.
fn bounds(hwnd: Hwnd) -> Option<([i32; 4], [i32; 4])> {
    let mut window = [0i32; 4];
    if unsafe { GetWindowRect(hwnd, &mut window) } == 0 {
        return None;
    }
    let mut visible = [0i32; 4];
    // SAFETY: a RECT-sized buffer for the attribute that fills one.
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            visible.as_mut_ptr().cast(),
            size_of::<[i32; 4]>() as u32,
        )
    };
    // Without the compositor's bounds, the window rectangle is what shows.
    Some((if hr >= 0 { visible } else { window }, window))
}

/// The visible bounds of external window `native` (physical pixels).
pub(crate) fn frame_rect(native: usize) -> Option<Rect> {
    if native == 0 {
        return None;
    }
    physical(|| bounds(native as Hwnd)).map(|(visible, _)| to_rect(visible))
}

/// The editor view `editor` (a child window) on the screen (physical pixels).
pub(crate) fn editor_rect(editor: usize) -> Option<Rect> {
    physical(|| client_screen_rect(editor)).map(Rect::from_array)
}

/// Moves window `native` so that its visible top left corner is at `x`, `y`.
pub(crate) fn move_frame(native: usize, x: f64, y: f64) -> bool {
    let hwnd = native as Hwnd;
    physical(|| {
        let Some((visible, window)) = bounds(hwnd) else {
            return false;
        };
        let (left, top) = (
            x.round() as i32 - (visible[0] - window[0]),
            y.round() as i32 - (visible[1] - window[1]),
        );
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), left, top, 0, 0, flags) != 0 }
    })
}

/// Hides window `native` now and finishes its close from its message loop (see `WM_CLOSE_LATER`).
pub(crate) fn close_later(native: usize) {
    let hwnd = native as Hwnd;
    unsafe { ShowWindow(hwnd, SW_HIDE) };
    if unsafe { PostMessageW(hwnd, WM_CLOSE_LATER, 0, 0) } == 0 {
        ferritron_core::log!(
            "gpu-view",
            "an external window could not be closed now (its message queue is full); it closes with the editor"
        );
    }
}

/// The work area (the screen without the taskbar) of the monitor nearest to `rect`.
fn work_area(rect: &[i32; 4]) -> Option<Rect> {
    let monitor = unsafe { MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_null() {
        return None;
    }
    let mut info = MonitorInfoExW {
        size: size_of::<MonitorInfoExW>() as u32,
        monitor: [0; 4],
        work: [0; 4],
        flags: 0,
        device: [0; 32],
    };
    (unsafe { GetMonitorInfoW(monitor, &mut info) } != 0).then(|| to_rect(info.work))
}

fn dpi_scale(hwnd: Hwnd) -> f64 {
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => 1.0,
        dpi => dpi as f64 / 96.0,
    }
}

/// The frame's size around the client area: window size minus client size.
fn frame_extra(hwnd: Hwnd) -> (i32, i32) {
    let (mut window, mut client) = ([0i32; 4], [0i32; 4]);
    unsafe {
        GetWindowRect(hwnd, &mut window);
        GetClientRect(hwnd, &mut client);
    }
    (
        (window[2] - window[0]) - (client[2] - client[0]),
        (window[3] - window[1]) - (client[3] - client[1]),
    )
}

/// Sizes `hwnd` so that its client area is `width` × `height` physical pixels.
fn set_client_size(hwnd: Hwnd, width: i32, height: i32) {
    let (ew, eh) = frame_extra(hwnd);
    let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            width + ew,
            height + eh,
            flags,
        )
    };
}

/// The styles of a window with `options`.
fn styles(options: &WindowOptions) -> (u32, u32) {
    let resize = if options.resizable { WS_THICKFRAME } else { 0 };
    let style = match options.decorations {
        Decorations::Framed => {
            let maximize = if options.resizable { WS_MAXIMIZEBOX } else { 0 };
            // An owned window is minimized with its owner: no button of its own.
            let minimize = if options.owned { 0 } else { WS_MINIMIZEBOX };
            WS_CAPTION | WS_SYSMENU | resize | maximize | minimize
        }
        // The caption style only gives the system's shadow: `WM_NCCALCSIZE` takes the frame away.
        Decorations::Frameless { shadow: true, .. } => WS_POPUP | WS_CAPTION | WS_THICKFRAME,
        Decorations::Frameless { shadow: false, .. } => WS_POPUP | resize,
    };
    let mut ex = if options.always_on_top {
        WS_EX_TOPMOST
    } else {
        0
    };
    if options.taskbar {
        ex |= WS_EX_APPWINDOW;
    } else if !options.owned {
        // An owned window has no taskbar button anyway.
        ex |= WS_EX_TOOLWINDOW;
    }
    (style | WS_CLIPCHILDREN, ex)
}

/// Frameless: the corner preference and the shadow (the frame extended one pixel into the
/// client area). Rounded corners exist from Windows 11 on.
fn style_frameless(hwnd: Hwnd, rounded: bool, shadow: bool) {
    let corner = if rounded {
        DWMWCP_ROUND
    } else {
        DWMWCP_DONOTROUND
    };
    // SAFETY: a u32 for an attribute that takes one; margins of four ints.
    let hr = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const u32).cast(),
            size_of::<u32>() as u32,
        )
    };
    if hr < 0 && rounded {
        ferritron_core::log!(
            "gpu-view",
            "rounded corners are not available before Windows 11 (DwmSetWindowAttribute: {hr:#x})"
        );
    }
    let margins = if shadow { [1, 1, 1, 1] } else { [0; 4] };
    let hr = unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) };
    if hr < 0 {
        ferritron_core::log!(
            "gpu-view",
            "the frameless window's shadow could not be set (DwmExtendFrameIntoClientArea: {hr:#x})"
        );
    }
}

/// Where the window's visible top left corner goes, physical pixels.
fn origin(
    options: &WindowOptions,
    editor: Option<Rect>,
    size: (i32, i32),
    scale: f64,
) -> (f64, f64) {
    let editor = editor.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
    match options.placement {
        Placement::Screen { x, y } => (x, y),
        Placement::Editor { x, y } => (editor.left + x * scale, editor.top + y * scale),
        Placement::CenterOnEditor => (
            editor.left + (editor.width() - size.0 as f64) / 2.0,
            editor.top + (editor.height() - size.1 as f64) / 2.0,
        ),
    }
}

/// See [`Ui::open_window`](crate::Ui::open_window).
pub(crate) fn open<E: GpuEditor>(
    ui: &Ui,
    id: WindowId,
    options: &WindowOptions,
) -> Result<(), WindowError> {
    let windows = ui.windows().clone();
    let editor = windows.editor.get() as Hwnd;
    if editor.is_null() {
        return Err(WindowError::NoEditorWindow);
    }
    let class = class_name().ok_or(WindowError::Failed)?;
    let (style, ex) = styles(options);
    let owner = if options.owned {
        unsafe { GetAncestor(editor, GA_ROOT) }
    } else {
        std::ptr::null_mut()
    };
    let title: Vec<u16> = options.title.encode_utf16().chain([0]).collect();
    // Made per-monitor aware (the awareness of the thread when it is made).
    let hwnd = physical(|| unsafe {
        CreateWindowExW(
            ex,
            class.as_ptr(),
            title.as_ptr(),
            style,
            0,
            0,
            1,
            1,
            owner,
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null_mut(),
        )
    });
    if hwnd.is_null() {
        return Err(WindowError::Failed);
    }
    let Some(view) = physical(|| make::<E>(hwnd, ui, id, options)) else {
        unsafe { DestroyWindow(hwnd) };
        return Err(WindowError::Failed);
    };
    let window = Window(Box::into_raw(view));
    windows
        .registry
        .borrow_mut()
        .insert(id, hwnd as usize, options.docking, Box::new(window))?;
    physical(|| {
        unsafe { ShowWindow(hwnd, SW_SHOWNA) };
        // Placed again once shown: the compositor's bounds of a framed window are known now.
        let Some(visible) = frame_rect(hwnd as usize) else {
            return;
        };
        let size = (visible.width() as i32, visible.height() as i32);
        let (x, y) = origin(options, editor_rect(editor as usize), size, dpi_scale(hwnd));
        move_frame(hwnd as usize, x, y);
    });
    Ok(())
}

/// The client size of a window with `options` at `scale`, physical pixels.
fn client_px(options: &WindowOptions, scale: f64) -> (i32, i32) {
    let px = |v: f64| (v * scale).round().max(1.0) as i32;
    (px(options.size.0), px(options.size.1))
}

/// Places and sizes `hwnd` and makes its view (the canvas with editor `E`). `None` when the
/// surface or the editor cannot be made.
fn make<E: GpuEditor>(
    hwnd: Hwnd,
    ui: &Ui,
    id: WindowId,
    options: &WindowOptions,
) -> Option<Box<View>> {
    let editor = editor_rect(ui.windows().editor.get());
    // On the editor's monitor first, to read its scale.
    if let Some(e) = editor {
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                e.left as i32,
                e.top as i32,
                0,
                0,
                flags,
            )
        };
    }
    let mut scale = dpi_scale(hwnd);
    for _ in 0..2 {
        let size = client_px(options, scale);
        let (x, y) = origin(options, editor, size, scale);
        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                x as i32,
                y as i32,
                size.0,
                size.1,
                flags,
            )
        };
        // The place may be on a monitor with another scale: size it for that one.
        let now = dpi_scale(hwnd);
        if now == scale {
            break;
        }
        scale = now;
    }
    let size = client_px(options, scale);
    let make_surface = move || {
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
            raw_window_handle: RawWindowHandle::Win32(Win32WindowHandle::new(NonZeroIsize::new(
                hwnd as isize,
            )?)),
        };
        // SAFETY: the window outlives the surface (`close` drops the view first).
        unsafe { instance().create_surface_unsafe(target) }.ok()
    };
    let window_ui = ui.for_window(id, options.size, scale);
    let canvas = Canvas::with_ui::<E>(
        make_surface()?,
        Box::new(make_surface),
        window_ui,
        (size.0 as u32, size.1 as u32),
        scale,
        hwnd as usize,
    )?;
    let top = Top {
        decorations: options.decorations,
        resizable: options.resizable,
        min: options.min_size,
        max: options.max_size,
        moving_from: None,
    };
    let view = attach(hwnd, canvas, Some(top));
    if let Decorations::Frameless {
        rounded, shadow, ..
    } = options.decorations
    {
        style_frameless(hwnd, rounded, shadow);
        // The frame goes (`WM_NCCALCSIZE` now answers for the view).
        let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, flags) };
    }
    set_client_size(hwnd, size.0, size.1);
    Some(view)
}

/// The hit test of a frameless window at screen point `l`.
fn hit_test(hwnd: Hwnd, l: isize, view: &mut View, border: f64) -> isize {
    let mut p = Point {
        x: (l & 0xffff) as u16 as i16 as i32,
        y: ((l >> 16) & 0xffff) as u16 as i16 as i32,
    };
    unsafe { ScreenToClient(hwnd, &mut p) };
    let scale = view.canvas.scale;
    let (x, y) = (p.x as f64 / scale, p.y as f64 / scale);
    let resizable = view.top.as_ref().is_some_and(|t| t.resizable);
    let (width, height) = (view.canvas.ui().width(), view.canvas.ui().height());
    let hit = frameless_hit((x, y), (width, height), border, resizable, || {
        view.canvas
            .editor(|editor, _, ui| editor.hit_test(x, y, ui))
            .unwrap_or_default()
    });
    match hit {
        HitTest::Client => HTCLIENT,
        HitTest::Caption => HTCAPTION,
        HitTest::Resize(edge) => match edge {
            Edge::Left => 10,
            Edge::Right => 11,
            Edge::Top => 12,
            Edge::TopLeft => 13,
            Edge::TopRight => 14,
            Edge::Bottom => 15,
            Edge::BottomLeft => 16,
            Edge::BottomRight => 17,
        },
    }
}

/// The size limits (logical, without the frame) as window sizes the user can drag to.
fn min_max(hwnd: Hwnd, info: &mut MinMaxInfo, top: &Top, scale: f64) {
    let (ew, eh) = frame_extra(hwnd);
    let px = |(w, h): (f64, f64)| Point {
        x: (w * scale).round() as i32 + ew,
        y: (h * scale).round() as i32 + eh,
    };
    if let Some(min) = top.min {
        info.min_track = px(min);
    }
    if let Some(max) = top.max {
        info.max_track = px(max);
    }
}

/// The messages only an external window handles; `None` for the view's own handling.
pub(super) fn handle(hwnd: Hwnd, msg: u32, w: usize, l: isize, view: &mut View) -> Option<isize> {
    let top = view.top.as_mut()?;
    let frameless = top.frameless();
    match msg {
        // The client area covers the whole window: no frame.
        WM_NCCALCSIZE if w != 0 && frameless.is_some() => Some(0),
        WM_NCHITTEST => {
            let border = frameless?;
            Some(hit_test(hwnd, l, view, border))
        }
        // A caption region is not a title bar: no maximizing on a double click.
        WM_NCLBUTTONDBLCLK if frameless.is_some() => Some(0),
        WM_GETMINMAXINFO => {
            // SAFETY: the system passes a MINMAXINFO.
            let info = unsafe { &mut *(l as *mut MinMaxInfo) };
            min_max(hwnd, info, top, view.canvas.scale);
            Some(0)
        }
        WM_SIZE => {
            let (width, height) = ((l & 0xffff) as u32, ((l >> 16) & 0xffff) as u32);
            if width > 0 && height > 0 {
                let scale = view.canvas.scale;
                view.canvas.resize(width, height, scale);
                view.request_paint();
            }
            Some(0)
        }
        WM_DPICHANGED => {
            let scale = ((w >> 16) & 0xffff) as f64 / 96.0;
            // WM_SIZE, sent by the move to the suggested place, resizes at the new scale.
            view.canvas.scale = scale;
            // SAFETY: the system passes the suggested RECT.
            let r = unsafe { *(l as *const [i32; 4]) };
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    r[0],
                    r[1],
                    r[2] - r[0],
                    r[3] - r[1],
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            let mut client = [0i32; 4];
            unsafe { GetClientRect(hwnd, &mut client) };
            view.canvas
                .resize(client[2].max(1) as u32, client[3].max(1) as u32, scale);
            view.request_paint();
            view.input(hwnd, Input::ScaleChanged(scale));
            if let Some(id) = view.canvas.ui().window_id() {
                view.canvas
                    .ui()
                    .windows()
                    .notify(WindowEvent::ScaleChanged { id, scale });
            }
            Some(0)
        }
        WM_ENTERSIZEMOVE => {
            let mut rect = [0i32; 4];
            top.moving_from = (unsafe { GetWindowRect(hwnd, &mut rect) } != 0).then_some(rect);
            view.canvas.ui().windows().begin_drag(hwnd as usize);
            None
        }
        WM_MOVING => {
            let from = top.moving_from?;
            // SAFETY: the system (or a test) passes the proposed window RECT, to be changed here.
            let proposed = unsafe { &mut *(l as *mut [i32; 4]) };
            let (dx, dy) = (
                (proposed[0] - from[0]) as f64,
                (proposed[1] - from[1]) as f64,
            );
            let scale = view.canvas.scale;
            let windows = view.canvas.ui().windows();
            let snapped = windows.drag_to(hwnd as usize, dx, dy, scale, work_area(proposed))?;
            let (visible, window) = bounds(hwnd)?;
            let (left, top) = (
                snapped.left.round() as i32 - (visible[0] - window[0]),
                snapped.top.round() as i32 - (visible[1] - window[1]),
            );
            let (width, height) = (proposed[2] - proposed[0], proposed[3] - proposed[1]);
            *proposed = [left, top, left + width, top + height];
            Some(1)
        }
        WM_EXITSIZEMOVE => {
            top.moving_from = None;
            view.canvas.ui().windows().end_drag();
            None
        }
        WM_CLOSE => {
            // The user closed the window: the editor is told, the window goes after this message.
            let ui = view.canvas.ui();
            if let Some(id) = ui.window_id() {
                ui.close_window(id);
                ui.windows().notify(WindowEvent::Closed(id));
            }
            Some(0)
        }
        WM_DESTROY => {
            // Destroyed by the system, not by `close` (which detaches the view first): with its
            // owner, the host's window. The view lets go of the window now; it is freed with the
            // editor's other windows.
            detach(hwnd, view);
            None
        }
        _ => None,
    }
}

/// The window is being destroyed under the view: its timer, drop target and handle go, and the
/// editor hears that it closed. The view stays (with no window) until the editor closes.
fn detach(hwnd: Hwnd, view: &mut View) {
    if view.drop_target {
        super::unregister_drop_target(hwnd);
        view.drop_target = false;
    }
    unsafe {
        KillTimer(hwnd, super::TIMER_ID);
        super::SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }
    view.ticker = None;
    view.hwnd = std::ptr::null_mut();
    let windows = view.canvas.ui().windows();
    let open = windows.registry.borrow().id_of(hwnd as usize);
    windows.registry.borrow_mut().orphan(hwnd as usize);
    if let Some(id) = open {
        windows.notify(WindowEvent::Closed(id));
    }
}

/// `WM_CLOSE_LATER`: the close of the window started by `close_later` ends here, outside the
/// view's own code. The view is not borrowed while it goes.
pub(super) fn finish_close(hwnd: Hwnd) {
    let view = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut View;
    // SAFETY: the view lives while its window has it; only the `Rc` is taken from it.
    let Some(windows) = (unsafe { view.as_ref() }).map(|v| v.canvas.ui().windows().clone()) else {
        return;
    };
    windows.finish_close(hwnd as usize);
}

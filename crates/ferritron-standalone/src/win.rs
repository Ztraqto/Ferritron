//! The app's window on Windows: the plugin's editor fills it; the window
//! follows the editor's size limits (its own while it gives them: `ferritron.view-limits.v1`,
//! with the ratio it keeps), its resize requests and the monitor's DPI.

#![allow(non_snake_case, clippy::upper_case_acronyms)]

use crate::engine::{Shared, view_host};
use ferritron_core::abi::{
    EXT_VIEW, EXT_VIEW_ASPECT, EXT_VIEW_LIMITS, ViewApi, ViewHost, ViewLimits, ViewLimitsApi,
};
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};

type HWND = *mut c_void;

#[repr(C)]
struct WNDCLASSEXW {
    size: u32,
    style: u32,
    proc_: unsafe extern "system" fn(HWND, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: *mut c_void,
    icon: *mut c_void,
    cursor: *mut c_void,
    background: *mut c_void,
    menu_name: *const u16,
    class_name: *const u16,
    icon_small: *mut c_void,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: [i32; 2],
    private: u32,
}

#[repr(C)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MINMAXINFO {
    reserved: [i32; 2],
    max_size: [i32; 2],
    max_position: [i32; 2],
    min_track: [i32; 2],
    max_track: [i32; 2],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: HWND,
        menu: *mut c_void,
        instance: *mut c_void,
        param: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const MSG) -> i32;
    fn DispatchMessageW(msg: *const MSG) -> isize;
    fn PostQuitMessage(code: i32);
    fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> i32;
    fn AdjustWindowRectExForDpi(rect: *mut RECT, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
    fn GetDpiForWindow(hwnd: HWND) -> u32;
    fn GetDpiForSystem() -> u32;
    fn SetProcessDpiAwarenessContext(context: isize) -> i32;
    fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    fn LoadCursorW(instance: *mut c_void, name: *const u16) -> *mut c_void;
    fn GetSysColorBrush(index: i32) -> *mut c_void;
    fn SetWindowLongPtrW(hwnd: HWND, index: i32, value: isize) -> isize;
    fn GetWindowLongPtrW(hwnd: HWND, index: i32) -> isize;
    fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
}

const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const WS_CLIPCHILDREN: u32 = 0x0200_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const SS_CENTER: u32 = 0x1;
const SS_CENTERIMAGE: u32 = 0x200;
const CW_USEDEFAULT: i32 = i32::MIN;
const WM_DESTROY: u32 = 0x0002;
const WM_SIZE: u32 = 0x0005;
const WM_GETMINMAXINFO: u32 = 0x0024;
const WM_SIZING: u32 = 0x0214;
const WMSZ_LEFT: usize = 1;
const WMSZ_TOP: usize = 3;
const WMSZ_TOPLEFT: usize = 4;
const WMSZ_TOPRIGHT: usize = 5;
const WMSZ_BOTTOM: usize = 6;
const WMSZ_BOTTOMLEFT: usize = 7;
const SWP_NOMOVE: u32 = 0x0002;
const WM_DPICHANGED: u32 = 0x02E0;
const GWLP_USERDATA: i32 = -21;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;
const IDC_ARROW: usize = 32512;
const COLOR_WINDOW: i32 = 5;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct Window {
    view_api: Option<&'static ViewApi>,
    /// The editor's own limits (`ferritron.view-limits.v1`) and the `[view] keep_aspect` ratio.
    limits_api: Option<&'static ViewLimitsApi>,
    aspect: Option<(u32, u32)>,
    view: *mut c_void,
    style: u32,
}

impl Window {
    /// The limits that apply now (logical pixels): the editor's own, else the `[view]` ones.
    fn limits(&self) -> Option<ViewLimits> {
        let api = self.view_api?;
        if let Some(own) = self.limits_api.filter(|_| !self.view.is_null()) {
            let mut given = ViewLimits::default();
            if unsafe { (own.get)(self.view, &mut given) }
                && given.min_width <= given.max_width
                && given.min_height <= given.max_height
            {
                return Some(given);
            }
        }
        let (aw, ah) = self.aspect.unwrap_or((0, 0));
        Some(ViewLimits {
            min_width: api.min_width,
            min_height: api.min_height,
            max_width: api.max_width,
            max_height: api.max_height,
            aspect_width: aw,
            aspect_height: ah,
        })
    }
}

/// The app's one window, for the editor's resize requests.
static WINDOW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// `ViewHost::request_resize`: the client area becomes `width` x `height` physical pixels (the
/// window keeps its place; `WM_SIZE` tells the editor).
unsafe extern "C" fn request_resize(_ctx: *mut c_void, width: u32, height: u32) -> bool {
    let hwnd = WINDOW.load(Ordering::Acquire);
    let window = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Window).as_ref() };
    let (false, Some(win)) = (hwnd.is_null(), window) else {
        return false;
    };
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let mut r = RECT {
        left: 0,
        top: 0,
        right: width as i32,
        bottom: height as i32,
    };
    unsafe { AdjustWindowRectExForDpi(&mut r, win.style, 0, 0, dpi) };
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOZORDER | SWP_NOMOVE | SWP_NOACTIVATE,
        ) != 0
    }
}

/// While the user drags an edge of the window: keeps the ratio and the limits, moving the edge
/// (or corner) being dragged.
fn sizing(hwnd: HWND, win: &Window, edge: usize, rect: &mut RECT) {
    let Some(l) = win.limits() else { return };
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    let s = dpi as f64 / 96.0;
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe { AdjustWindowRectExForDpi(&mut frame, win.style, 0, 0, dpi) };
    let (fw, fh) = (frame.right - frame.left, frame.bottom - frame.top);
    let (cw, ch) = (
        f64::from(rect.right - rect.left - fw),
        f64::from(rect.bottom - rect.top - fh),
    );
    let (w, h) = if l.aspect_width > 0 && l.aspect_height > 0 {
        let (aw, ah) = (f64::from(l.aspect_width), f64::from(l.aspect_height));
        // The top and bottom edges move the height; the others the width.
        let k = if edge == WMSZ_TOP || edge == WMSZ_BOTTOM {
            ch / (ah * s)
        } else {
            cw / (aw * s)
        };
        let kmin = (f64::from(l.min_width) / aw).max(f64::from(l.min_height) / ah);
        let kmax = (f64::from(l.max_width) / aw)
            .min(f64::from(l.max_height) / ah)
            .max(kmin);
        let k = k.clamp(kmin, kmax);
        ((aw * k * s).round(), (ah * k * s).round())
    } else {
        (
            cw.clamp(f64::from(l.min_width) * s, f64::from(l.max_width) * s)
                .round(),
            ch.clamp(f64::from(l.min_height) * s, f64::from(l.max_height) * s)
                .round(),
        )
    };
    let (ow, oh) = (w as i32 + fw, h as i32 + fh);
    if matches!(edge, WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT) {
        rect.left = rect.right - ow;
    } else {
        rect.right = rect.left + ow;
    }
    if matches!(edge, WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
        rect.top = rect.bottom - oh;
    } else {
        rect.bottom = rect.top + oh;
    }
}

fn scale_of(hwnd: HWND) -> f64 {
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => 1.0,
        dpi => dpi as f64 / 96.0,
    }
}

/// The window size for a client area of `w` x `h` logical pixels at `dpi`.
fn outer(w: u32, h: u32, style: u32, dpi: u32) -> (i32, i32) {
    let scale = dpi as f64 / 96.0;
    let mut r = RECT {
        left: 0,
        top: 0,
        right: (w as f64 * scale).round() as i32,
        bottom: (h as f64 * scale).round() as i32,
    };
    unsafe { AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi) };
    (r.right - r.left, r.bottom - r.top)
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    let window = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Window).as_mut() };
    match (msg, window) {
        (WM_SIZE, Some(win)) if !win.view.is_null() => {
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            unsafe { GetClientRect(hwnd, &mut r) };
            if let Some(api) = win.view_api {
                unsafe {
                    (api.set_size)(
                        win.view,
                        (r.right - r.left).max(1) as u32,
                        (r.bottom - r.top).max(1) as u32,
                        scale_of(hwnd),
                    )
                };
            }
            0
        }
        (WM_GETMINMAXINFO, Some(win)) => {
            if let Some(lim) = win.limits() {
                let info = unsafe { &mut *(l as *mut MINMAXINFO) };
                let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
                let (min, max) = if lim.aspect_width > 0 && lim.aspect_height > 0 {
                    // The least and the most size of the ratio within the limits.
                    let (aw, ah) = (f64::from(lim.aspect_width), f64::from(lim.aspect_height));
                    let kmin = (f64::from(lim.min_width) / aw).max(f64::from(lim.min_height) / ah);
                    let kmax = (f64::from(lim.max_width) / aw)
                        .min(f64::from(lim.max_height) / ah)
                        .max(kmin);
                    let at = |k: f64| ((aw * k).round() as u32, (ah * k).round() as u32);
                    (at(kmin), at(kmax))
                } else {
                    (
                        (lim.min_width, lim.min_height),
                        (lim.max_width, lim.max_height),
                    )
                };
                info.min_track = outer(min.0, min.1, win.style, dpi).into();
                if max.0 > 0 && max.1 > 0 {
                    info.max_track = outer(max.0, max.1, win.style, dpi).into();
                }
            }
            0
        }
        (WM_SIZING, Some(win)) => {
            let rect = unsafe { &mut *(l as *mut RECT) };
            sizing(hwnd, win, w, rect);
            1
        }
        (WM_DPICHANGED, _) => {
            let r = unsafe { &*(l as *const RECT) };
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            0
        }
        (WM_DESTROY, _) => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

pub fn error(message: &str) {
    let (text, caption) = (wide(message), wide("Ferritron"));
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), 0x10) };
}

/// Shows the editor in a window and runs until the window closes.
pub fn run(shared: &'static Shared, title: &str) {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let module = unsafe { GetModuleHandleW(std::ptr::null()) };
    let class = wide("FerritronStandalone");
    let wc = WNDCLASSEXW {
        size: size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        proc_,
        cls_extra: 0,
        wnd_extra: 0,
        instance: module,
        icon: std::ptr::null_mut(),
        cursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW as *const u16) },
        background: unsafe { GetSysColorBrush(COLOR_WINDOW) },
        menu_name: std::ptr::null(),
        class_name: class.as_ptr(),
        icon_small: std::ptr::null_mut(),
    };
    unsafe { RegisterClassExW(&wc) };
    let view_api =
        unsafe { ((shared.api.get_extension)(EXT_VIEW.as_ptr()) as *const ViewApi).as_ref() };
    let (w, h) = view_api.map_or((420, 160), |v| (v.width, v.height));
    let resizable =
        view_api.is_some_and(|v| v.min_width != v.max_width || v.min_height != v.max_height);
    let style = if resizable {
        WS_OVERLAPPEDWINDOW
    } else {
        WS_OVERLAPPEDWINDOW & !(WS_THICKFRAME | WS_MAXIMIZEBOX)
    } | WS_CLIPCHILDREN;
    let dpi = unsafe { GetDpiForSystem() }.max(96);
    let (ow, oh) = outer(w, h, style, dpi);
    let title = wide(title);
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            ow,
            oh,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            module,
            std::ptr::null_mut(),
        )
    };
    if hwnd.is_null() {
        return;
    }
    let limits_api = unsafe {
        ((shared.api.get_extension)(EXT_VIEW_LIMITS.as_ptr()) as *const ViewLimitsApi).as_ref()
    };
    let aspect = unsafe {
        ((shared.api.get_extension)(EXT_VIEW_ASPECT.as_ptr()) as *const ViewApi).as_ref()
    }
    .filter(|a| a.width > 0 && a.height > 0)
    .map(|a| (a.width, a.height));
    let mut window = Box::new(Window {
        view_api,
        limits_api,
        aspect,
        view: std::ptr::null_mut(),
        style,
    });
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, &raw mut *window as isize) };
    WINDOW.store(hwnd, Ordering::Release);
    // The view host stays valid until the editor closes (below).
    let host: Box<ViewHost> = Box::new(ViewHost {
        request_resize: Some(request_resize),
        ..view_host::for_shared(shared)
    });
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe { GetClientRect(hwnd, &mut r) };
    if let Some(api) = view_api {
        window.view = unsafe {
            (api.open)(
                hwnd,
                &*host,
                (r.right - r.left) as u32,
                (r.bottom - r.top) as u32,
                scale_of(hwnd),
            )
        };
    }
    if window.view.is_null() {
        // No editor: say so in the window; the plugin still plays.
        let (text, kind) = (
            wide(if crate::japanese() {
                "このプラグインにはエディタがありません。"
            } else {
                "This plugin has no editor."
            }),
            wide("STATIC"),
        );
        unsafe {
            CreateWindowExW(
                0,
                kind.as_ptr(),
                text.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_CENTER | SS_CENTERIMAGE,
                0,
                0,
                r.right,
                r.bottom,
                hwnd,
                std::ptr::null_mut(),
                module,
                std::ptr::null_mut(),
            )
        };
    }
    unsafe { ShowWindow(hwnd, 1) };
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    WINDOW.store(std::ptr::null_mut(), Ordering::Release);
    if let (Some(api), false) = (view_api, window.view.is_null()) {
        unsafe { (api.close)(window.view) };
    }
    drop(host);
}

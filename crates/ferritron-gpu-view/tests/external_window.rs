//! (2.2) External windows for real: an editor in a child window opens a framed and a frameless
//! window, each drawn by its own editor; the test reads their pixels back from the screen, docks
//! and undocks them through the messages a user's drag sends, follows the editor's window, asks
//! a frameless window's hit test, closes one as a user would, and closes the editor.
//! Needs a desktop session and a GPU (what `tests/window.rs` needs).
#![cfg(windows)]

use std::ffi::c_void;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ferritron_core::__private::{Localized, PluginMeta};
use ferritron_core::abi::ViewHost;
use ferritron_core::isolation::{Isolation, ProcessOptions};
use ferritron_core::{
    AudioConfig, Context, ParamCell, ParamChanges, ParamInfo, ParamSet, PluginInfo, PluginKind,
    Process,
};
use ferritron_gpu_view::wgpu;
use ferritron_gpu_view::{
    Decorations, DockOptions, Frame, Gpu, GpuEditor, HitTest, Input, Placement, Ui, WindowError,
    WindowEvent, WindowId, WindowOptions, view_api,
};

// ---- a plugin without parameters, written by hand (no macro) --------------------------------

#[derive(Default)]
struct NoParams(ParamChanges);

impl ParamSet for NoParams {
    fn infos() -> &'static [ParamInfo] {
        &[]
    }
    fn cell(&self, _index: usize) -> &ParamCell {
        panic!("no parameters")
    }
    fn index_of(_id: u32) -> Option<usize> {
        None
    }
    fn changes(&self) -> &ParamChanges {
        &self.0
    }
}

#[derive(Default)]
struct Plug;

impl Process for Plug {
    type Params = NoParams;
    fn process(&mut self, _ctx: &mut Context<'_, NoParams>) {}
}

static INFO: PluginInfo = PluginInfo {
    id: "test.external-windows",
    name: "External windows",
    vendor: "Ztraqto",
    version: "1.0.0",
    url: "",
    email: "",
    kind: PluginKind::Effect,
    class_id: [8; 16],
    isolation: Isolation::Guarded,
    process: ProcessOptions {
        per_instance: false,
        pipeline: false,
    },
    vst3_subcategories: "",
    clap_features: "",
    vst2_id: 0,
    audio: AudioConfig::DEFAULT,
};

impl PluginMeta for Plug {
    const INFO: &'static PluginInfo = &INFO;
    fn localized() -> &'static Localized {
        static L: OnceLock<Localized> = OnceLock::new();
        L.get_or_init(|| Localized::new("test.external-windows", &[], &[("en", "")]))
    }
}

// ---- editors ----------------------------------------------------------------------------------

type Command = Box<dyn FnOnce(&Ui) + Send>;

/// What the editor runs at its next input (the test's way to call `Ui` on the UI thread).
static COMMANDS: Mutex<Vec<Command>> = Mutex::new(Vec::new());
/// The windows drawn: the window's ID (`None` for the editor) and the frame's size.
static DRAWN: Mutex<Vec<(Option<WindowId>, u32, u32)>> = Mutex::new(Vec::new());

fn clear(gpu: &Gpu, frame: &Frame, color: wgpu::Color) {
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &frame.target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(color),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    }));
    gpu.queue.submit([encoder.finish()]);
}

/// The editor in the host's window: runs the test's commands.
struct Main;

impl GpuEditor for Main {
    fn new(_gpu: &Gpu, _ui: &Ui) -> Self {
        Main
    }

    fn render(&mut self, gpu: &Gpu, frame: &Frame, ui: &Ui) {
        DRAWN
            .lock()
            .unwrap()
            .push((ui.window_id(), frame.width, frame.height));
        clear(gpu, frame, wgpu::Color::BLACK);
    }

    fn input(&mut self, event: &Input, ui: &Ui) -> bool {
        if matches!(event, Input::Move { .. }) {
            let commands = std::mem::take(&mut *COMMANDS.lock().unwrap());
            for command in commands {
                command(ui);
            }
        }
        false
    }
}

/// Draws red: the framed window.
struct Red;

impl GpuEditor for Red {
    fn new(_gpu: &Gpu, _ui: &Ui) -> Self {
        Red
    }

    fn render(&mut self, gpu: &Gpu, frame: &Frame, ui: &Ui) {
        DRAWN
            .lock()
            .unwrap()
            .push((ui.window_id(), frame.width, frame.height));
        clear(gpu, frame, wgpu::Color::RED);
    }
}

/// Draws blue: the frameless window, moved by its top 30 logical pixels.
struct Blue;

impl GpuEditor for Blue {
    fn new(_gpu: &Gpu, _ui: &Ui) -> Self {
        Blue
    }

    fn render(&mut self, gpu: &Gpu, frame: &Frame, ui: &Ui) {
        DRAWN
            .lock()
            .unwrap()
            .push((ui.window_id(), frame.width, frame.height));
        clear(gpu, frame, wgpu::Color::BLUE);
    }

    fn hit_test(&self, _x: f64, y: f64, _ui: &Ui) -> HitTest {
        if y < 30.0 {
            HitTest::Caption
        } else {
            HitTest::Client
        }
    }
}

// ---- Win32 plumbing ----------------------------------------------------------------------------

type Hwnd = *mut c_void;

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    w: usize,
    l: isize,
    time: u32,
    pt: [i32; 2],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: *mut c_void,
        inst: *mut c_void,
        param: *mut c_void,
    ) -> Hwnd;
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn SendMessageW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
    fn GetWindow(hwnd: Hwnd, cmd: u32) -> Hwnd;
    fn FindWindowW(class: *const u16, name: *const u16) -> Hwnd;
    fn IsWindow(hwnd: Hwnd) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn GetWindowRect(hwnd: Hwnd, rect: *mut [i32; 4]) -> i32;
    fn SetWindowPos(hwnd: Hwnd, after: Hwnd, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    fn SetThreadDpiAwarenessContext(context: isize) -> isize;
    fn GetDC(hwnd: Hwnd) -> *mut c_void;
    fn ReleaseDC(hwnd: Hwnd, dc: *mut c_void) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetPixel(dc: *mut c_void, x: i32, y: i32) -> u32;
}

const WM_CLOSE: u32 = 0x0010;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_NCHITTEST: u32 = 0x0084;
const WM_MOVING: u32 = 0x0216;
const WM_ENTERSIZEMOVE: u32 = 0x0231;
const WM_EXITSIZEMOVE: u32 = 0x0232;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Runs the message loop of this thread for `d`.
fn pump(d: Duration) {
    let end = Instant::now() + d;
    while Instant::now() < end {
        let mut msg: Msg = unsafe { std::mem::zeroed() };
        while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, 1) } != 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

unsafe extern "C" fn get(_ctx: *mut c_void, _id: u32) -> f64 {
    0.0
}
unsafe extern "C" fn gesture(_ctx: *mut c_void, _id: u32) {}
unsafe extern "C" fn set(_ctx: *mut c_void, _id: u32, _v: f64) {}

/// An open editor in a real window.
struct Opened {
    parent: Hwnd,
    view: *mut c_void,
    api: ferritron_core::abi::ViewApi,
}

impl Opened {
    fn open() -> Opened {
        let class = wide("STATIC");
        // WS_EX_TOPMOST | WS_EX_TOOLWINDOW; WS_POPUP | WS_VISIBLE.
        let parent = unsafe {
            CreateWindowExW(
                0x0000_0088,
                class.as_ptr(),
                std::ptr::null(),
                0x9000_0000,
                100,
                100,
                240,
                140,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert!(!parent.is_null(), "the parent window");
        let api = view_api::<Plug, Main>((240, 140), (100, 60), (800, 600));
        let host = ViewHost {
            ctx: std::ptr::null_mut(),
            get_param: get,
            begin_edit: gesture,
            perform_edit: set,
            end_edit: gesture,
            request_resize: None,
        };
        let view = unsafe { (api.open)(parent, &host, 240, 140, 1.0) };
        assert!(
            !view.is_null(),
            "the view opens (needs a GPU adapter that can present)"
        );
        Opened { parent, view, api }
    }

    fn child(&self) -> Hwnd {
        unsafe { GetWindow(self.parent, 5) } // GW_CHILD
    }

    /// Runs `f` with the editor's `Ui`, on the UI thread, inside the editor's input.
    fn with_ui<R: Send + 'static>(&self, f: impl FnOnce(&Ui) -> R + Send + 'static) -> R {
        let slot = Arc::new(Mutex::new(None));
        let out = slot.clone();
        COMMANDS
            .lock()
            .unwrap()
            .push(Box::new(move |ui| *out.lock().unwrap() = Some(f(ui))));
        unsafe { SendMessageW(self.child(), WM_MOUSEMOVE, 0, 0) };
        let result = slot.lock().unwrap().take();
        result.expect("the editor ran the command")
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            (self.api.close)(self.view);
            DestroyWindow(self.parent);
        }
        pump(Duration::from_millis(20));
    }
}

fn find(title: &str) -> Hwnd {
    let title = wide(title);
    let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    assert!(!hwnd.is_null(), "a window with this title");
    hwnd
}

/// The color at the center of `rect` on the screen, as (red, green, blue).
fn pixel(rect: [f64; 4]) -> (u8, u8, u8) {
    let (x, y) = (
        ((rect[0] + rect[2]) / 2.0) as i32,
        ((rect[1] + rect[3]) / 2.0) as i32,
    );
    let dc = unsafe { GetDC(std::ptr::null_mut()) };
    let c = unsafe { GetPixel(dc, x, y) };
    unsafe { ReleaseDC(std::ptr::null_mut(), dc) };
    (c as u8, (c >> 8) as u8, (c >> 16) as u8)
}

/// A user's drag of `hwnd` by `dx`, `dy` as the system's move loop sends it: enter, one move
/// (which the window may change: snapping), the system placing the window where the message
/// says, exit.
fn drag(hwnd: Hwnd, dx: i32, dy: i32) {
    let mut rect = [0i32; 4];
    unsafe {
        GetWindowRect(hwnd, &mut rect);
        SendMessageW(hwnd, WM_ENTERSIZEMOVE, 0, 0);
    }
    let mut moved = [rect[0] + dx, rect[1] + dy, rect[2] + dx, rect[3] + dy];
    unsafe {
        SendMessageW(hwnd, WM_MOVING, 0, &mut moved as *mut [i32; 4] as isize);
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            moved[0],
            moved[1],
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        SendMessageW(hwnd, WM_EXITSIZEMOVE, 0, 0);
    }
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1.0
}

#[test]
fn external_windows_open_draw_dock_follow_and_close_with_the_editor() {
    // Physical pixels throughout, as the external windows use them.
    unsafe { SetThreadDpiAwarenessContext(-4) };
    let opened = Opened::open();
    pump(Duration::from_millis(100));

    // Errors first: invalid options, the editor's ID, a test Ui without a window.
    let errors = opened.with_ui(|ui| {
        let invalid = WindowOptions {
            size: (0.0, 10.0),
            ..Default::default()
        };
        (
            ui.open_window::<Red>(WindowId(9), invalid),
            ui.open_window::<Red>(WindowId::EDITOR, WindowOptions::default()),
            Ui::for_tests::<Plug>(10.0, 10.0)
                .open_window::<Red>(WindowId(9), WindowOptions::default()),
        )
    });
    assert!(matches!(errors.0, Err(WindowError::InvalidOptions(_))));
    assert_eq!(errors.1, Err(WindowError::IdInUse));
    assert_eq!(errors.2, Err(WindowError::NoEditorWindow));

    // A framed window right of the editor (touching it), a frameless one elsewhere.
    let opened_ids = opened.with_ui(|ui| {
        let editor = ui
            .window_rect(WindowId::EDITOR)
            .expect("the editor's place");
        let red = ui.open_window::<Red>(
            WindowId(1),
            WindowOptions {
                title: "ferritron-test-red".into(),
                size: (200.0, 140.0),
                placement: Placement::Screen {
                    x: editor[2],
                    y: editor[1],
                },
                ..Default::default()
            },
        );
        let blue = ui.open_window::<Blue>(
            WindowId(2),
            WindowOptions {
                title: "ferritron-test-blue".into(),
                size: (160.0, 120.0),
                placement: Placement::Screen {
                    x: editor[0],
                    y: editor[3] + 300.0,
                },
                decorations: Decorations::Frameless {
                    rounded: true,
                    shadow: true,
                    resize_border: 6.0,
                },
                always_on_top: true,
                docking: DockOptions {
                    threshold: 12.0,
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let twice = ui.open_window::<Red>(WindowId(1), WindowOptions::default());
        (red, blue, twice, ui.window_ids())
    });
    assert_eq!(opened_ids.0, Ok(()), "the framed window opens");
    assert_eq!(opened_ids.1, Ok(()), "the frameless window opens");
    assert_eq!(opened_ids.2, Err(WindowError::IdInUse));
    assert_eq!(opened_ids.3, vec![WindowId(1), WindowId(2)]);
    let (red, blue) = (find("ferritron-test-red"), find("ferritron-test-blue"));
    pump(Duration::from_millis(400));

    // Each window drew its own content, each in its own frame size.
    let drawn = DRAWN.lock().unwrap().clone();
    assert!(drawn.iter().any(|d| d.0 == Some(WindowId(1))), "red drew");
    assert!(drawn.iter().any(|d| d.0 == Some(WindowId(2))), "blue drew");
    assert!(drawn.iter().any(|d| d.0.is_none()), "the editor drew");
    let rects = opened.with_ui(|ui| {
        (
            ui.window_rect(WindowId::EDITOR).unwrap(),
            ui.window_rect(WindowId(1)).unwrap(),
            ui.window_rect(WindowId(2)).unwrap(),
        )
    });
    let (editor, red_rect, blue_rect) = rects;
    let (r, g, b) = pixel(red_rect);
    assert!(
        r > 200 && g < 60 && b < 60,
        "red on the screen, read {r} {g} {b}"
    );
    let (r, g, b) = pixel(blue_rect);
    assert!(
        b > 200 && r < 60 && g < 60,
        "blue on the screen, read {r} {g} {b}"
    );

    // Red touches the editor: they form a group. Blue is alone.
    assert!(
        near(red_rect[0], editor[2]),
        "red placed at the editor's right edge"
    );
    let groups = opened.with_ui(|ui| (ui.window_group(WindowId(1)), ui.window_group(WindowId(2))));
    assert_eq!(groups.0, vec![WindowId::EDITOR, WindowId(1)]);
    assert_eq!(groups.1, vec![WindowId(2)]);

    // The frameless window's regions: caption at the top, the resize border, the content.
    let at = |x: f64, y: f64| {
        let l = ((y as i32 as u32 as isize) << 16) | (x as i32 as u16 as isize);
        unsafe { SendMessageW(blue, WM_NCHITTEST, 0, l) }
    };
    let (cx, cy) = (
        (blue_rect[0] + blue_rect[2]) / 2.0,
        (blue_rect[1] + blue_rect[3]) / 2.0,
    );
    assert_eq!(at(cx, blue_rect[1] + 15.0), 2, "HTCAPTION");
    assert_eq!(at(cx, cy), 1, "HTCLIENT");
    assert_eq!(at(blue_rect[0] + 1.0, cy), 10, "HTLEFT");

    // Dock blue below red: moved 5 px off red's bottom left, then dragged by a pixel, it snaps.
    let moved =
        opened.with_ui(move |ui| ui.move_window(WindowId(2), red_rect[0] + 3.0, red_rect[3] + 5.0));
    assert!(moved);
    drag(blue, 0, 1);
    let (blue_rect, group) = opened.with_ui(|ui| {
        (
            ui.window_rect(WindowId(2)).unwrap(),
            ui.window_group(WindowId(2)),
        )
    });
    assert!(
        near(blue_rect[1], red_rect[3]),
        "snapped onto red's bottom edge"
    );
    assert!(
        near(blue_rect[0], red_rect[0]),
        "and lined up with its left edge"
    );
    assert_eq!(group, vec![WindowId::EDITOR, WindowId(1), WindowId(2)]);

    // The host's window moves: the editor's group follows it.
    let mut parent = [0i32; 4];
    unsafe {
        GetWindowRect(opened.parent, &mut parent);
        SetWindowPos(
            opened.parent,
            std::ptr::null_mut(),
            parent[0] + 50,
            parent[1] + 30,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    pump(Duration::from_millis(150));
    let followed = opened.with_ui(|ui| {
        (
            ui.window_rect(WindowId(1)).unwrap(),
            ui.window_rect(WindowId(2)).unwrap(),
        )
    });
    assert!(near(followed.0[0], red_rect[0] + 50.0) && near(followed.0[1], red_rect[1] + 30.0));
    assert!(near(followed.1[0], blue_rect[0] + 50.0) && near(followed.1[1], blue_rect[1] + 30.0));

    // Pulled within the threshold, blue stays docked; pulled farther, it leaves the group.
    drag(blue, 0, 8);
    assert_eq!(
        opened.with_ui(|ui| ui.window_group(WindowId(2))).len(),
        3,
        "held within the threshold"
    );
    drag(blue, 0, 80);
    assert_eq!(
        opened.with_ui(|ui| ui.window_group(WindowId(2))),
        vec![WindowId(2)],
        "detached beyond it"
    );

    // The user closes red: it goes, and the editor is told.
    unsafe { SendMessageW(red, WM_CLOSE, 0, 0) };
    assert_eq!(unsafe { IsWindowVisible(red) }, 0, "hidden at once");
    pump(Duration::from_millis(50));
    assert_eq!(unsafe { IsWindow(red) }, 0, "destroyed after the message");
    let (open, events) = opened.with_ui(|ui| (ui.window_ids(), ui.take_window_events()));
    assert_eq!(open, vec![WindowId(2)]);
    assert_eq!(events, vec![WindowEvent::Closed(WindowId(1))]);

    // Closed by the editor: its ID is free at once, the window goes after the message.
    let reopened = opened.with_ui(|ui| {
        let opened = ui.open_window::<Red>(
            WindowId(3),
            WindowOptions {
                title: "ferritron-test-third".into(),
                ..Default::default()
            },
        );
        (
            opened,
            ui.close_window(WindowId(3)),
            ui.is_window_open(WindowId(3)),
            ui.close_window(WindowId(3)),
        )
    });
    assert_eq!(reopened, (Ok(()), true, false, false));
    pump(Duration::from_millis(50));
    assert!(
        unsafe { FindWindowW(std::ptr::null(), wide("ferritron-test-third").as_ptr()) }.is_null()
    );

    // Closing the editor closes the rest.
    drop(opened);
    assert_eq!(unsafe { IsWindow(blue) }, 0, "closed with the editor");
}

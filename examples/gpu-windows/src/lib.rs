//! External windows (2.2): the editor opens a framed window with a gain slider and a frameless
//! panel moved by its top bar, each with its own content on the same parameters. Drag them near
//! each other, the editor or a screen edge: they dock. Dragging the panel's top bar moves it, its
//! edges resize it; when windows are docked to the editor, they follow the host's window.

use ferritron::gpu_view::fng::{self, Color, Fonts, Point, Rect, Scene, TextStyle};
use ferritron::gpu_view::{
    Button, Decorations, FngAdapter, FngEditor, HitTest, Input, Placement, Ui, WindowEvent,
    WindowId, WindowOptions,
};
use ferritron::prelude::*;

#[derive(Default)]
struct GpuWindows {
    ramp: Vec<f32>,
}

#[ferritron::plugin]
impl Process for GpuWindows {
    fn activate(&mut self, setup: &Setup) {
        self.ramp = vec![0.0; setup.max_block_size];
    }

    fn process(&mut self, ctx: &mut Context) {
        let frames = ctx.io().frames();
        let ramp = &mut self.ramp[..frames];
        if ctx.ramp(&ctx.params().gain, ramp) {
            for c in 0..ctx.io().num_channels() {
                for (s, db) in ctx.io().channel_mut(c).iter_mut().zip(ramp.iter()) {
                    *s *= db_to_gain(*db);
                }
            }
        } else {
            let gain = db_to_gain(ctx.params().gain.value());
            ctx.io().for_each_sample(|s| *s *= gain);
        }
    }
}

const FRAMED: WindowId = WindowId(1);
const PANEL: WindowId = WindowId(2);

const TEXT: u32 = 0xe6e8ee;
const MUTED: u32 = 0x9aa0ac;

fn font(size: f32) -> (Fonts, TextStyle) {
    let mut fonts = Fonts::new();
    let font = fonts.query(&fng::FontQuery {
        language: Some("ja"),
        ..Default::default()
    });
    (fonts, TextStyle::new(font, size))
}

fn inside(r: Rect, x: f64, y: f64) -> bool {
    let (x, y) = (x as f32, y as f32);
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}

fn gain_text(ui: &Ui) -> String {
    format!("ゲイン  {:.1} dB", ui.value("gain"))
}

/// The editor in the host's window: two buttons that open and close the external windows.
pub struct Editor {
    fonts: Fonts,
    style: TextStyle,
    /// The last thing that happened, shown under the buttons.
    status: String,
}

impl Editor {
    fn button(ui: &Ui, index: usize) -> Rect {
        let w = (ui.width() as f32 - 3.0 * 16.0) / 2.0;
        Rect::new(16.0 + index as f32 * (w + 16.0), 64.0, w, 48.0)
    }

    fn toggle(&mut self, ui: &Ui, id: WindowId) {
        if ui.close_window(id) {
            self.status = String::new();
            return;
        }
        let opened = if id == FRAMED {
            ui.open_window::<FngAdapter<GainWindow>>(
                id,
                WindowOptions {
                    title: "ゲイン".into(),
                    size: (360.0, 120.0),
                    // Below the editor, docked to it.
                    placement: Placement::Editor {
                        x: 0.0,
                        y: ui.height(),
                    },
                    min_size: Some((240.0, 100.0)),
                    max_size: Some((900.0, 300.0)),
                    ..Default::default()
                },
            )
        } else {
            ui.open_window::<FngAdapter<Panel>>(
                id,
                WindowOptions {
                    title: "パネル".into(),
                    size: (220.0, 180.0),
                    // Right of the editor, docked to it.
                    placement: Placement::Editor {
                        x: ui.width(),
                        y: 0.0,
                    },
                    // Resized by its outer 6 pixels.
                    min_size: Some((200.0, 140.0)),
                    max_size: Some((600.0, 400.0)),
                    decorations: Decorations::Frameless {
                        rounded: true,
                        shadow: true,
                        resize_border: 6.0,
                    },
                    ..Default::default()
                },
            )
        };
        self.status = match opened {
            Ok(()) => String::new(),
            Err(error) => format!("開けませんでした: {error}"),
        };
    }
}

impl FngEditor for Editor {
    fn new(_ui: &Ui) -> Self {
        let (fonts, style) = font(16.0);
        Self {
            fonts,
            style,
            status: String::new(),
        }
    }

    fn draw(&mut self, scene: &mut Scene, ui: &Ui) {
        for event in ui.take_window_events() {
            if let WindowEvent::Closed(id) = event {
                self.status = format!("ウィンドウ {} が閉じられました", id.0);
            }
        }
        let title = self.fonts.layout(&gain_text(ui), &self.style);
        scene.text(&title, Point::new(16.0, 32.0), Color::hex(TEXT));
        let labels = ["フレームあり", "フレームなし"];
        for (i, id) in [FRAMED, PANEL].into_iter().enumerate() {
            let open = ui.is_window_open(id);
            let r = Self::button(ui, i);
            let fill = if open { 0x4f9dff } else { 0x34363d };
            scene.fill_round_rect(r, 8.0, Color::hex(fill));
            let verb = if open { "閉じる" } else { "開く" };
            let label = self
                .fonts
                .layout(&format!("{}を{verb}", labels[i]), &self.style);
            scene.text(&label, Point::new(r.x + 12.0, r.y + 30.0), Color::hex(TEXT));
        }
        if !self.status.is_empty() {
            let status = self.fonts.layout(&self.status, &self.style);
            scene.text(&status, Point::new(16.0, 148.0), Color::hex(MUTED));
        }
    }

    fn input(&mut self, event: &Input, ui: &Ui) -> bool {
        let Input::Press {
            x,
            y,
            button: Button::Left,
            ..
        } = *event
        else {
            return false;
        };
        for (i, id) in [FRAMED, PANEL].into_iter().enumerate() {
            if inside(Self::button(ui, i), x, y) {
                self.toggle(ui, id);
                return true;
            }
        }
        false
    }
}

/// The framed window: a gain slider over its whole width (the same parameter as the editor's).
pub struct GainWindow {
    fonts: Fonts,
    style: TextStyle,
    dragging: bool,
}

impl GainWindow {
    const MARGIN: f32 = 24.0;

    fn track(ui: &Ui) -> Rect {
        let (w, h) = (ui.width() as f32, ui.height() as f32);
        Rect::new(Self::MARGIN, h * 0.6 - 8.0, w - 2.0 * Self::MARGIN, 16.0)
    }

    fn at(x: f64, ui: &Ui) -> f64 {
        let t = Self::track(ui);
        ((x as f32 - t.x) / t.w).clamp(0.0, 1.0) as f64
    }
}

impl FngEditor for GainWindow {
    fn new(_ui: &Ui) -> Self {
        let (fonts, style) = font(18.0);
        Self {
            fonts,
            style,
            dragging: false,
        }
    }

    fn draw(&mut self, scene: &mut Scene, ui: &Ui) {
        let track = Self::track(ui);
        let t = ui.normalized("gain") as f32;
        scene.fill_round_rect(track, 8.0, Color::hex(0x34363d));
        scene.fill_round_rect(
            Rect::new(track.x, track.y, (track.w * t).max(16.0), track.h),
            8.0,
            Color::hex(0x4f9dff),
        );
        scene.fill_circle(
            Point::new(track.x + track.w * t, track.y + 8.0),
            12.0,
            Color::hex(0xf2f4f8),
        );
        let label = self.fonts.layout(&gain_text(ui), &self.style);
        scene.text(&label, Point::new(Self::MARGIN, 32.0), Color::hex(TEXT));
    }

    fn input(&mut self, event: &Input, ui: &Ui) -> bool {
        match *event {
            Input::Press {
                x,
                button: Button::Left,
                ..
            } => {
                self.dragging = true;
                ui.begin("gain");
                ui.set_normalized("gain", Self::at(x, ui));
                true
            }
            Input::Move { x, .. } if self.dragging => {
                ui.set_normalized("gain", Self::at(x, ui));
                true
            }
            Input::Release { .. } if self.dragging => {
                self.dragging = false;
                ui.end("gain");
                false
            }
            _ => false,
        }
    }
}

/// The frameless panel: its top bar moves the window, the × closes it.
pub struct Panel {
    fonts: Fonts,
    style: TextStyle,
}

impl Panel {
    const BAR: f32 = 28.0;

    fn close_button(ui: &Ui) -> Rect {
        Rect::new(ui.width() as f32 - Self::BAR, 0.0, Self::BAR, Self::BAR)
    }
}

impl FngEditor for Panel {
    fn new(_ui: &Ui) -> Self {
        let (fonts, style) = font(15.0);
        Self { fonts, style }
    }

    fn background(&self) -> Color {
        Color::hex(0x24262c)
    }

    fn draw(&mut self, scene: &mut Scene, ui: &Ui) {
        let w = ui.width() as f32;
        scene.fill_rect(Rect::new(0.0, 0.0, w, Self::BAR), Color::hex(0x34363d));
        let bar = self.fonts.layout("ここをドラッグして移動", &self.style);
        scene.text(&bar, Point::new(10.0, 19.0), Color::hex(MUTED));
        let close = self.fonts.layout("×", &self.style);
        let c = Self::close_button(ui);
        scene.text(&close, Point::new(c.x + 9.0, 19.0), Color::hex(TEXT));
        let value = self.fonts.layout(&gain_text(ui), &self.style);
        scene.text(&value, Point::new(12.0, 70.0), Color::hex(TEXT));
        let hint = self
            .fonts
            .layout("ほかのウィンドウの縁に近づけると吸着します", &self.style);
        scene.text(&hint, Point::new(12.0, 110.0), Color::hex(MUTED));
    }

    fn input(&mut self, event: &Input, ui: &Ui) -> bool {
        if let Input::Press {
            x,
            y,
            button: Button::Left,
            ..
        } = *event
            && inside(Self::close_button(ui), x, y)
            && let Some(id) = ui.window_id()
        {
            ui.close_window(id);
        }
        false
    }

    fn hit_test(&self, x: f64, y: f64, ui: &Ui) -> HitTest {
        if (y as f32) < Self::BAR && !inside(Self::close_button(ui), x, y) {
            HitTest::Caption
        } else {
            HitTest::Client
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_moves_by_its_bar_but_not_by_its_close_button() {
        let ui = Ui::for_tests::<GpuWindows>(220.0, 180.0);
        let panel = Panel::new(&ui);
        assert_eq!(panel.hit_test(40.0, 10.0, &ui), HitTest::Caption);
        assert_eq!(panel.hit_test(210.0, 10.0, &ui), HitTest::Client, "the ×");
        assert_eq!(panel.hit_test(40.0, 100.0, &ui), HitTest::Client);
    }

    #[test]
    fn the_buttons_say_when_a_window_cannot_open() {
        // A test Ui has no editor window: the window does not open, and the editor says why.
        let ui = Ui::for_tests::<GpuWindows>(420.0, 180.0);
        let mut editor = Editor::new(&ui);
        let b = Editor::button(&ui, 1);
        let press = Input::Press {
            x: (b.x + 4.0) as f64,
            y: (b.y + 4.0) as f64,
            button: Button::Left,
            modifiers: Default::default(),
        };
        assert!(editor.input(&press, &ui));
        assert!(!ui.is_window_open(PANEL));
        assert!(
            editor.status.starts_with("開けませんでした"),
            "{}",
            editor.status
        );
    }
}

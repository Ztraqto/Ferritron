//! Editors drawn with Ferritron Native Graphics (feature `fng`).
//!
//! A [`FngEditor`] describes each frame as an `fng::Scene` in logical pixels;
//! [`FngAdapter`] turns it into a [`GpuEditor`] (the renderer, atlas and
//! device handling are done for you):
//!
//! ```toml
//! [view]
//! backend = "gpu"
//! editor  = "FngAdapter<Editor>"
//! ```
//!
//! An editor whose picture is mostly still (panels, labels, images) and only
//! partly moving (knobs, meters, values, animations) draws the still part in
//! [`FngEditor::draw_still`]: it is drawn once and kept ("baked"), and each
//! frame only draws the moving part over it (see [`FngEditor::draw_still`]).
//!
//! Anything an editor needs beyond that stays possible: `GpuEditor` is still
//! the open extension point, and `FngAdapter` is only one implementation.

use super::{Frame, Gpu, GpuEditor, Input, Key, Modifiers, Ui};
use ::fng;

/// An editor that draws with FNG.
pub trait FngEditor: 'static {
    /// Creates the editor when the host opens it.
    fn new(ui: &Ui) -> Self
    where
        Self: Sized;

    /// Describes one frame. `scene` arrives empty; coordinates are logical
    /// pixels from the top left, `ui.width()` by `ui.height()`. With
    /// [`draw_still`](FngEditor::draw_still), only the moving part: it is drawn
    /// over the still one.
    fn draw(&mut self, scene: &mut fng::Scene, ui: &Ui);

    /// The part of the picture that does not move: backgrounds, panels, frames,
    /// labels, scales, images. It is drawn once and kept ("baked"), and drawn
    /// again only when [`still_version`](FngEditor::still_version), the size,
    /// the scale or the [`background`](FngEditor::background) changes; every
    /// frame then only draws [`draw`](FngEditor::draw) over it. Default: nothing
    /// (everything is drawn every frame by `draw`).
    ///
    /// Put everything that changes in `draw`: knobs and their values, meters,
    /// hover and press highlights, animations, a preset name. What is in
    /// `draw_still` is shown as it was last drawn until the version changes.
    ///
    /// What it saves: on the CPU (no GPU), no picture-sized buffer is kept for
    /// it, and each frame only draws the still part again under where the moving
    /// part was (a knob's box, a meter's column), not the whole window. On the
    /// GPU, the still part is one texture (4 bytes per pixel) drawn with one
    /// quad, so a frame only prepares the moving part, and the still part's
    /// masks can leave the atlas. The texture is [`fng::LayerId`]`(u32::MAX)`:
    /// do not use that id. A still part with a backdrop blur is drawn in full
    /// every frame on the CPU (the blur reads around the parts drawn again).
    fn draw_still(&mut self, scene: &mut fng::Scene, ui: &Ui) {
        let _ = (scene, ui);
    }

    /// Changes whenever [`draw_still`](FngEditor::draw_still) would draw
    /// something else (a new theme, a preset name shown in the still part, a
    /// panel opened). Default: 0 (it never changes).
    fn still_version(&self) -> u64 {
        0
    }

    /// The editor's own wgpu drawing, between [`draw`](FngEditor::draw) and
    /// [`draw_over`](FngEditor::draw_over): a shader of its own, a 3D view, video. `frame.target`
    /// already holds `draw`'s picture, so load it (`LoadOp::Load`), do not clear it, and submit
    /// the work before returning. Not called when the view draws on the CPU (no GPU); then
    /// [`draw_without_gpu`](FngEditor::draw_without_gpu) stands in for it. Default: nothing.
    fn render_gpu(&mut self, gpu: &Gpu, frame: &Frame, ui: &Ui) {
        let _ = (gpu, frame, ui);
    }

    /// What [`render_gpu`](FngEditor::render_gpu) draws, with FNG, for the CPU mode (no GPU):
    /// drawn between `draw` and `draw_over`. Default: nothing.
    fn draw_without_gpu(&mut self, scene: &mut fng::Scene, ui: &Ui) {
        let _ = (scene, ui);
    }

    /// Drawn over the editor's own GPU drawing (an FNG scene of its own; arrives empty).
    /// Default: nothing, so editors without [`render_gpu`](FngEditor::render_gpu) draw
    /// everything in [`draw`](FngEditor::draw).
    fn draw_over(&mut self, scene: &mut fng::Scene, ui: &Ui) {
        let _ = (scene, ui);
    }

    /// The color the frame starts from.
    fn background(&self) -> fng::Color {
        fng::Color::hex(0x1b1c20)
    }

    /// Mouse and key input (see [`GpuEditor::input`]). Returns whether to redraw.
    fn input(&mut self, event: &Input, ui: &Ui) -> bool {
        let _ = (event, ui);
        false
    }

    fn wants_key(&self, key: Key, modifiers: Modifiers) -> bool {
        let _ = (key, modifiers);
        false
    }

    /// Whether to redraw continuously (meters, animation): once per display refresh.
    fn animating(&self) -> bool {
        false
    }

    /// When the next frame is wanted (see [`GpuEditor::next_frame`]); the default is made from
    /// [`animating`](FngEditor::animating).
    fn next_frame(&self) -> Option<std::time::Duration> {
        self.animating().then_some(std::time::Duration::ZERO)
    }

    /// (2.2) The regions of a frameless external window (see [`GpuEditor::hit_test`]).
    fn hit_test(&self, x: f64, y: f64, ui: &Ui) -> crate::HitTest {
        let _ = (x, y, ui);
        crate::HitTest::Client
    }
}

/// Makes a [`FngEditor`] a [`GpuEditor`].
///
/// It draws on two backends: the GPU one (`fng::Renderer`, made by [`GpuEditor::new`]) and the
/// CPU one (`fng::CpuRenderer`, used by [`GpuEditor::render_cpu`] when the view has no GPU). The
/// scene is the same for both, so the picture is the same up to the backends' rounding.
pub struct FngAdapter<E: FngEditor> {
    pub editor: E,
    /// The GPU renderer; `None` when the editor was made for the CPU mode.
    renderer: Option<fng::Renderer>,
    scene: fng::Scene,
    /// The scene of [`FngEditor::draw_over`].
    over: fng::Scene,
    /// The CPU renderer, made the first time a frame is drawn on the CPU.
    cpu: Option<fng::CpuRenderer>,
    /// The still part ([`FngEditor::draw_still`]), what it was drawn for, and a number that
    /// changes with it (the version of the GPU layer and of the CPU bake).
    still: fng::Scene,
    still_key: Option<StillKey>,
    still_serial: u64,
    /// What the CPU frames keep between frames for the still part.
    bake: fng::Bake,
}

/// What the still part depends on besides the editor's state.
#[derive(Clone, Copy, PartialEq)]
struct StillKey {
    version: u64,
    size: (u64, u64),
    scale: u64,
    background: [u32; 4],
}

/// The GPU layer holding the still part (see [`FngEditor::draw_still`]).
const STILL_LAYER: fng::LayerId = fng::LayerId(u32::MAX);

/// Largest side, in pixels, of a still part kept as one texture (FNG's layer limit); a larger
/// window draws it every frame.
const STILL_MAX_PX: u32 = 4096;

impl<E: FngEditor> FngAdapter<E> {
    fn with(editor: E, renderer: Option<fng::Renderer>) -> Self {
        Self {
            editor,
            renderer,
            scene: fng::Scene::new(),
            over: fng::Scene::new(),
            cpu: None,
            still: fng::Scene::new(),
            still_key: None,
            still_serial: 0,
            bake: fng::Bake::new(),
        }
    }

    /// Record the still part again when what it depends on changed.
    fn record_still(&mut self, ui: &Ui, scale: f64) {
        let bg = self.editor.background();
        let key = StillKey {
            version: self.editor.still_version(),
            size: (ui.width().to_bits(), ui.height().to_bits()),
            scale: scale.to_bits(),
            background: [
                bg.r.to_bits(),
                bg.g.to_bits(),
                bg.b.to_bits(),
                bg.a.to_bits(),
            ],
        };
        if self.still_key != Some(key) {
            self.still.clear();
            self.editor.draw_still(&mut self.still, ui);
            self.still_key = Some(key);
            self.still_serial += 1;
        }
    }
}

impl<E: FngEditor> GpuEditor for FngAdapter<E> {
    fn new(gpu: &Gpu, ui: &Ui) -> Self {
        let t = std::time::Instant::now();
        let editor = E::new(ui);
        super::trace("editor", t);
        let t = std::time::Instant::now();
        // The pipelines are compiled once per device (D-2), and possibly ahead of time (D-1).
        let renderer = match super::device_key() {
            Some(key) => fng::Renderer::new_shared(&gpu.device, gpu.format, key),
            None => fng::Renderer::new(&gpu.device, gpu.format),
        };
        super::trace("renderer", t);
        Self::with(editor, Some(renderer))
    }

    fn new_cpu(ui: &Ui) -> Option<Self> {
        Some(Self::with(E::new(ui), None))
    }

    fn render(&mut self, gpu: &Gpu, frame: &Frame, ui: &Ui) {
        if self.renderer.is_none() {
            return;
        }
        let t0 = std::time::Instant::now();
        ui.begin_frame();
        self.record_still(ui, frame.scale);
        self.scene.clear();
        if !self.still.is_empty() {
            if frame.width <= STILL_MAX_PX && frame.height <= STILL_MAX_PX {
                // one texture, drawn again only when the still part changed
                let still = &self.still;
                self.scene.layer(
                    STILL_LAYER,
                    (ui.width() as f32, ui.height() as f32),
                    self.still_serial,
                    |s| s.draw_scene(still),
                );
            } else {
                self.scene.draw_scene(&self.still);
            }
        }
        self.editor.draw(&mut self.scene, ui);
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let t1 = std::time::Instant::now();
        let options = fng::RenderOptions::new((frame.width, frame.height))
            .with_scale(frame.scale as f32)
            .with_clear(self.editor.background());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("fng-editor"),
            });
        renderer.render(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &frame.target,
            &self.scene,
            options,
        );
        let t2 = std::time::Instant::now();
        // `render` writes buffers through the queue: submit before the next `render`.
        gpu.queue.submit([encoder.finish()]);
        if frame.index < 20 {
            // D-4: where a frame's time goes (FERRITRON_TRACE).
            super::trace_frame(
                frame.index,
                &[
                    ("scene", t1 - t0),
                    ("fng prepare+encode", t2 - t1),
                    ("submit", t2.elapsed()),
                ],
            );
        }
        self.editor.render_gpu(gpu, frame, ui);
        self.over.clear();
        self.editor.draw_over(&mut self.over, ui);
        if !self.over.is_empty() {
            let options =
                fng::RenderOptions::new((frame.width, frame.height)).with_scale(frame.scale as f32);
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("fng-editor-over"),
                });
            renderer.render(
                &gpu.device,
                &gpu.queue,
                &mut encoder,
                &frame.target,
                &self.over,
                options,
            );
            gpu.queue.submit([encoder.finish()]);
        }
    }

    fn render_cpu(&mut self, ui: &Ui, size: (u32, u32), scale: f64, out: &mut Vec<u8>) -> bool {
        // The buffer is resized only when its size changed: a repeat frame allocates nothing.
        let len = size.0 as usize * size.1 as usize * 4;
        if out.len() != len {
            out.resize(len, 0);
        }
        // One scene on the CPU: `draw`, the stand-in for the GPU drawing, then `draw_over`.
        ui.begin_frame();
        self.record_still(ui, scale);
        self.scene.clear();
        self.editor.draw(&mut self.scene, ui);
        self.over.clear();
        self.editor.draw_without_gpu(&mut self.over, ui);
        self.editor.draw_over(&mut self.over, ui);
        self.scene.draw_scene(&self.over);
        let options = fng::RenderOptions::new(size)
            .with_scale(scale as f32)
            .with_clear(self.editor.background());
        let cpu = self.cpu.get_or_insert_with(fng::CpuRenderer::new);
        let drawn = if self.still.is_empty() {
            cpu.render_into(
                &self.scene,
                &options,
                out,
                fng::PixelFormat::Bgra8Premultiplied,
            )
        } else {
            // `out` is the view's buffer, kept between frames: it holds the last frame, so only
            // what moved is drawn again
            let r = cpu.render_baked(
                &mut self.bake,
                &self.still,
                self.still_serial,
                &self.scene,
                &options,
                out,
                fng::PixelFormat::Bgra8Premultiplied,
            );
            if self.bake.stats().full {
                // most masks and shadows the full frame kept were the still part's
                cpu.trim();
            }
            r
        };
        match drawn {
            Ok(()) => true,
            Err(error) => {
                ferritron_core::log!("gpu-view", "the CPU frame could not be drawn: {error}");
                false
            }
        }
    }

    fn input(&mut self, event: &Input, ui: &Ui) -> bool {
        self.editor.input(event, ui)
    }

    fn wants_key(&self, key: Key, modifiers: Modifiers) -> bool {
        self.editor.wants_key(key, modifiers)
    }

    fn animating(&self) -> bool {
        self.editor.animating()
    }

    fn next_frame(&self) -> Option<std::time::Duration> {
        self.editor.next_frame()
    }

    fn hit_test(&self, x: f64, y: f64, ui: &Ui) -> crate::HitTest {
        self.editor.hit_test(x, y, ui)
    }
}

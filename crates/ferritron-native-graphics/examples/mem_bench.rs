//! Memory used to draw a typical plugin editor: a still background (panels, shadows, labels,
//! an image) with knobs, meters and an animation that move every frame.
//!
//! `cargo run --release --example mem_bench --features cpu -- <mode> [width height scale frames]`
//!
//! Modes: `cpu-full` (the whole scene every frame, CPU), `cpu-bake` (the still part baked once,
//! CPU), `gpu-full`, `gpu-bake` (the same on the GPU). It prints the Rust heap (live and peak,
//! counted by this program's allocator) and, on Windows, the process's private bytes and peak
//! working set. Run each mode in its own process: the numbers are per process.

use std::alloc::{GlobalAlloc, Layout as AllocLayout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use fng::*;

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(n: usize) {
    let now = LIVE.fetch_add(n, Ordering::Relaxed) + n;
    PEAK.fetch_max(now, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: AllocLayout) -> *mut u8 {
        grew(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: AllocLayout) -> *mut u8 {
        grew(l.size());
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: AllocLayout) {
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: AllocLayout, n: usize) -> *mut u8 {
        if n >= l.size() {
            grew(n - l.size());
        } else {
            LIVE.fetch_sub(l.size() - n, Ordering::Relaxed);
        }
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

/// `(private bytes, peak working set)` of this process, in bytes (Windows; zeros elsewhere).
fn os_memory() -> (usize, usize) {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct Counters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
            private_usage: usize,
        }
        unsafe extern "system" {
            fn GetCurrentProcess() -> isize;
            fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, cb: u32) -> i32;
        }
        let mut c = Counters {
            cb: std::mem::size_of::<Counters>() as u32,
            ..Default::default()
        };
        // SAFETY: `c` is a PROCESS_MEMORY_COUNTERS_EX of the size given.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
        if ok != 0 {
            return (c.private_usage, c.peak_working_set_size);
        }
    }
    (0, 0)
}

fn mb(n: usize) -> String {
    format!("{:7.1} MB", n as f64 / (1024.0 * 1024.0))
}

fn report(label: &str) {
    let (private, peak_ws) = os_memory();
    println!(
        "{label:<22} heap live {}  heap peak {}  private {}  peak working set {}",
        mb(LIVE.load(Ordering::Relaxed)),
        mb(PEAK.load(Ordering::Relaxed)),
        mb(private),
        mb(peak_ws)
    );
}

/// The editor: fonts, the image and the text styles.
struct Ui {
    fonts: Fonts,
    title: TextStyle,
    label: TextStyle,
    small: TextStyle,
    logo: Option<ImageId>,
    w: f32,
    h: f32,
}

const KNOBS: usize = 8;

impl Ui {
    fn knob_center(&self, i: usize) -> Point {
        let col = (i % 4) as f32;
        let row = (i / 4) as f32;
        Point::new(80.0 + col * 150.0, 220.0 + row * 170.0)
    }

    /// The part that never moves.
    fn draw_still(&mut self, s: &mut Scene) {
        let (w, h) = (self.w, self.h);
        s.fill_rect(
            Rect::new(0.0, 0.0, w, h),
            Paint::Linear {
                start: Point::new(0.0, 0.0),
                end: Point::new(0.0, h),
                stops: Stops::two(Color::hex(0x24272f), Color::hex(0x15171c)),
            },
        );
        // header
        s.fill_rect(Rect::new(0.0, 0.0, w, 56.0), Color::hex(0x2b2f3a));
        let title = self
            .fonts
            .layout("Ferritron リバーブ  Hall / Plate / Room", &self.title);
        s.text(&title, Point::new(24.0, 14.0), Color::hex(0xe8ecf4));
        // panels with shadows
        let panels = [
            Rect::new(16.0, 72.0, 620.0, h - 88.0),
            Rect::new(652.0, 72.0, w - 668.0, (h - 104.0) / 2.0),
            Rect::new(
                652.0,
                88.0 + (h - 104.0) / 2.0,
                w - 668.0,
                (h - 104.0) / 2.0,
            ),
        ];
        for p in panels {
            s.shadow(
                p,
                14.0,
                ShadowStyle {
                    blur: 24.0,
                    offset: Point::new(0.0, 6.0),
                    color: Color::BLACK.with_alpha(0.55),
                },
            );
            s.fill_round_rect(p, 14.0, Color::hex(0x2f3441));
            s.stroke_round_rect(p, 14.0, &Stroke::width(1.0), Color::hex(0x454c5e));
        }
        // knob backgrounds, tick marks and names
        let names = [
            "サイズ",
            "ディケイ",
            "プリディレイ",
            "ダンピング",
            "幅",
            "ミックス",
            "ロー",
            "ハイ",
        ];
        for i in 0..KNOBS {
            let c = self.knob_center(i);
            s.shadow(
                Rect::new(c.x - 44.0, c.y - 44.0, 88.0, 88.0),
                44.0,
                ShadowStyle {
                    blur: 12.0,
                    offset: Point::new(0.0, 3.0),
                    color: Color::BLACK.with_alpha(0.5),
                },
            );
            s.fill_circle(
                c,
                44.0,
                Paint::Radial {
                    center: Point::new(c.x - 10.0, c.y - 12.0),
                    radius: 60.0,
                    stops: Stops::two(Color::hex(0x4a5163), Color::hex(0x262a33)),
                },
            );
            for t in 0..11 {
                let a = (135.0 + 27.0 * t as f32).to_radians();
                let (sn, cs) = a.sin_cos();
                s.stroke_line(
                    Point::new(c.x + cs * 50.0, c.y + sn * 50.0),
                    Point::new(c.x + cs * 56.0, c.y + sn * 56.0),
                    &Stroke::width(1.5),
                    Color::hex(0x6b7388),
                );
            }
            let name = self.fonts.layout(names[i], &self.label);
            s.text_line(
                &name,
                Point::new(c.x, c.y + 64.0),
                Align::Center,
                Color::hex(0xb8c0d0),
            );
        }
        // a display: grid and axis labels
        let d = panels[1];
        for k in 1..10 {
            let x = d.x + d.w * k as f32 / 10.0;
            s.stroke_line(
                Point::new(x, d.y + 8.0),
                Point::new(x, d.bottom() - 8.0),
                &Stroke::width(1.0),
                Color::hex(0x3a4050),
            );
            let l = self.fonts.layout(&format!("{}k", k * 2), &self.small);
            s.text(
                &l,
                Point::new(x + 2.0, d.bottom() - 20.0),
                Color::hex(0x7d869a),
            );
        }
        // a logo image and a paragraph
        if let Some(logo) = self.logo {
            s.image(logo, Rect::new(w - 140.0, 4.0, 48.0, 48.0));
        }
        let para = "このプラグインは Ferritron で作られています。ノブをドラッグして値を変え、ダブルクリックで初期値に戻ります。Shift+ドラッグで細かく調整できます。";
        let style = self.small.clone().with_max_width(panels[2].w - 32.0);
        let p = self.fonts.layout(para, &style);
        s.text(
            &p,
            Point::new(panels[2].x + 16.0, panels[2].y + 16.0),
            Color::hex(0xa0a8b8),
        );
    }

    /// The part that moves: knob values, meters, an animated curve.
    fn draw_moving(&mut self, s: &mut Scene, t: f32) {
        for i in 0..KNOBS {
            let c = self.knob_center(i);
            let v = (0.5 + 0.5 * (t * 0.7 + i as f32).sin()).clamp(0.0, 1.0);
            let start = 135f32.to_radians();
            let sweep = 270f32.to_radians() * v;
            let mut arc = Path::new();
            arc.arc(c, 38.0, 38.0, start, sweep);
            s.stroke_path(
                &arc,
                &Stroke::width(5.0).with_cap(Cap::Round),
                Color::hex(0xff9f1c),
            );
            let (sn, cs) = (start + sweep).sin_cos();
            s.stroke_line(
                Point::new(c.x + cs * 12.0, c.y + sn * 12.0),
                Point::new(c.x + cs * 32.0, c.y + sn * 32.0),
                &Stroke::width(3.0).with_cap(Cap::Round),
                Color::WHITE,
            );
            let value = self
                .fonts
                .layout(&format!("{:.1} %", v * 100.0), &self.small);
            s.text_line(
                &value,
                Point::new(c.x, c.y + 84.0),
                Align::Center,
                Color::hex(0xe8ecf4),
            );
        }
        // two meters
        for m in 0..2 {
            let level = (0.5 + 0.45 * (t * 3.1 + m as f32 * 1.3).sin()).clamp(0.0, 1.0);
            let r = Rect::new(self.w - 60.0 + m as f32 * 22.0, 120.0, 14.0, 300.0);
            s.fill_rect(r, Color::hex(0x1b1e25));
            let fill = Rect::new(r.x, r.bottom() - r.h * level, r.w, r.h * level);
            s.fill_rect(
                fill,
                Paint::Linear {
                    start: Point::new(0.0, r.bottom()),
                    end: Point::new(0.0, r.y),
                    stops: Stops::new(&[
                        (0.0, Color::hex(0x2ec4b6)),
                        (0.7, Color::hex(0xffd166)),
                        (1.0, Color::hex(0xef476f)),
                    ]),
                },
            );
        }
        // an animated response curve in the display
        let d = Rect::new(652.0, 72.0, self.w - 668.0, (self.h - 104.0) / 2.0);
        let pts: Vec<Point> = (0..=96)
            .map(|k| {
                let x = k as f32 / 96.0;
                Point::new(
                    d.x + 8.0 + x * (d.w - 16.0),
                    d.y + d.h * 0.5 + (x * 9.0 + t * 2.0).sin() * d.h * 0.3 * (1.0 - x * 0.5),
                )
            })
            .collect();
        s.stroke_polyline(&pts, &Stroke::width(2.0), Color::hex(0x4f9dff));
    }
}

fn logo_pixels(n: u32) -> Vec<u8> {
    let mut px = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            px.extend_from_slice(&[(x * 255 / n) as u8, (y * 255 / n) as u8, 180, 255]);
        }
    }
    px
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args
        .get(1)
        .map(String::as_str)
        .unwrap_or("cpu-full")
        .to_string();
    let w: f32 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(1200.0);
    let h: f32 = args.get(3).and_then(|a| a.parse().ok()).unwrap_or(700.0);
    let scale: f32 = args.get(4).and_then(|a| a.parse().ok()).unwrap_or(1.5);
    let frames: u32 = args.get(5).and_then(|a| a.parse().ok()).unwrap_or(120);
    let size = ((w * scale).round() as u32, (h * scale).round() as u32);
    println!(
        "mode {mode}, {w}x{h} logical at {scale}x = {}x{} pixels, {frames} frames",
        size.0, size.1
    );
    report("start");

    let mut fonts = Fonts::new();
    let chain = fonts.query(&FontQuery {
        language: Some("ja"),
        ..Default::default()
    });
    let mut ui = Ui {
        fonts,
        title: TextStyle::new(chain.clone(), 22.0),
        label: TextStyle::new(chain.clone(), 15.0),
        small: TextStyle::new(chain, 12.0),
        logo: None,
        w,
        h,
    };
    let logo = logo_pixels(512);
    report("fonts loaded");

    match mode.as_str() {
        "cpu-full" | "cpu-bake" => run_cpu(&mut ui, &logo, size, scale, frames, mode == "cpu-bake"),
        "gpu-full" | "gpu-bake" => run_gpu(&mut ui, &logo, size, scale, frames, mode == "gpu-bake"),
        other => eprintln!("unknown mode {other}"),
    }
}

#[cfg(feature = "cpu")]
fn run_cpu(ui: &mut Ui, logo: &[u8], size: (u32, u32), scale: f32, frames: u32, bake: bool) {
    let mut cpu = CpuRenderer::new();
    ui.logo = Some(cpu.images().insert(logo, 512, 512));
    let mut out = vec![0u8; size.0 as usize * size.1 as usize * 4];
    let opts = RenderOptions::new(size)
        .with_scale(scale)
        .with_clear(Color::hex(0x1b1c20));
    let mut scene = Scene::new();
    let started = std::time::Instant::now();
    if bake {
        bake_cpu(ui, &mut cpu, &mut scene, &mut out, &opts, frames);
    } else {
        for f in 0..frames {
            scene.clear();
            let only = std::env::var("BENCH_ONLY").unwrap_or_default();
            if only != "moving" {
                ui.draw_still(&mut scene);
            }
            if only != "still" {
                ui.draw_moving(&mut scene, f as f32 / 60.0);
            }
            let format = if std::env::var("BENCH_FORMAT").as_deref() == Ok("rgba") {
                PixelFormat::Rgba8
            } else {
                PixelFormat::Bgra8Premultiplied
            };
            cpu.render_into(&scene, &opts, &mut out, format).unwrap();
            if f == 0 {
                report("first frame");
            }
        }
    }
    let per = started.elapsed() / frames.max(1);
    report("after frames");
    println!("time per frame {per:?}");
    std::hint::black_box(&out);
}

#[cfg(feature = "cpu")]
fn bake_cpu(
    ui: &mut Ui,
    cpu: &mut CpuRenderer,
    moving: &mut Scene,
    out: &mut [u8],
    opts: &RenderOptions,
    frames: u32,
) {
    // the still part is recorded once (an editor records it again when it changes)
    let mut still = Scene::new();
    ui.draw_still(&mut still);
    let mut bake = Bake::new();
    let mut redrawn = 0u64;
    for f in 0..frames {
        moving.clear();
        ui.draw_moving(moving, f as f32 / 60.0);
        cpu.render_baked(
            &mut bake,
            &still,
            1,
            moving,
            opts,
            out,
            PixelFormat::Bgra8Premultiplied,
        )
        .unwrap();
        if f == 0 {
            report("first frame");
            // the caches the full first frame filled are mostly the still part's
            cpu.trim();
        } else {
            redrawn += bake.stats().still_pixels;
        }
    }
    let px = opts.size_px.0 as u64 * opts.size_px.1 as u64;
    println!(
        "still part drawn again per frame: {:.1}% of the picture",
        100.0 * redrawn as f64 / (frames.max(2) - 1) as f64 / px as f64
    );
}

#[cfg(not(feature = "cpu"))]
fn run_cpu(_: &mut Ui, _: &[u8], _: (u32, u32), _: f32, _: u32, _: bool) {
    eprintln!("build with --features cpu");
}

fn run_gpu(ui: &mut Ui, logo: &[u8], size: (u32, u32), scale: f32, frames: u32, bake: bool) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        eprintln!("no GPU adapter");
        return;
    };
    println!("adapter: {:?}", adapter.get_info().name);
    report("instance + adapter");
    let hint = std::env::var("BENCH_HINT").unwrap_or_default();
    let memory_hints = match hint.as_str() {
        "memory" => wgpu::MemoryHints::MemoryUsage,
        "" | "performance" => wgpu::MemoryHints::Performance,
        mb => {
            // `<min>-<max>` MB blocks
            let (lo, hi) = mb.split_once('-').unwrap_or((mb, mb));
            let mb = |v: &str| v.parse::<u64>().unwrap() << 20;
            wgpu::MemoryHints::Manual {
                suballocated_device_memory_block_size: mb(lo)..mb(hi),
            }
        }
    };
    println!("memory hints: {memory_hints:?}");
    let mut required_limits = wgpu::Limits::default();
    if let Ok(n) = std::env::var("BENCH_BINDINGS") {
        required_limits.max_non_sampler_bindings = n.parse().unwrap();
    }
    println!(
        "max_non_sampler_bindings {}",
        required_limits.max_non_sampler_bindings
    );
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        memory_hints,
        required_limits,
        ..Default::default()
    }))
    .unwrap();
    report("device");
    let format = wgpu::TextureFormat::Bgra8Unorm;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench-target"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut renderer = Renderer::new(&device, format);
    report("renderer");
    ui.logo = Some(renderer.images().insert(logo, 512, 512));
    let opts = RenderOptions::new(size)
        .with_scale(scale)
        .with_clear(Color::hex(0x1b1c20));
    let mut scene = Scene::new();
    let started = std::time::Instant::now();
    for f in 0..frames {
        scene.clear();
        if bake {
            gpu_bake_frame(ui, &mut scene);
        } else {
            ui.draw_still(&mut scene);
        }
        ui.draw_moving(&mut scene, f as f32 / 60.0);
        let mut encoder = device.create_command_encoder(&Default::default());
        renderer.render(&device, &queue, &mut encoder, &view, &scene, opts);
        queue.submit([encoder.finish()]);
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        if f == 0 {
            report("first frame");
        }
    }
    let per = started.elapsed() / frames.max(1);
    report("after frames");
    println!("time per frame {per:?}");
}

fn gpu_bake_frame(ui: &mut Ui, scene: &mut Scene) {
    let (w, h) = (ui.w, ui.h);
    scene.layer(LayerId(u32::MAX), (w, h), 1, |s| ui.draw_still(s));
}

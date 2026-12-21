//! `CpuRenderer::render_baked`: a still part drawn once, a moving part drawn over it. Every
//! frame must be the picture a full drawing of both gives, while drawing far less.
mod common;
use common::*;
use fng::*;

const SIZE: (u32, u32) = (320, 200);

/// Panels, a shadow, a gradient, an image, an opacity group, a clip and text-like shapes.
fn still(img: ImageId) -> Scene {
    let mut s = Scene::new();
    s.fill_rect(
        Rect::new(0.0, 0.0, 160.0, 100.0),
        Paint::Linear {
            start: Point::new(0.0, 0.0),
            end: Point::new(0.0, 100.0),
            stops: Stops::two(BG, Color::hex(0x101216)),
        },
    );
    s.shadow(
        Rect::new(10.0, 10.0, 90.0, 60.0),
        8.0,
        ShadowStyle {
            blur: 12.0,
            offset: Point::new(0.0, 3.0),
            color: Color::BLACK.with_alpha(0.6),
        },
    );
    s.fill_round_rect(Rect::new(10.0, 10.0, 90.0, 60.0), 8.0, Color::hex(0x3d4455));
    s.stroke_round_rect(
        Rect::new(10.0, 10.0, 90.0, 60.0),
        8.0,
        &Stroke::width(1.0),
        Color::hex(0x5a6378),
    );
    s.image(img, Rect::new(110.0, 10.0, 40.0, 40.0));
    s.push_opacity(0.6);
    s.fill_circle(Point::new(130.0, 75.0), 18.0, BLUE);
    s.pop_opacity();
    s.push_clip_round_rect(Rect::new(15.0, 75.0, 80.0, 20.0), 6.0);
    s.fill_rect(
        Rect::new(0.0, 70.0, 160.0, 30.0),
        Paint::Radial {
            center: Point::new(40.0, 85.0),
            radius: 50.0,
            stops: Stops::two(ACCENT, RED),
        },
    );
    s.pop_clip();
    s
}

/// A knob arc, a meter and a moving dot at time `t`.
fn moving(t: f32) -> Scene {
    let mut s = Scene::new();
    let c = Point::new(55.0, 40.0);
    let mut arc = Path::new();
    arc.arc(c, 20.0, 20.0, 2.3, 4.7 * (0.5 + 0.5 * (t * 1.7).sin()));
    s.stroke_path(&arc, &Stroke::width(3.0).with_cap(Cap::Round), ACCENT);
    let level = 0.5 + 0.45 * (t * 2.3).sin();
    s.fill_rect(
        Rect::new(150.0, 90.0 - 80.0 * level, 6.0, 80.0 * level),
        Color::hex(0x2ec4b6).with_alpha(0.8),
    );
    s.fill_circle(
        Point::new(20.0 + (t * 37.0) % 120.0, 60.0 + 20.0 * (t * 3.0).sin()),
        5.0,
        FG.with_alpha(0.7),
    );
    s
}

fn full(
    cpu: &mut CpuRenderer,
    still: &Scene,
    moving: &Scene,
    opts: &RenderOptions,
    format: PixelFormat,
) -> Vec<u8> {
    let mut both = Scene::new();
    both.draw_scene(still);
    both.draw_scene(moving);
    let mut out = vec![0u8; (SIZE.0 * SIZE.1 * 4) as usize];
    cpu.render_into(&both, opts, &mut out, format).unwrap();
    out
}

fn renderer() -> (CpuRenderer, ImageId) {
    let mut cpu = CpuRenderer::new();
    let (px, w, h) = test_image();
    let img = cpu.images().insert(&px, w, h);
    (cpu, img)
}

#[test]
fn every_baked_frame_is_the_full_picture() {
    for format in [PixelFormat::Bgra8Premultiplied, PixelFormat::Rgba8] {
        let (mut cpu, img) = renderer();
        let (mut reference, _) = renderer();
        let opts = RenderOptions::new(SIZE)
            .with_scale(2.0)
            .with_clear(Color::hex(0x1b1c20));
        let still = still(img);
        let mut bake = Bake::new();
        let mut out = vec![0u8; (SIZE.0 * SIZE.1 * 4) as usize];
        for f in 0..30 {
            let t = f as f32 * 0.21;
            let m = moving(t);
            cpu.render_baked(&mut bake, &still, 1, &m, &opts, &mut out, format)
                .unwrap();
            if f == 3 {
                // what a caller does after the first frames: the still part's caches are dropped
                cpu.trim();
            }
            let stats = bake.stats();
            assert_eq!(
                stats.full,
                f == 0,
                "frame {f}: only the first frame is drawn in full"
            );
            // the same frame drawn in full, in the same 8-bit storage: exactly equal
            let mut fresh = vec![0u8; out.len()];
            reference
                .render_baked(&mut Bake::new(), &still, 1, &m, &opts, &mut fresh, format)
                .unwrap();
            let bad = out.iter().zip(&fresh).filter(|(a, b)| a != b).count();
            assert_eq!(
                bad, 0,
                "{format:?} frame {f}: {bad} bytes differ from the frame drawn in full"
            );
            // and the picture `render_into` gives: equal for the window format; for straight
            // RGBA (drawn in floats there) within the rounding of 8-bit storage
            let want = full(&mut reference, &still, &m, &opts, format);
            let worst = out
                .iter()
                .zip(&want)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            let allowed = if format == PixelFormat::Rgba8 { 3 } else { 0 };
            assert!(
                worst <= allowed,
                "{format:?} frame {f}: a byte differs by {worst} from the full picture"
            );
            if f > 0 {
                assert!(
                    stats.still_pixels < (SIZE.0 * SIZE.1) as u64 / 3,
                    "frame {f}: the still part was drawn again over {} pixels",
                    stats.still_pixels
                );
            }
        }
    }
}

#[test]
fn a_new_still_version_or_buffer_draws_in_full() {
    let (mut cpu, img) = renderer();
    let opts = RenderOptions::new(SIZE).with_clear(Color::hex(0x1b1c20));
    let still = still(img);
    let mut bake = Bake::new();
    let mut out = vec![0u8; (SIZE.0 * SIZE.1 * 4) as usize];
    let m = moving(0.0);
    cpu.render_baked(
        &mut bake,
        &still,
        1,
        &m,
        &opts,
        &mut out,
        PixelFormat::Bgra8Premultiplied,
    )
    .unwrap();
    cpu.render_baked(
        &mut bake,
        &still,
        1,
        &m,
        &opts,
        &mut out,
        PixelFormat::Bgra8Premultiplied,
    )
    .unwrap();
    assert!(!bake.stats().full);
    cpu.render_baked(
        &mut bake,
        &still,
        2,
        &m,
        &opts,
        &mut out,
        PixelFormat::Bgra8Premultiplied,
    )
    .unwrap();
    assert!(
        bake.stats().full,
        "a new version draws the still part again"
    );
    let mut other = vec![0u8; out.len()];
    cpu.render_baked(
        &mut bake,
        &still,
        2,
        &m,
        &opts,
        &mut other,
        PixelFormat::Bgra8Premultiplied,
    )
    .unwrap();
    assert!(
        bake.stats().full,
        "another buffer does not hold the last frame"
    );
    assert_eq!(out, other);
    bake.invalidate();
    cpu.render_baked(
        &mut bake,
        &still,
        2,
        &m,
        &opts,
        &mut other,
        PixelFormat::Bgra8Premultiplied,
    )
    .unwrap();
    assert!(bake.stats().full, "invalidate draws in full");
}

#[test]
fn a_still_backdrop_blur_draws_in_full_every_frame() {
    let (mut cpu, img) = renderer();
    let opts = RenderOptions::new(SIZE).with_clear(Color::hex(0x1b1c20));
    let mut still = still(img);
    still.backdrop_blur(Rect::new(20.0, 20.0, 60.0, 40.0), 6.0, 8.0);
    let mut bake = Bake::new();
    let mut out = vec![0u8; (SIZE.0 * SIZE.1 * 4) as usize];
    for f in 0..3 {
        cpu.render_baked(
            &mut bake,
            &still,
            1,
            &moving(f as f32),
            &opts,
            &mut out,
            PixelFormat::Bgra8Premultiplied,
        )
        .unwrap();
        assert!(bake.stats().full);
    }
}

#[test]
fn an_unchanged_moving_part_redraws_only_where_it_was() {
    let (mut cpu, img) = renderer();
    let opts = RenderOptions::new(SIZE).with_clear(Color::hex(0x1b1c20));
    let still = still(img);
    let mut bake = Bake::new();
    let mut out = vec![0u8; (SIZE.0 * SIZE.1 * 4) as usize];
    let mut m = Scene::new();
    m.fill_rect(Rect::new(100.0, 100.0, 10.0, 10.0), ACCENT);
    for _ in 0..3 {
        cpu.render_baked(
            &mut bake,
            &still,
            1,
            &m,
            &opts,
            &mut out,
            PixelFormat::Bgra8Premultiplied,
        )
        .unwrap();
    }
    let s = bake.stats();
    assert_eq!(
        (s.still_rects, s.still_pixels, s.moving_rects),
        (1, 100, 1),
        "{s:?}"
    );
}

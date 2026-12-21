//! Glyph coverage masks. Glyphs are rasterized by the same exact-area rasterizer as paths.

use crate::font::FontData;
use crate::geom::{Affine, IRect, Point};
use crate::path::{FillRule, Flat, Path};
use crate::raster::{Mask, Rasterizer};

/// Number of sub-pixel positions along x.
pub(crate) const SUBPIXEL_STEPS: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct GlyphKey {
    pub font: u64,
    pub glyph: u16,
    /// Size in 1/16 pixel.
    pub size: u32,
    pub sub: u8,
}

pub(crate) fn quantize_size(px: f32) -> u32 {
    (px * 16.0).round().max(1.0) as u32
}

/// Integer device position and sub-pixel step of a glyph origin. x is quantized to 1/4 pixel,
/// y is snapped to the pixel grid (baselines stay sharp).
pub(crate) fn place(pos: Point) -> (i32, i32, u8) {
    let mut ix = pos.x.floor();
    let mut q = ((pos.x - ix) * SUBPIXEL_STEPS as f32).round() as i32;
    if q >= SUBPIXEL_STEPS {
        q = 0;
        ix += 1.0;
    }
    (ix as i32, pos.y.round() as i32, q as u8)
}

/// Rasterize one glyph; the mask position is relative to the glyph origin.
pub(crate) fn rasterize(
    font: &FontData,
    face: &ttf_parser::Face<'_>,
    key: &GlyphKey,
    rast: &mut Rasterizer,
    path: &mut Path,
    flat: &mut Flat,
) -> Mask {
    path.clear();
    let size = key.size as f32 / 16.0;
    if !font.outline(face, key.glyph, size, path) {
        return Mask::default();
    }
    let dx = key.sub as f32 / SUBPIXEL_STEPS as f32;
    path.flatten(&Affine::translate(dx, 0.0), 0.1, flat);
    let mut mask = rast.fill(
        flat,
        FillRule::NonZero,
        IRect::new(-4096, -4096, 4096, 4096),
    );
    darken(&mut mask.data, size);
    mask
}

/// How much small text is darkened (0: not at all), by its size in device pixels: fully up to
/// 11 px, fading out by 26 px.
pub(crate) fn darkening(size_px: f32) -> f32 {
    ((26.0 - size_px) / 15.0).clamp(0.0, 1.0)
}

/// Stem darkening for small text. Glyphs are rasterized without hinting, so at small sizes their
/// stems are spread over two pixels at partial coverage and read thin and grey, worst for light
/// text on a dark ground (blending is not gamma corrected). Like macOS and FreeType, small sizes
/// are made a little heavier: partial coverage is raised (`c^(1/(1 + 0.6 d))`, `d` from
/// [`darkening`]); full and empty pixels stay as they are, so shapes keep their outline.
pub(crate) fn darken(data: &mut [u8], size_px: f32) {
    let d = darkening(size_px);
    if d <= 0.0 {
        return;
    }
    let exp = 1.0 / (1.0 + 0.6 * d);
    let mut lut = [0u8; 256];
    for (i, v) in lut.iter_mut().enumerate() {
        *v = ((i as f32 / 255.0).powf(exp) * 255.0).round() as u8;
    }
    for c in data.iter_mut() {
        *c = lut[*c as usize];
    }
}

#[cfg(test)]
mod darken_tests {
    use super::*;

    #[test]
    fn small_text_is_darkened_and_large_text_is_not() {
        let mut small = vec![0u8, 64, 128, 255];
        darken(&mut small, 11.0);
        assert_eq!(small[0], 0);
        assert_eq!(small[3], 255);
        assert!(small[1] > 64 + 30 && small[2] > 128 + 20, "{small:?}");
        let mut large = vec![0u8, 64, 128, 255];
        darken(&mut large, 30.0);
        assert_eq!(large, [0, 64, 128, 255]);
        assert!(darkening(18.0) > 0.0 && darkening(18.0) < 1.0);
    }
}

/// Outline of a glyph at `size` placed with origin `pos` in local coordinates (for glyphs drawn
/// as plain paths, e.g. under rotation).
pub(crate) fn outline_at(
    font: &FontData,
    face: &ttf_parser::Face<'_>,
    glyph: u16,
    size: f32,
    pos: Point,
    path: &mut Path,
) -> bool {
    let mut tmp = Path::new();
    if !font.outline(face, glyph, size, &mut tmp) {
        return false;
    }
    path.verbs.extend_from_slice(&tmp.verbs);
    path.pts
        .extend(tmp.pts.iter().map(|p| Point::new(p.x + pos.x, p.y + pos.y)));
    true
}

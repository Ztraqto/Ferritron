//! Vector paths: building and flattening into polylines.

use crate::geom::{Affine, Point, Rect};

/// One path command; the points it uses are stored separately (see [`Path`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    /// 1 point.
    Move,
    /// 1 point.
    Line,
    /// 2 points (control, end).
    Quad,
    /// 3 points (control, control, end).
    Cubic,
    /// 0 points.
    Close,
}

impl Verb {
    pub fn point_count(self) -> usize {
        match self {
            Verb::Move | Verb::Line => 1,
            Verb::Quad => 2,
            Verb::Cubic => 3,
            Verb::Close => 0,
        }
    }
}

/// A vector path made of lines, quadratic and cubic Beziers (arcs become cubics).
#[derive(Clone, Debug, Default)]
pub struct Path {
    pub(crate) verbs: Vec<Verb>,
    pub(crate) pts: Vec<Point>,
}

/// Fill rule for paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

const KAPPA: f32 = 0.552_284_75;

impl Path {
    pub fn new() -> Path {
        Path::default()
    }
    /// Remove all commands, keeping the allocation.
    pub fn clear(&mut self) {
        self.verbs.clear();
        self.pts.clear();
    }
    pub fn is_empty(&self) -> bool {
        self.verbs.is_empty()
    }
    pub fn verbs(&self) -> &[Verb] {
        &self.verbs
    }
    pub fn points(&self) -> &[Point] {
        &self.pts
    }
    pub fn move_to(&mut self, p: Point) -> &mut Self {
        self.verbs.push(Verb::Move);
        self.pts.push(p);
        self
    }
    pub fn line_to(&mut self, p: Point) -> &mut Self {
        if self.verbs.is_empty() {
            return self.move_to(p);
        }
        self.verbs.push(Verb::Line);
        self.pts.push(p);
        self
    }
    pub fn quad_to(&mut self, c: Point, p: Point) -> &mut Self {
        if self.verbs.is_empty() {
            self.move_to(c);
        }
        self.verbs.push(Verb::Quad);
        self.pts.push(c);
        self.pts.push(p);
        self
    }
    pub fn cubic_to(&mut self, c1: Point, c2: Point, p: Point) -> &mut Self {
        if self.verbs.is_empty() {
            self.move_to(c1);
        }
        self.verbs.push(Verb::Cubic);
        self.pts.push(c1);
        self.pts.push(c2);
        self.pts.push(p);
        self
    }
    pub fn close(&mut self) -> &mut Self {
        if !self.verbs.is_empty() && *self.verbs.last().unwrap() != Verb::Close {
            self.verbs.push(Verb::Close);
        }
        self
    }

    /// Append an elliptical arc starting at angle `start` (radians, 0 = +x, clockwise on screen)
    /// and sweeping by `sweep` radians. Continues from the current point with a line when the
    /// path is not empty (use `move_to` first to start a new sub-path).
    pub fn arc(&mut self, center: Point, rx: f32, ry: f32, start: f32, sweep: f32) -> &mut Self {
        let n = ((sweep.abs() / (std::f32::consts::FRAC_PI_2)).ceil() as usize).max(1);
        let step = sweep / n as f32;
        let k = 4.0 / 3.0 * (step / 4.0).tan();
        let pt = |a: f32| Point::new(center.x + rx * a.cos(), center.y + ry * a.sin());
        let d = |a: f32| Point::new(-rx * a.sin(), ry * a.cos());
        let first = pt(start);
        if self.verbs.is_empty() || *self.verbs.last().unwrap() == Verb::Close {
            self.move_to(first);
        } else {
            self.line_to(first);
        }
        let mut a0 = start;
        for _ in 0..n {
            let a1 = a0 + step;
            let p0 = pt(a0);
            let p1 = pt(a1);
            let d0 = d(a0);
            let d1 = d(a1);
            self.cubic_to(p0 + d0 * k, p1 - d1 * k, p1);
            a0 = a1;
        }
        self
    }

    pub fn rect(&mut self, r: Rect) -> &mut Self {
        self.move_to(Point::new(r.x, r.y));
        self.line_to(Point::new(r.right(), r.y));
        self.line_to(Point::new(r.right(), r.bottom()));
        self.line_to(Point::new(r.x, r.bottom()));
        self.close()
    }

    pub fn round_rect(&mut self, r: Rect, radius: f32) -> &mut Self {
        let rad = radius.max(0.0).min(r.w * 0.5).min(r.h * 0.5);
        if rad <= 0.0 {
            return self.rect(r);
        }
        let k = rad * KAPPA;
        let (l, t, rt, b) = (r.x, r.y, r.right(), r.bottom());
        self.move_to(Point::new(l + rad, t));
        self.line_to(Point::new(rt - rad, t));
        self.cubic_to(
            Point::new(rt - rad + k, t),
            Point::new(rt, t + rad - k),
            Point::new(rt, t + rad),
        );
        self.line_to(Point::new(rt, b - rad));
        self.cubic_to(
            Point::new(rt, b - rad + k),
            Point::new(rt - rad + k, b),
            Point::new(rt - rad, b),
        );
        self.line_to(Point::new(l + rad, b));
        self.cubic_to(
            Point::new(l + rad - k, b),
            Point::new(l, b - rad + k),
            Point::new(l, b - rad),
        );
        self.line_to(Point::new(l, t + rad));
        self.cubic_to(
            Point::new(l, t + rad - k),
            Point::new(l + rad - k, t),
            Point::new(l + rad, t),
        );
        self.close()
    }

    pub fn ellipse(&mut self, c: Point, rx: f32, ry: f32) -> &mut Self {
        let (kx, ky) = (rx * KAPPA, ry * KAPPA);
        self.move_to(Point::new(c.x + rx, c.y));
        self.cubic_to(
            Point::new(c.x + rx, c.y + ky),
            Point::new(c.x + kx, c.y + ry),
            Point::new(c.x, c.y + ry),
        );
        self.cubic_to(
            Point::new(c.x - kx, c.y + ry),
            Point::new(c.x - rx, c.y + ky),
            Point::new(c.x - rx, c.y),
        );
        self.cubic_to(
            Point::new(c.x - rx, c.y - ky),
            Point::new(c.x - kx, c.y - ry),
            Point::new(c.x, c.y - ry),
        );
        self.cubic_to(
            Point::new(c.x + kx, c.y - ry),
            Point::new(c.x + rx, c.y - ky),
            Point::new(c.x + rx, c.y),
        );
        self.close()
    }

    pub fn circle(&mut self, c: Point, r: f32) -> &mut Self {
        self.ellipse(c, r, r)
    }

    /// Append another path.
    /// A smooth curve through every point, left to right as given: a Catmull-Rom spline, added
    /// as cubic Béziers (the segment p1 -> p2 gets the control points `p1 + (p2 - p0) / 6` and
    /// `p2 - (p3 - p1) / 6`; the ends repeat their point). Corners of a polyline disappear. It
    /// can swing a little past sharp steps; for data with steps use
    /// [`monotone_through`](Self::monotone_through).
    pub fn smooth_through(points: &[Point]) -> Path {
        let mut p = Path::new();
        let n = points.len();
        if n == 0 {
            return p;
        }
        p.move_to(points[0]);
        for i in 0..n.saturating_sub(1) {
            let (p0, p1, p2, p3) = (
                points[i.saturating_sub(1)],
                points[i],
                points[i + 1],
                points[(i + 2).min(n - 1)],
            );
            let c1 = Point::new(p1.x + (p2.x - p0.x) / 6.0, p1.y + (p2.y - p0.y) / 6.0);
            let c2 = Point::new(p2.x - (p3.x - p1.x) / 6.0, p2.y - (p3.y - p1.y) / 6.0);
            p.cubic_to(c1, c2, p2);
        }
        p
    }

    /// A smooth curve through every point that never swings past them (Fritsch-Carlson
    /// monotone cubic interpolation of y over x): between two points it stays between their
    /// heights, so a step or a peak is not drawn higher or lower than it is. The points must go
    /// left to right (x increasing). For filter notches, waveforms, meters over time.
    pub fn monotone_through(points: &[Point]) -> Path {
        let mut p = Path::new();
        let n = points.len();
        if n == 0 {
            return p;
        }
        p.move_to(points[0]);
        if n == 1 {
            return p;
        }
        // secant slopes, then tangents limited so no segment overshoots
        let slope = |i: usize| {
            let dx = points[i + 1].x - points[i].x;
            if dx.abs() < 1e-12 {
                0.0
            } else {
                (points[i + 1].y - points[i].y) / dx
            }
        };
        let tangent = |i: usize| -> f32 {
            if i == 0 {
                return slope(0);
            }
            if i == n - 1 {
                return slope(n - 2);
            }
            let (a, b) = (slope(i - 1), slope(i));
            if a * b <= 0.0 {
                return 0.0;
            }
            // weighted harmonic mean (Fritsch-Butland), which keeps the curve monotone
            let (h0, h1) = (points[i].x - points[i - 1].x, points[i + 1].x - points[i].x);
            let (w1, w2) = (2.0 * h1 + h0, h1 + 2.0 * h0);
            (w1 + w2) / (w1 / a + w2 / b)
        };
        let mut m0 = tangent(0);
        for i in 0..n - 1 {
            let m1 = tangent(i + 1);
            let (a, b) = (points[i], points[i + 1]);
            let h = b.x - a.x;
            // the ends' one-sided tangents can still overshoot: limit them to 3 x the secant
            let s = slope(i);
            let lim = |m: f32| {
                if s == 0.0 {
                    0.0
                } else if m / s > 3.0 {
                    3.0 * s
                } else if m / s < 0.0 {
                    0.0
                } else {
                    m
                }
            };
            let (t0, t1) = (lim(m0), lim(m1));
            p.cubic_to(
                Point::new(a.x + h / 3.0, a.y + t0 * h / 3.0),
                Point::new(b.x - h / 3.0, b.y - t1 * h / 3.0),
                b,
            );
            m0 = m1;
        }
        p
    }

    /// This open curve closed down (or up) to the horizontal line `baseline`: a shape to fill
    /// the area under a curve.
    pub fn closed_to(&self, baseline: f32) -> Path {
        let mut p = self.clone();
        if let (Some(first), Some(last)) = (self.pts.first(), self.pts.last()) {
            p.line_to(Point::new(last.x, baseline))
                .line_to(Point::new(first.x, baseline))
                .close();
        }
        p
    }

    pub fn extend(&mut self, other: &Path) -> &mut Self {
        self.verbs.extend_from_slice(&other.verbs);
        self.pts.extend_from_slice(&other.pts);
        self
    }

    /// Bounding box of all control points (a conservative bound for the curve).
    pub fn bounds(&self) -> Rect {
        points_bounds(&self.pts)
    }

    /// A transformed copy.
    pub fn transformed(&self, xf: &Affine) -> Path {
        Path {
            verbs: self.verbs.clone(),
            pts: self.pts.iter().map(|p| xf.apply(*p)).collect(),
        }
    }

    /// Flatten into polylines after applying `xf`, within `tolerance` (in the output units).
    pub fn flatten(&self, xf: &Affine, tolerance: f32, out: &mut Flat) {
        flatten_raw(&self.verbs, &self.pts, xf, tolerance, out);
    }
}

pub(crate) fn points_bounds(pts: &[Point]) -> Rect {
    if pts.is_empty() {
        return Rect::default();
    }
    let (mut l, mut t, mut r, mut b) = (pts[0].x, pts[0].y, pts[0].x, pts[0].y);
    for p in &pts[1..] {
        l = l.min(p.x);
        r = r.max(p.x);
        t = t.min(p.y);
        b = b.max(p.y);
    }
    Rect::from_ltrb(l, t, r, b)
}

/// One flattened sub-path: a range of [`Flat::pts`].
#[derive(Clone, Copy, Debug)]
pub struct SubPath {
    pub start: u32,
    pub end: u32,
    pub closed: bool,
}

/// A path flattened into polylines.
#[derive(Clone, Debug, Default)]
pub struct Flat {
    pub pts: Vec<Point>,
    pub subs: Vec<SubPath>,
}

impl Flat {
    pub fn new() -> Flat {
        Flat::default()
    }
    pub fn clear(&mut self) {
        self.pts.clear();
        self.subs.clear();
    }
    pub fn sub_points(&self, s: &SubPath) -> &[Point] {
        &self.pts[s.start as usize..s.end as usize]
    }
    pub fn bounds(&self) -> Rect {
        points_bounds(&self.pts)
    }
    pub(crate) fn begin(&mut self, p: Point) {
        self.finish_sub(false);
        self.pts.push(p);
    }
    pub(crate) fn push(&mut self, p: Point) {
        self.pts.push(p);
    }
    /// Close the sub-path in progress, if any.
    pub(crate) fn finish_sub(&mut self, closed: bool) {
        let start = self.subs.last().map_or(0, |s| s.end);
        let end = self.pts.len() as u32;
        if end > start {
            self.subs.push(SubPath { start, end, closed });
        }
    }
}

pub(crate) fn flatten_raw(verbs: &[Verb], pts: &[Point], xf: &Affine, tol: f32, out: &mut Flat) {
    out.clear();
    let tol = tol.max(1e-4);
    let mut i = 0usize;
    let mut cur = Point::ZERO;
    let mut start = Point::ZERO;
    let mut open = false;
    for v in verbs {
        match v {
            Verb::Move => {
                let p = xf.apply(pts[i]);
                i += 1;
                if open {
                    out.finish_sub(false);
                }
                out.begin(p);
                open = true;
                cur = p;
                start = p;
            }
            Verb::Line => {
                let p = xf.apply(pts[i]);
                i += 1;
                if !open {
                    out.begin(cur);
                    open = true;
                }
                out.push(p);
                cur = p;
            }
            Verb::Quad => {
                let c = xf.apply(pts[i]);
                let p = xf.apply(pts[i + 1]);
                i += 2;
                if !open {
                    out.begin(cur);
                    open = true;
                }
                let dd = (cur - c * 2.0 + p).length();
                let n = ((dd / (4.0 * tol)).sqrt().ceil() as usize).clamp(1, 500);
                for k in 1..=n {
                    let t = k as f32 / n as f32;
                    let a = cur.lerp(c, t);
                    let b = c.lerp(p, t);
                    out.push(a.lerp(b, t));
                }
                cur = p;
            }
            Verb::Cubic => {
                let c1 = xf.apply(pts[i]);
                let c2 = xf.apply(pts[i + 1]);
                let p = xf.apply(pts[i + 2]);
                i += 3;
                if !open {
                    out.begin(cur);
                    open = true;
                }
                let dd = (cur - c1 * 2.0 + c2)
                    .length()
                    .max((c1 - c2 * 2.0 + p).length());
                let n = ((0.75 * dd / tol).sqrt().ceil() as usize).clamp(1, 500);
                for k in 1..=n {
                    let t = k as f32 / n as f32;
                    let mt = 1.0 - t;
                    let x = mt * mt * mt * cur.x
                        + 3.0 * mt * mt * t * c1.x
                        + 3.0 * mt * t * t * c2.x
                        + t * t * t * p.x;
                    let y = mt * mt * mt * cur.y
                        + 3.0 * mt * mt * t * c1.y
                        + 3.0 * mt * t * t * c2.y
                        + t * t * t * p.y;
                    out.push(Point::new(x, y));
                }
                cur = p;
            }
            Verb::Close => {
                if open {
                    out.finish_sub(true);
                    open = false;
                    cur = start;
                }
            }
        }
    }
    if open {
        out.finish_sub(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_flattens_to_four_points() {
        let mut p = Path::new();
        p.rect(Rect::new(1.0, 2.0, 10.0, 5.0));
        let mut f = Flat::new();
        p.flatten(&Affine::IDENTITY, 0.25, &mut f);
        assert_eq!(f.subs.len(), 1);
        assert_eq!(f.subs[0].end - f.subs[0].start, 4);
        assert!(f.subs[0].closed);
    }

    #[test]
    fn circle_stays_within_tolerance() {
        let mut p = Path::new();
        p.circle(Point::new(50.0, 50.0), 40.0);
        let mut f = Flat::new();
        p.flatten(&Affine::IDENTITY, 0.25, &mut f);
        for q in &f.pts {
            let d = ((q.x - 50.0).powi(2) + (q.y - 50.0).powi(2)).sqrt();
            assert!(
                (d - 40.0).abs() < 0.3,
                "vertex off the circle by {}",
                (d - 40.0).abs()
            );
        }
        // chords may sag, but never more than the tolerance.
        for w in f.pts.windows(2) {
            let m = w[0].lerp(w[1], 0.5);
            let d = ((m.x - 50.0).powi(2) + (m.y - 50.0).powi(2)).sqrt();
            assert!(40.0 - d < 0.3);
        }
    }

    #[test]
    fn arc_ends_at_the_expected_point() {
        let mut p = Path::new();
        p.arc(Point::new(0.0, 0.0), 10.0, 10.0, 0.0, std::f32::consts::PI);
        let e = *p.points().last().unwrap();
        assert!((e.x + 10.0).abs() < 1e-3 && e.y.abs() < 1e-3);
    }

    /// Samples the flattened curve and returns its points.
    fn flat_points(p: &Path) -> Vec<Point> {
        let mut f = Flat::new();
        p.flatten(&Affine::IDENTITY, 0.05, &mut f);
        f.pts.clone()
    }

    #[test]
    fn smooth_through_passes_every_point() {
        let pts = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 5.0),
            Point::new(20.0, -3.0),
            Point::new(30.0, 2.0),
        ];
        let p = Path::smooth_through(&pts);
        // one move and a cubic per segment, ending on each point
        assert_eq!(p.verbs().len(), 4);
        for q in &pts[1..] {
            assert!(
                p.points()
                    .iter()
                    .any(|r| (r.x - q.x).abs() < 1e-6 && (r.y - q.y).abs() < 1e-6)
            );
        }
        assert!(Path::smooth_through(&[]).is_empty());
    }

    #[test]
    fn monotone_through_never_overshoots_a_step() {
        // flat, a sharp step, flat: Catmull-Rom swings past it, the monotone curve must not
        let pts: Vec<Point> = (0..12)
            .map(|i| Point::new(i as f32 * 10.0, if i < 6 { 0.0 } else { 100.0 }))
            .collect();
        let mono = flat_points(&Path::monotone_through(&pts));
        assert!(
            mono.iter().all(|q| q.y >= -1e-3 && q.y <= 100.0 + 1e-3),
            "monotone curve left [0, 100]"
        );
        let cr = flat_points(&Path::smooth_through(&pts));
        assert!(
            cr.iter().any(|q| q.y < -1.0 || q.y > 101.0),
            "Catmull-Rom should overshoot here"
        );
        // a peak stays at its height
        let peak = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 50.0),
            Point::new(20.0, 0.0),
        ];
        let m = flat_points(&Path::monotone_through(&peak));
        assert!(m.iter().all(|q| q.y <= 50.0 + 1e-3));
    }

    #[test]
    fn closed_to_makes_a_fillable_shape() {
        let curve = Path::monotone_through(&[
            Point::new(0.0, 10.0),
            Point::new(10.0, 4.0),
            Point::new(20.0, 8.0),
        ]);
        let shape = curve.closed_to(20.0);
        assert_eq!(*shape.verbs().last().unwrap(), Verb::Close);
        let b = shape.bounds();
        assert!((b.bottom() - 20.0).abs() < 1e-6 && b.x == 0.0 && (b.right() - 20.0).abs() < 1e-6);
    }
}

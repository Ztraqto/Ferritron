//! (2.2) Magnetic docking of external windows ([`Ui::open_window`](crate::Ui::open_window)):
//! pure geometry, in physical screen pixels, with no system calls, so it is tested on its own.
//!
//! * A window being moved snaps to the edges of the other windows (outside to outside, and edge
//!   lines in line with each other) and to the inner edges of the screen's work area, when it
//!   comes within the threshold of one.
//! * Windows whose edges touch form a group. The group's leader is the editor window when it is
//!   in the group, otherwise the window opened first. Dragging the leader moves the whole group;
//!   dragging another member moves it alone: it stays held where it is docked while the pull is
//!   within the threshold, and leaves the group once pulled farther.
//! * When the editor window moves (the host's window was moved), the windows of its group follow.

/// A rectangle on the screen in physical pixels: left, top, right, bottom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Rect {
    pub fn new(left: f64, top: f64, right: f64, bottom: f64) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// From the `[left, top, right, bottom]` of [`Ui::screen_rect`](crate::Ui::screen_rect).
    pub fn from_array(r: [f64; 4]) -> Rect {
        Rect::new(r[0], r[1], r[2], r[3])
    }

    pub fn to_array(self) -> [f64; 4] {
        [self.left, self.top, self.right, self.bottom]
    }

    pub fn width(&self) -> f64 {
        self.right - self.left
    }

    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }

    /// The same rectangle moved by `dx`, `dy`.
    pub fn offset(self, dx: f64, dy: f64) -> Rect {
        Rect::new(
            self.left + dx,
            self.top + dy,
            self.right + dx,
            self.bottom + dy,
        )
    }
}

/// Edges closer than this (physical pixels) touch: rounding of window positions on scaled
/// screens leaves up to a pixel between windows that were snapped together.
const TOUCH: f64 = 1.0;

/// The docking threshold in physical pixels for a threshold of `logical` pixels on a screen at
/// `scale` physical pixels per logical pixel.
pub fn threshold_px(logical: f64, scale: f64) -> f64 {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    logical.max(0.0) * scale
}

/// Whether the ranges `a0..a1` and `b0..b1` overlap or come within `gap` of each other.
fn near(a0: f64, a1: f64, b0: f64, b1: f64, gap: f64) -> bool {
    a0 <= b1 + gap && b0 <= a1 + gap
}

/// Whether the ranges overlap by more than the touch tolerance (a shared corner is not enough).
fn overlap(a0: f64, a1: f64, b0: f64, b1: f64) -> bool {
    a0.max(b0) < a1.min(b1) - TOUCH
}

/// Whether `a` and `b` are docked: an edge of one lies on an edge of the other, along a common
/// stretch.
pub fn touching(a: Rect, b: Rect) -> bool {
    let side = ((a.right - b.left).abs() <= TOUCH || (a.left - b.right).abs() <= TOUCH)
        && overlap(a.top, a.bottom, b.top, b.bottom);
    let stacked = ((a.bottom - b.top).abs() <= TOUCH || (a.top - b.bottom).abs() <= TOUCH)
        && overlap(a.left, a.right, b.left, b.right);
    side || stacked
}

/// The windows docked to window `start`, directly or through others (`start` included), in
/// index order.
pub fn group(rects: &[Rect], start: usize) -> Vec<usize> {
    let mut seen = vec![false; rects.len()];
    let mut stack = vec![start];
    if let Some(s) = seen.get_mut(start) {
        *s = true;
    }
    while let Some(i) = stack.pop() {
        for (j, &rect) in rects.iter().enumerate() {
            if !seen[j] && touching(rects[i], rect) {
                seen[j] = true;
                stack.push(j);
            }
        }
    }
    (0..rects.len()).filter(|&i| seen[i]).collect()
}

/// The smallest move (within `threshold`) that brings one of `edges` onto one of `lines`.
fn nearest(edges: &[f64], lines: impl Iterator<Item = f64> + Clone, threshold: f64) -> f64 {
    let mut best: Option<f64> = None;
    for &edge in edges {
        for line in lines.clone() {
            let d = line - edge;
            if d.abs() <= threshold && best.is_none_or(|b| d.abs() < b.abs()) {
                best = Some(d);
            }
        }
    }
    best.unwrap_or(0.0)
}

/// How far to move `moving` so that it snaps: to the edges of `windows` near it (the edge lines
/// of a window whose other side is within the threshold) and to the inner edges of `areas`
/// (screen work areas). Each axis snaps on its own; 0 where nothing is within `threshold`.
pub fn snap(moving: Rect, windows: &[Rect], areas: &[Rect], threshold: f64) -> (f64, f64) {
    if threshold <= 0.0 {
        return (0.0, 0.0);
    }
    let m = moving;
    let beside = windows
        .iter()
        .filter(|w| near(m.top, m.bottom, w.top, w.bottom, threshold));
    let above = windows
        .iter()
        .filter(|w| near(m.left, m.right, w.left, w.right, threshold));
    let x_lines = beside
        .flat_map(|w| [w.left, w.right])
        .chain(areas.iter().flat_map(|a| [a.left, a.right]));
    let y_lines = above
        .flat_map(|w| [w.top, w.bottom])
        .chain(areas.iter().flat_map(|a| [a.top, a.bottom]));
    (
        nearest(&[m.left, m.right], x_lines, threshold),
        nearest(&[m.top, m.bottom], y_lines, threshold),
    )
}

/// The windows that follow the editor window when it moves from `old_editor`: those of its group
/// among `windows` (indices into `windows`).
pub fn followers(old_editor: Rect, windows: &[Rect]) -> Vec<usize> {
    let mut all = Vec::with_capacity(windows.len() + 1);
    all.push(old_editor);
    all.extend_from_slice(windows);
    group(&all, 0)
        .into_iter()
        .filter(|&i| i != 0)
        .map(|i| i - 1)
        .collect()
}

/// What may be snapped to while a window is dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapTo {
    /// The threshold in physical pixels ([`threshold_px`]).
    pub threshold: f64,
    pub windows: bool,
    pub editor: bool,
    pub screen: bool,
}

/// A drag of one window, from the places of every window when it started.
#[derive(Clone, Debug)]
pub struct Drag {
    start: Vec<Rect>,
    /// The index of the editor window in `start`, if it takes part.
    editor: Option<usize>,
    dragged: usize,
    /// The windows that move with the drag (the dragged one included).
    carried: Vec<usize>,
}

impl Drag {
    /// Starts a drag of window `dragged`. `start` holds every window that takes part in docking,
    /// in the order they were opened, with the editor window (if any, at index `editor`) first.
    /// The dragged window carries its group along when it is the group's leader.
    pub fn begin(start: Vec<Rect>, editor: Option<usize>, dragged: usize) -> Drag {
        let members = group(&start, dragged);
        let leader = match editor.filter(|e| members.contains(e)) {
            Some(e) => e,
            None => members.first().copied().unwrap_or(dragged),
        };
        let carried = if leader == dragged {
            members.into_iter().filter(|&i| Some(i) != editor).collect()
        } else {
            vec![dragged]
        };
        Drag {
            start,
            editor,
            dragged,
            carried,
        }
    }

    /// Whether the drag moves more windows than the dragged one.
    #[cfg(test)]
    pub fn carries_group(&self) -> bool {
        self.carried.len() > 1
    }

    /// Where the windows go when the dragged one is moved by `dx`, `dy` from its start (the
    /// pointer's move): the carried windows, each with its new place, after the dragged one
    /// snapped. `areas` are the work areas of the screens.
    pub fn moved(&self, dx: f64, dy: f64, to: SnapTo, areas: &[Rect]) -> Vec<(usize, Rect)> {
        let Some(&from) = self.start.get(self.dragged) else {
            return Vec::new();
        };
        let candidate = from.offset(dx, dy);
        let targets: Vec<Rect> = (0..self.start.len())
            .filter(|i| !self.carried.contains(i))
            .filter(|&i| {
                if Some(i) == self.editor {
                    to.editor
                } else {
                    to.windows
                }
            })
            .map(|i| self.start[i])
            .collect();
        let areas = if to.screen { areas } else { &[] };
        let (sx, sy) = snap(candidate, &targets, areas, to.threshold);
        self.carried
            .iter()
            .map(|&i| (i, self.start[i].offset(dx + sx, dy + sy)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: f64, top: f64, w: f64, h: f64) -> Rect {
        Rect::new(left, top, left + w, top + h)
    }

    const ALL: SnapTo = SnapTo {
        threshold: 10.0,
        windows: true,
        editor: true,
        screen: true,
    };

    #[test]
    fn a_window_near_another_snaps_outside_to_outside() {
        let other = r(0.0, 0.0, 100.0, 100.0);
        // 6 px right of the other window's right edge, overlapping vertically.
        assert_eq!(
            snap(r(106.0, 20.0, 50.0, 50.0), &[other], &[], 10.0),
            (-6.0, 0.0)
        );
        // Below it, 4 px apart: snaps up, and its left edge lines up (3 px).
        assert_eq!(
            snap(r(3.0, 104.0, 50.0, 50.0), &[other], &[], 10.0),
            (-3.0, -4.0)
        );
    }

    #[test]
    fn nothing_snaps_beyond_the_threshold_or_far_along_the_other_axis() {
        let other = r(0.0, 0.0, 100.0, 100.0);
        assert_eq!(
            snap(r(111.0, 20.0, 50.0, 50.0), &[other], &[], 10.0),
            (0.0, 0.0)
        );
        // In line horizontally but far below: the vertical edges are no target.
        assert_eq!(
            snap(r(104.0, 500.0, 50.0, 50.0), &[other], &[], 10.0),
            (0.0, 0.0)
        );
        assert_eq!(
            snap(r(104.0, 20.0, 50.0, 50.0), &[other], &[], 0.0),
            (0.0, 0.0)
        );
    }

    #[test]
    fn the_work_area_edges_snap_from_inside() {
        let area = r(0.0, 0.0, 1920.0, 1040.0);
        assert_eq!(
            snap(r(7.0, 500.0, 200.0, 100.0), &[], &[area], 10.0),
            (-7.0, 0.0)
        );
        assert_eq!(
            snap(r(1715.0, 935.0, 200.0, 100.0), &[], &[area], 10.0),
            (5.0, 5.0)
        );
    }

    #[test]
    fn the_nearest_line_wins() {
        let a = r(0.0, 0.0, 100.0, 100.0);
        let b = r(0.0, 0.0, 108.0, 100.0);
        // Right edge of `b` (108) is 2 px away, right edge of `a` (100) 6 px.
        assert_eq!(snap(r(106.0, 0.0, 50.0, 50.0), &[a, b], &[], 10.0).0, 2.0);
    }

    #[test]
    fn the_threshold_follows_the_screen_scale() {
        assert_eq!(threshold_px(10.0, 1.5), 15.0);
        assert_eq!(threshold_px(10.0, 2.0), 20.0);
        assert_eq!(threshold_px(10.0, 0.0), 10.0);
        assert_eq!(threshold_px(-3.0, 1.0), 0.0);
        // A pull of 14 physical pixels at 150 % is within a 10-point threshold.
        let other = r(0.0, 0.0, 100.0, 100.0);
        let t = threshold_px(10.0, 1.5);
        assert_eq!(snap(r(114.0, 0.0, 50.0, 50.0), &[other], &[], t).0, -14.0);
    }

    #[test]
    fn touching_windows_form_groups_through_each_other() {
        let rects = [
            r(0.0, 0.0, 100.0, 100.0),   // 0
            r(100.0, 0.0, 50.0, 100.0),  // 1, right of 0
            r(100.0, 100.0, 50.0, 50.0), // 2, below 1
            r(400.0, 0.0, 50.0, 50.0),   // 3, alone
            r(100.0, 150.5, 50.0, 50.0), // 4, below 2 (half a pixel of rounding)
        ];
        assert_eq!(group(&rects, 0), vec![0, 1, 2, 4]);
        assert_eq!(group(&rects, 3), vec![3]);
        // Corners alone do not dock.
        assert!(!touching(
            r(0.0, 0.0, 10.0, 10.0),
            r(10.0, 10.0, 10.0, 10.0)
        ));
    }

    #[test]
    fn dragging_the_leader_moves_its_group() {
        let start = vec![
            r(0.0, 0.0, 100.0, 100.0),   // 0: opened first: the leader
            r(100.0, 0.0, 50.0, 100.0),  // 1
            r(500.0, 500.0, 50.0, 50.0), // 2: elsewhere
        ];
        let drag = Drag::begin(start, None, 0);
        assert!(drag.carries_group());
        let moved = drag.moved(30.0, 40.0, ALL, &[]);
        assert_eq!(
            moved,
            vec![
                (0, r(30.0, 40.0, 100.0, 100.0)),
                (1, r(130.0, 40.0, 50.0, 100.0))
            ]
        );
    }

    #[test]
    fn a_member_stays_held_within_the_threshold_and_detaches_beyond() {
        let start = vec![r(0.0, 0.0, 100.0, 100.0), r(100.0, 0.0, 50.0, 100.0)];
        let drag = Drag::begin(start, None, 1);
        assert!(!drag.carries_group());
        // Pulled 8 px away: still docked (snaps back).
        assert_eq!(
            drag.moved(8.0, 0.0, ALL, &[]),
            vec![(1, r(100.0, 0.0, 50.0, 100.0))]
        );
        // Pulled 25 px away: detached, follows the pointer.
        let after = drag.moved(25.0, 0.0, ALL, &[]);
        assert_eq!(after, vec![(1, r(125.0, 0.0, 50.0, 100.0))]);
        assert!(!touching(after[0].1, r(0.0, 0.0, 100.0, 100.0)));
    }

    #[test]
    fn the_editor_leads_its_group_and_is_never_carried() {
        // 0: the editor; 1 docked to it; 2 docked to 1.
        let start = vec![
            r(0.0, 0.0, 300.0, 200.0),
            r(300.0, 0.0, 100.0, 100.0),
            r(300.0, 100.0, 100.0, 100.0),
        ];
        let drag = Drag::begin(start.clone(), Some(0), 2);
        assert!(!drag.carries_group(), "only the editor leads its group");
        let moved = drag.moved(5.0, 0.0, ALL, &[]);
        assert_eq!(moved, vec![(2, start[2])], "held at the editor's group");
        // Without the editor as a target nor other windows, nothing holds it.
        let free = SnapTo {
            editor: false,
            windows: false,
            ..ALL
        };
        assert_eq!(
            drag.moved(5.0, 0.0, free, &[]),
            vec![(2, start[2].offset(5.0, 0.0))]
        );
    }

    #[test]
    fn the_editor_moving_takes_its_group_along() {
        let editor = r(0.0, 0.0, 300.0, 200.0);
        let windows = [
            r(300.0, 0.0, 100.0, 100.0),   // docked to the editor
            r(300.0, 100.0, 100.0, 100.0), // docked to the first
            r(800.0, 0.0, 100.0, 100.0),   // alone
        ];
        assert_eq!(followers(editor, &windows), vec![0, 1]);
    }

    #[test]
    fn a_group_dragged_snaps_to_the_screen_edge() {
        let area = r(0.0, 0.0, 1000.0, 800.0);
        let start = vec![r(100.0, 100.0, 100.0, 100.0), r(200.0, 100.0, 100.0, 100.0)];
        let drag = Drag::begin(start, None, 0);
        // Moved to 6 px from the left edge: snaps onto it, and the other follows.
        let moved = drag.moved(-94.0, 0.0, ALL, &[area]);
        assert_eq!(
            moved,
            vec![
                (0, r(0.0, 100.0, 100.0, 100.0)),
                (1, r(100.0, 100.0, 100.0, 100.0))
            ]
        );
        let no_screen = SnapTo {
            screen: false,
            ..ALL
        };
        assert_eq!(drag.moved(-94.0, 0.0, no_screen, &[area])[0].1.left, 6.0);
    }
}

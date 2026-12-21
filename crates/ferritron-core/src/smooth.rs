//! Parameter smoothing (`smooth = ...` in the project file).
//!
//! The host's value is the *target*. What `FloatParam::value()` returns for a
//! smoothed parameter is the value at the start of the piece being processed;
//! the framework advances it after every piece. The audio thread owns the
//! state; everything is allocated in `activate`.

use crate::ParamSet;
use std::cell::UnsafeCell;
use std::sync::atomic::Ordering;

/// How a parameter is smoothed (generated from the project file).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Smoothing {
    pub seconds: f64,
    /// 0 linear, 1 log (ratio), 2 exp (one pole).
    pub kind: u8,
}

#[derive(Clone, Copy, Default)]
struct Slot {
    /// The parameter's index.
    index: u32,
    kind: u8,
    /// The kind of the ramp in progress (a log ramp falls back to linear near zero).
    mode: u8,
    time_samples: f64,
    /// exp: the per-sample pole, `1 - exp(-1 / (t * fs))`.
    pole: f64,
    current: f64,
    target: f64,
    /// linear: added per sample; log: multiplied per sample.
    step: f64,
    remaining: u32,
    settled: bool,
    /// The value last published (`SmoothedFloatParam::value`).
    published: f64,
}

/// No slot: the parameter is not smoothed.
const NONE: u16 = u16::MAX;

#[derive(Default)]
struct State {
    /// One slot per smoothed parameter (PM-4: only these).
    slots: Vec<Slot>,
    /// The slot of each parameter, `NONE` for the others; empty when nothing is smoothed.
    slot_of: Vec<u16>,
    /// Any smoothed parameter still moving.
    active: bool,
    /// The parameter epoch at the last `begin`: unchanged and nothing moving, `begin` has nothing to do.
    epoch: Option<u64>,
}

pub(crate) struct SmoothBank(UnsafeCell<State>);

// SAFETY: the audio thread owns it; `prepare` runs while it is not processing.
unsafe impl Sync for SmoothBank {}
unsafe impl Send for SmoothBank {}

fn publish<P: ParamSet>(params: &P, slot: &mut Slot) {
    slot.published = slot.current;
    if let Some(shown) = params.shown(slot.index as usize) {
        shown.store(slot.current.to_bits(), Ordering::Relaxed);
    }
}

impl SmoothBank {
    pub(crate) fn new() -> Self {
        Self(UnsafeCell::new(State::default()))
    }

    /// Heap bytes held (one slot per smoothed parameter, and the map to them).
    pub(crate) fn heap_bytes(&self) -> usize {
        self.st().slots.capacity() * size_of::<Slot>()
            + self.st().slot_of.capacity() * size_of::<u16>()
    }

    fn st(&self) -> &mut State {
        // SAFETY: see above.
        unsafe { &mut *self.0.get() }
    }

    /// Whether any parameter is still moving (pieces are then not joined).
    pub(crate) fn active(&self) -> bool {
        self.st().active
    }

    fn slot(&self, index: usize) -> Option<&Slot> {
        let st = self.st();
        let s = *st.slot_of.get(index)?;
        if s == NONE {
            None
        } else {
            st.slots.get(usize::from(s))
        }
    }

    /// Allocates the state; every parameter starts at its target.
    pub(crate) fn prepare<P: ParamSet>(&self, params: &P, sample_rate: f64) {
        let n = P::infos().len();
        let st = self.st();
        st.epoch = None;
        st.active = false;
        st.slots = (0..n)
            .filter_map(|i| {
                let s = P::smoothing(i)?;
                let t = (s.seconds * sample_rate).max(1.0);
                let v = params.cell(i).get();
                Some(Slot {
                    index: i as u32,
                    kind: s.kind,
                    time_samples: t,
                    pole: 1.0 - (-1.0 / t).exp(),
                    current: v,
                    target: v,
                    settled: true,
                    ..Slot::default()
                })
            })
            .collect();
        st.slot_of = if st.slots.is_empty() {
            Vec::new()
        } else {
            vec![NONE; n]
        };
        for (k, slot) in st.slots.iter_mut().enumerate() {
            st.slot_of[slot.index as usize] = k as u16;
            publish(params, slot);
        }
    }

    /// Jumps to the targets (preset load, `reset`): no ramp.
    pub(crate) fn snap<P: ParamSet>(&self, params: &P) {
        let st = self.st();
        st.epoch = None;
        for slot in &mut st.slots {
            let v = params.cell(slot.index as usize).get();
            slot.current = v;
            slot.target = v;
            slot.remaining = 0;
            slot.settled = true;
            publish(params, slot);
        }
        st.active = false;
    }

    /// Before a piece: starts ramps towards changed targets and publishes the current values
    /// for `SmoothedFloatParam::value()`. Sets the bit of each parameter whose published value
    /// moved in `moved`; returns whether one did.
    pub(crate) fn begin<P: ParamSet>(&self, params: &P, moved: &mut [u64]) -> bool {
        let st = self.st();
        let epoch = params.changes().epoch();
        // No target changed and nothing moves: every published value is already right.
        if st.slots.is_empty() || (!st.active && st.epoch == Some(epoch)) {
            return false;
        }
        let mut active = false;
        let mut any = false;
        for slot in &mut st.slots {
            let i = slot.index as usize;
            let target = params.cell(i).get();
            if target != slot.target {
                slot.target = target;
                slot.settled = false;
                slot.remaining = slot.time_samples.ceil() as u32;
                let n = f64::from(slot.remaining);
                slot.mode = if slot.kind == 1 && !(slot.current > 0.0 && target > 0.0) {
                    0
                } else {
                    slot.kind
                };
                slot.step = if slot.mode == 1 {
                    (target / slot.current).powf(1.0 / n)
                } else {
                    (target - slot.current) / n
                };
            }
            if slot.current.to_bits() != slot.published.to_bits() {
                publish(params, slot);
                if let Some(w) = moved.get_mut(i / 64) {
                    *w |= 1 << (i % 64);
                }
                any = true;
            }
            active |= !slot.settled;
        }
        st.active = active;
        st.epoch = Some(epoch);
        any
    }

    /// After a piece of `n` samples: moves every ramp on.
    pub(crate) fn advance(&self, n: u32) {
        let st = self.st();
        if !st.active {
            return;
        }
        for slot in &mut st.slots {
            if slot.settled {
                continue;
            }
            match slot.mode {
                2 => {
                    slot.current = slot.target
                        + (slot.current - slot.target) * (1.0 - slot.pole).powi(n as i32);
                    if (slot.current - slot.target).abs() <= 1e-9 * slot.target.abs().max(1.0) {
                        slot.current = slot.target;
                        slot.settled = true;
                    }
                }
                _ => {
                    if slot.remaining <= n {
                        slot.current = slot.target;
                        slot.remaining = 0;
                        slot.settled = true;
                    } else {
                        slot.remaining -= n;
                        slot.current = if slot.mode == 1 {
                            slot.current * slot.step.powi(n as i32)
                        } else {
                            slot.current + slot.step * f64::from(n)
                        };
                    }
                }
            }
        }
    }

    pub(crate) fn is_smoothing(&self, index: usize) -> bool {
        self.slot(index).is_some_and(|s| !s.settled)
    }

    /// Per-sample values of the piece into `out`; false (and a constant
    /// fill) when the parameter is not moving.
    pub(crate) fn ramp(&self, index: usize, plain_now: f64, out: &mut [f32]) -> bool {
        let Some(slot) = self.slot(index).filter(|s| !s.settled) else {
            out.fill(plain_now as f32);
            return false;
        };
        let (mut v, mut left) = (slot.current, slot.remaining);
        for o in out.iter_mut() {
            *o = v as f32;
            match slot.mode {
                2 => v = slot.target + (v - slot.target) * (1.0 - slot.pole),
                _ if left <= 1 => {
                    v = slot.target;
                    left = 0;
                }
                1 => {
                    v *= slot.step;
                    left -= 1;
                }
                _ => {
                    v += slot.step;
                    left -= 1;
                }
            }
        }
        true
    }

    /// Start value and per-sample increment of a moving linear ramp.
    pub(crate) fn ramp_linear(&self, index: usize) -> Option<(f32, f32)> {
        let slot = self.slot(index).filter(|s| !s.settled && s.kind == 0)?;
        Some((slot.current as f32, slot.step as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ParamCell, ParamChanges, ParamInfo, ParamKind, ParamScale, SmoothedFloatParam};
    use std::sync::OnceLock;
    use std::sync::atomic::AtomicU64;

    struct Three([SmoothedFloatParam; 3], ParamChanges);

    impl Default for Three {
        fn default() -> Self {
            Self(
                [const { SmoothedFloatParam::new(1.0) }; 3],
                ParamChanges::new(3),
            )
        }
    }

    fn infos() -> &'static [ParamInfo] {
        static INFOS: OnceLock<Vec<ParamInfo>> = OnceLock::new();
        INFOS.get_or_init(|| {
            (0..3)
                .map(|i| ParamInfo {
                    id: i,
                    key: "p",
                    name: "P",
                    unit: "",
                    kind: ParamKind::Float {
                        min: 1.0,
                        max: 1000.0,
                    },
                    default: 1.0,
                    scale: ParamScale::Linear,
                    text: None,
                })
                .collect()
        })
    }

    impl ParamSet for Three {
        fn infos() -> &'static [ParamInfo] {
            infos()
        }
        fn cell(&self, index: usize) -> &ParamCell {
            self.0[index].cell()
        }
        fn changes(&self) -> &ParamChanges {
            &self.1
        }
        fn shown(&self, index: usize) -> Option<&AtomicU64> {
            Some(self.0[index].shown())
        }
        fn index_of(id: u32) -> Option<usize> {
            (id < 3).then_some(id as usize)
        }
        fn smoothing(index: usize) -> Option<Smoothing> {
            Some(Smoothing {
                seconds: 0.01,
                kind: index as u8,
            })
        }
    }

    fn shown(p: &Three, i: usize) -> f64 {
        f64::from(p.0[i].value())
    }

    #[test]
    fn every_kind_arrives_without_overshoot_and_snap_jumps() {
        let params = Three::default();
        let bank = SmoothBank::new();
        let mut moved = [0u64];
        bank.prepare(&params, 48_000.0); // 10 ms = 480 samples
        for i in 0..3 {
            params.set_value(i, 100.0);
        }
        let mut last = [1.0f64; 3];
        for _ in 0..150 {
            bank.begin(&params, &mut moved);
            for (i, l) in last.iter_mut().enumerate() {
                let v = shown(&params, i);
                assert!(
                    v >= *l - 1e-4 && v <= 100.0 + 1e-4,
                    "kind {i}: {v} overshoots or turns back"
                );
                *l = v;
            }
            bank.advance(32);
        }
        // 4800 samples (10 time constants) later every kind is at its target.
        bank.begin(&params, &mut moved);
        for i in 0..3 {
            assert!(
                (shown(&params, i) - 100.0).abs() < 1e-3 * 100.0,
                "kind {i} ended at {}",
                shown(&params, i)
            );
        }
        // Linear arrives exactly at its time; at half way it is half way.
        for i in 0..3 {
            params.set_value(i, 1.0);
        }
        bank.begin(&params, &mut moved);
        bank.advance(240);
        moved = [0];
        assert!(bank.begin(&params, &mut moved), "the values moved");
        assert_eq!(moved[0], 0b111);
        assert!(
            (shown(&params, 0) - 50.5).abs() < 0.2,
            "linear half way: {}",
            shown(&params, 0)
        );
        // Log is half way in the ratio, exp has covered more than half the distance.
        assert!(
            (shown(&params, 1) - 10.0).abs() < 0.2,
            "log half way: {}",
            shown(&params, 1)
        );
        bank.snap(&params);
        assert!(!bank.active());
        assert!((0..3).all(|i| shown(&params, i) == 1.0));
        // Settled and no new target: nothing to do, nothing moved.
        moved = [0];
        assert!(!bank.begin(&params, &mut moved));
        assert_eq!(moved[0], 0);
    }
}

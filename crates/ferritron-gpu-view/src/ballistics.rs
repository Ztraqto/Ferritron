//! Ballistics: a displayed value that follows its target fast when it rises and slowly when it
//! falls, at the same speed whatever the display's refresh rate.
//!
//! The coefficients are given for one frame at 30 Hz ("how much of the distance is covered in a
//! thirtieth of a second") and converted to the frame's real length: `1 - (1 - a)^(dt * 30)`. A
//! 60 Hz and a 144 Hz display then move the same way, the faster one in finer steps. Use it with
//! [`Ui::frame_dt`](crate::Ui::frame_dt) for spectra, meters and any value an editor smooths.

/// Rise and fall coefficients, per frame at 30 Hz (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ballistics {
    pub up: f32,
    pub down: f32,
}

impl Ballistics {
    pub const fn new(up: f32, down: f32) -> Self {
        Ballistics { up, down }
    }

    /// Fast up, slow down: an analyzer (Immerith FE's spectrum).
    pub const ANALYZER: Ballistics = Ballistics::new(0.55, 0.13);

    /// The share of the distance covered in `dt` seconds by a 30 Hz coefficient `a`.
    #[inline]
    pub fn reach(a: f32, dt: f32) -> f32 {
        if dt <= 0.0 {
            return 0.0;
        }
        1.0 - (1.0 - a.clamp(0.0, 1.0)).powf((dt * 30.0).min(30.0))
    }

    /// Moves `current` toward `target` for `dt` seconds.
    #[inline]
    pub fn step(&self, current: &mut f32, target: f32, dt: f32) {
        let a = if target > *current {
            self.up
        } else {
            self.down
        };
        *current += (target - *current) * Self::reach(a, dt);
    }

    /// [`step`](Self::step) for each value (the shorter length of the two).
    pub fn step_all(&self, current: &mut [f32], target: &[f32], dt: f32) {
        let up = Self::reach(self.up, dt);
        let down = Self::reach(self.down, dt);
        for (c, t) in current.iter_mut().zip(target) {
            *c += (t - *c) * if *t > *c { up } else { down };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speed_does_not_depend_on_the_frame_rate() {
        let b = Ballistics::ANALYZER;
        let run = |hz: f32| {
            let mut v = 0.0;
            for _ in 0..(hz / 10.0) as usize {
                b.step(&mut v, 1.0, 1.0 / hz);
            }
            v
        };
        // a tenth of a second at 30, 60 and 150 Hz ends at the same place
        let (a, c, d) = (run(30.0), run(60.0), run(150.0));
        assert!((a - c).abs() < 1e-4 && (a - d).abs() < 1e-3, "{a} {c} {d}");
    }

    #[test]
    fn up_is_faster_than_down_and_dt_zero_does_nothing() {
        let b = Ballistics::ANALYZER;
        let (mut up, mut down) = (0.0, 1.0);
        b.step(&mut up, 1.0, 1.0 / 30.0);
        b.step(&mut down, 0.0, 1.0 / 30.0);
        assert!((up - 0.55).abs() < 1e-6 && (down - 0.87).abs() < 1e-6);
        let mut v = 0.3;
        b.step(&mut v, 1.0, 0.0);
        assert_eq!(v, 0.3);
        let mut all = [0.0, 1.0];
        b.step_all(&mut all, &[1.0, 0.0], 1.0 / 30.0);
        assert!((all[0] - 0.55).abs() < 1e-6 && (all[1] - 0.87).abs() < 1e-6);
    }
}

//! (2.2) Ear Safety: the output of every instance is cut when it gets dangerously loud.
//!
//! After the plugin ran, its output is measured as the short-term loudness of ITU-R BS.1770 /
//! EBU R128 (K-weighted, every channel at weight 1, over the last 3 seconds, updated every
//! 10 ms). When it goes over [`LIMIT_LUFS`] (0 LUFS), or the plugin writes a sample that is not a
//! finite number, the output fades to silence within [`FADE_SECONDS`] and stays silent until the
//! user resumes it ([`InstanceHandle::resume_ear_safety`](crate::InstanceHandle::resume_ear_safety)).
//! The history is cleared on resume, so an instance that is still too loud is cut again only after
//! it was too loud again.
//!
//! Off by default: a plugin turns it on for its users once it shows them that the output was cut
//! and a way to resume it (2.2.0 Alpha 7, owner: no plugin or menu has that yet, and a cut that
//! cannot be resumed leaves the plugin silent until the host loads it again). The user's choice is
//! kept per plugin in its [`settings`](crate::settings) (key [`SETTING`]) and applies to every
//! instance of the plugin in the process
//! ([`InstanceHandle::set_ear_safety`](crate::InstanceHandle::set_ear_safety)).
//!
//! What it cannot know: how loud the sound is at the ear. That depends on the system volume, the
//! interface, the amplifier and the headphones or speakers (and ASIO bypasses Windows' mixer), so
//! the measure is the digital level the plugin sends, against a fixed limit no music reaches.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::audio::MAX_CHANNELS;

/// The short-term loudness above which the output is cut.
pub const LIMIT_LUFS: f64 = 0.0;
/// How fast the output fades out when it is cut (and back in when resumed).
pub const FADE_SECONDS: f64 = 0.005;
/// The key of the user's choice in the plugin's settings (`true` / `false`).
pub const SETTING: &str = "ferritron.ear_safety";

/// The window of the short-term loudness and its steps.
const WINDOW_SECONDS: f64 = 3.0;
const STEP_SECONDS: f64 = 0.01;
const STEPS: usize = (WINDOW_SECONDS / STEP_SECONDS) as usize;

/// What the instance's handles and the audio thread share.
pub(crate) struct Flags {
    /// The check runs (the user's choice).
    pub(crate) on: AtomicBool,
    /// The output is cut.
    pub(crate) tripped: AtomicBool,
    /// The user resumed: the audio thread clears the history and fades back in.
    pub(crate) resume: AtomicBool,
}

impl Flags {
    pub(crate) fn new(on: bool) -> Flags {
        Flags {
            on: AtomicBool::new(on),
            tripped: AtomicBool::new(false),
            resume: AtomicBool::new(false),
        }
    }
}

/// Whether Ear Safety is on by default (see the module: off until plugins can show a cut).
pub const DEFAULT_ON: bool = false;

/// Whether Ear Safety is on for `plugin_id` (the user's choice, [`DEFAULT_ON`] without one).
pub fn enabled_for(plugin_id: &str) -> bool {
    crate::settings::settings_for(plugin_id)
        .get(SETTING)
        .and_then(|v| v.as_bool())
        .unwrap_or(DEFAULT_ON)
}

/// A biquad's coefficients (a0 = 1).
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
}

impl Biquad {
    #[inline]
    fn run(&self, z: &mut [f64; 2], x: f64) -> f64 {
        // Transposed direct form II.
        let y = self.b[0] * x + z[0];
        z[0] = self.b[1] * x - self.a[0] * y + z[1];
        z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The K-weighting of BS.1770 at `rate`: the high shelf (the head) and the high pass (RLB),
/// from their analog prototypes (the same at 48 kHz as the standard's table).
fn k_weighting(rate: f64) -> [Biquad; 2] {
    use std::f64::consts::PI;
    let shelf = {
        let (f0, gain_db, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
        let k = (PI * f0 / rate).tan();
        let vh = 10f64.powf(gain_db / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        Biquad {
            b: [
                (vh + vb * k / q + k * k) / a0,
                2.0 * (k * k - vh) / a0,
                (vh - vb * k / q + k * k) / a0,
            ],
            a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        }
    };
    let high_pass = {
        let (f0, q) = (38.13547087602444, 0.5003270373238773);
        let k = (PI * f0 / rate).tan();
        let a0 = 1.0 + k / q + k * k;
        Biquad {
            b: [1.0, -2.0, 1.0],
            a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        }
    };
    [shelf, high_pass]
}

/// The audio thread's part: the filters, the window and the gain. Fixed size, never allocates.
pub(crate) struct Meter {
    filters: [Biquad; 2],
    state: [[[f64; 2]; 2]; MAX_CHANNELS],
    /// Samples per step, the samples of the step so far and their weighted energy.
    step_len: usize,
    in_step: usize,
    step_energy: f64,
    /// The energy of each step of the window (a ring) and their sum.
    steps: [f64; STEPS],
    at: usize,
    sum: f64,
    /// The output gain (1 open, 0 cut) and how much it moves per sample.
    gain: f64,
    fade: f64,
}

impl Default for Meter {
    fn default() -> Self {
        let mut m = Meter {
            filters: [Biquad::default(); 2],
            state: [[[0.0; 2]; 2]; MAX_CHANNELS],
            step_len: 1,
            in_step: 0,
            step_energy: 0.0,
            steps: [0.0; STEPS],
            at: 0,
            sum: 0.0,
            gain: 1.0,
            fade: 1.0,
        };
        m.prepare(48_000.0);
        m
    }
}

impl Meter {
    /// For a new sample rate (`activate`): the filters, an empty window; the gain as it was.
    pub(crate) fn prepare(&mut self, rate: f64) {
        let rate = if rate.is_finite() && rate >= 1000.0 {
            rate
        } else {
            48_000.0
        };
        self.filters = k_weighting(rate);
        self.step_len = ((rate * STEP_SECONDS).round() as usize).max(1);
        self.fade = 1.0 / (FADE_SECONDS * rate).max(1.0);
        self.clear();
    }

    fn clear(&mut self) {
        self.state = [[[0.0; 2]; 2]; MAX_CHANNELS];
        self.in_step = 0;
        self.step_energy = 0.0;
        self.steps = [0.0; STEPS];
        self.at = 0;
        self.sum = 0.0;
    }

    /// The short-term loudness of the window so far (LUFS; the window starts silent).
    fn loudness(&self) -> f64 {
        let mean = self.sum.max(0.0) / (STEPS * self.step_len) as f64;
        -0.691 + 10.0 * mean.max(1e-20).log10()
    }

    /// Measures the block in `channels` (`frames` each) and cuts it when it is too loud.
    ///
    /// # Safety
    /// Every pointer must be valid for `frames` samples, and nothing else may touch them.
    pub(crate) unsafe fn apply(&mut self, flags: &Flags, channels: &[*mut f32], frames: usize) {
        if flags.resume.swap(false, Ordering::AcqRel) {
            self.clear();
            flags.tripped.store(false, Ordering::Release);
        }
        let on = flags.on.load(Ordering::Relaxed);
        if !on && flags.tripped.swap(false, Ordering::AcqRel) {
            self.clear();
        }
        // Off (the default) and faded back in: nothing to measure or change.
        if !on && self.gain >= 1.0 {
            return;
        }
        let n = channels.len().min(MAX_CHANNELS);
        let mut tripped = flags.tripped.load(Ordering::Relaxed);
        // SAFETY: the caller's.
        let mut chans: [&mut [f32]; MAX_CHANNELS] = std::array::from_fn(|c| {
            if c < n {
                unsafe { std::slice::from_raw_parts_mut(channels[c], frames) }
            } else {
                &mut []
            }
        });
        for i in 0..frames {
            if on && !tripped {
                let mut energy = 0.0;
                let mut bad = false;
                for (chan, state) in chans.iter().zip(&mut self.state).take(n) {
                    let x = f64::from(chan[i]);
                    if !x.is_finite() {
                        bad = true;
                        continue;
                    }
                    let [shelf, hp] = &self.filters;
                    let y = shelf.run(&mut state[0], x);
                    let y = hp.run(&mut state[1], y);
                    energy += y * y;
                }
                self.step_energy += energy;
                self.in_step += 1;
                if self.in_step >= self.step_len {
                    self.sum += self.step_energy - self.steps[self.at];
                    self.steps[self.at] = self.step_energy;
                    self.at = (self.at + 1) % STEPS;
                    self.in_step = 0;
                    self.step_energy = 0.0;
                    if self.at == 0 {
                        // Against drift: the sum again from its parts once per window.
                        self.sum = self.steps.iter().sum();
                    }
                    if self.loudness() > LIMIT_LUFS {
                        bad = true;
                    }
                }
                if bad {
                    tripped = true;
                    flags.tripped.store(true, Ordering::Release);
                }
            }
            let target = if tripped && on { 0.0 } else { 1.0 };
            if self.gain != target {
                self.gain = if target < self.gain {
                    (self.gain - self.fade).max(target)
                } else {
                    (self.gain + self.fade).min(target)
                };
            }
            if self.gain < 1.0 {
                let g = self.gain as f32;
                for chan in chans.iter_mut().take(n) {
                    let x = chan[i];
                    // A sample that is not finite never passes.
                    chan[i] = if x.is_finite() { x * g } else { 0.0 };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(m: &mut Meter, flags: &Flags, block: &mut [Vec<f32>]) {
        let ptrs: Vec<*mut f32> = block.iter_mut().map(|c| c.as_mut_ptr()).collect();
        let frames = block[0].len();
        unsafe { m.apply(flags, &ptrs, frames) };
    }

    fn sine(amp: f32, hz: f32, rate: f32, frames: usize, from: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| amp * ((from + i) as f32 / rate * hz * std::f32::consts::TAU).sin())
            .collect()
    }

    #[test]
    fn the_k_weighting_matches_bs1770_at_48_khz() {
        let [shelf, hp] = k_weighting(48_000.0);
        assert!((shelf.b[0] - 1.53512485958697).abs() < 1e-9);
        assert!((shelf.a[0] + 1.69065929318241).abs() < 1e-9);
        assert!((hp.a[0] + 1.99004745483398).abs() < 1e-9);
        assert!((hp.a[1] - 0.99007225036621).abs() < 1e-9);
    }

    #[test]
    fn music_levels_pass_and_a_blast_is_cut() {
        let rate = 48_000.0;
        let mut m = Meter::default();
        m.prepare(rate as f64);
        let flags = Flags::new(true);
        // A 1 kHz sine in stereo at full scale is about 0 LUFS (right at the limit); at 0.7 it is
        // about -3 LUFS, loud music: below the limit.
        let mut t = 0;
        for _ in 0..400 {
            let mut b = vec![
                sine(0.7, 1000.0, rate, 480, t),
                sine(0.7, 1000.0, rate, 480, t),
            ];
            run(&mut m, &flags, &mut b);
            t += 480;
            assert!(!flags.tripped.load(Ordering::Relaxed), "cut at {t}");
        }
        // +12 dBFS: cut within a fraction of a second, then silence.
        let mut cut_at = None;
        for k in 0..100 {
            let mut b = vec![
                sine(4.0, 1000.0, rate, 480, t),
                sine(4.0, 1000.0, rate, 480, t),
            ];
            run(&mut m, &flags, &mut b);
            t += 480;
            if flags.tripped.load(Ordering::Relaxed) && cut_at.is_none() {
                cut_at = Some(k);
            }
            if cut_at.is_some_and(|c| k > c + 1) {
                assert!(
                    b.iter().flatten().all(|&s| s == 0.0),
                    "silent after the fade"
                );
            }
        }
        assert!(
            cut_at.is_some_and(|k| k < 60),
            "cut after {cut_at:?} blocks"
        );
        // Resumed: quiet again it passes.
        flags.resume.store(true, Ordering::Release);
        let mut b = vec![
            sine(0.1, 1000.0, rate, 4800, t),
            sine(0.1, 1000.0, rate, 4800, t),
        ];
        run(&mut m, &flags, &mut b);
        assert!(!flags.tripped.load(Ordering::Relaxed));
        assert!(b[0][4000].abs() > 0.0, "back after the fade-in");
    }

    #[test]
    fn a_sample_that_is_not_finite_cuts_at_once_and_off_lets_everything_through() {
        let mut m = Meter::default();
        let flags = Flags::new(true);
        let mut b = vec![vec![0.1, f32::NAN, 0.1, 0.1]];
        run(&mut m, &flags, &mut b);
        assert!(flags.tripped.load(Ordering::Relaxed));
        assert_eq!(b[0][1], 0.0, "NaN never passes");
        let off = Flags::new(false);
        let mut m = Meter::default();
        let mut b = vec![vec![8.0; 48_000 * 4]];
        run(&mut m, &off, &mut b);
        assert!(!off.tripped.load(Ordering::Relaxed));
        assert_eq!(b[0][100_000], 8.0, "off: untouched");
    }
}

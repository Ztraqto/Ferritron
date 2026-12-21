//! The plugin's own checks, run offline on a copy of its DSP (nothing touches the running
//! instances), and helpers for them: a fixed test signal, levels, timing.

use std::time::Instant;

/// One check of the self-test.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    /// What was measured ("ceiling held: -1.02 dBTP").
    pub detail: String,
}

impl Check {
    pub fn new(name: impl Into<String>, ok: bool, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ok,
            detail: detail.into(),
        }
    }

    pub fn pass(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(name, true, detail)
    }

    pub fn fail(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self::new(name, false, detail)
    }
}

/// The self-test's results.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelfTest {
    pub checks: Vec<Check>,
    /// A speed measurement: its label ("Speed, Maximum mode, 48 kHz stereo") and how many times
    /// faster than real time it ran.
    pub speed: Option<(String, f64)>,
}

impl SelfTest {
    pub fn passed(&self) -> usize {
        self.checks.iter().filter(|c| c.ok).count()
    }

    /// Runs `check`; a panic inside it becomes a failed check (the report is still written).
    pub fn run(&mut self, name: &str, check: impl FnOnce() -> Result<String, String>) {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check))
            .unwrap_or_else(|_| Err("the check panicked".into()));
        self.checks.push(match result {
            Ok(detail) => Check::pass(name, detail),
            Err(detail) => Check::fail(name, detail),
        });
    }
}

/// A test signal: noise at about -18 dBFS plus a 220 Hz tone, different per channel, always the
/// same (fixed seed).
pub fn test_signal(frames: usize, channels: usize, sample_rate: f64) -> Vec<Vec<f32>> {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    (0..channels)
        .map(|c| {
            (0..frames)
                .map(|i| {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    let noise = ((seed >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * 0.25;
                    let tone = 0.2
                        * (std::f64::consts::TAU * 220.0 * (i as f64) / sample_rate + c as f64)
                            .sin();
                    (noise + tone) as f32
                })
                .collect()
        })
        .collect()
}

/// The RMS level of all channels, skipping the first `skip` samples of each.
pub fn rms(channels: &[Vec<f32>], skip: usize) -> f64 {
    let (mut sum, mut n) = (0.0f64, 0usize);
    for ch in channels {
        for v in ch.iter().skip(skip) {
            sum += f64::from(*v) * f64::from(*v);
            n += 1;
        }
    }
    if n == 0 { 0.0 } else { (sum / n as f64).sqrt() }
}

/// The highest sample magnitude, skipping the first `skip` samples of each channel.
pub fn peak(channels: &[Vec<f32>], skip: usize) -> f32 {
    channels
        .iter()
        .flat_map(|c| c.iter().skip(skip))
        .fold(0.0f32, |a, v| a.max(v.abs()))
}

pub fn all_finite(channels: &[Vec<f32>]) -> bool {
    channels.iter().all(|c| c.iter().all(|v| v.is_finite()))
}

/// Linear gain to dB (-inf for 0).
pub fn db(gain: f64) -> f64 {
    if gain > 0.0 {
        20.0 * gain.log10()
    } else {
        f64::NEG_INFINITY
    }
}

/// Runs over `channels` in blocks of the sizes in `sizes` (cycled), handing each block's channels
/// to `process`; returns how many times faster than real time it ran.
pub fn process_in_blocks(
    channels: &mut [Vec<f32>],
    sample_rate: f64,
    sizes: &[usize],
    mut process: impl FnMut(&mut [&mut [f32]]),
) -> f64 {
    let frames = channels.first().map_or(0, Vec::len);
    let started = Instant::now();
    let mut at = 0;
    let mut k = 0;
    while at < frames {
        let n = sizes
            .get(k % sizes.len().max(1))
            .copied()
            .unwrap_or(512)
            .max(1)
            .min(frames - at);
        let mut views: Vec<&mut [f32]> = channels.iter_mut().map(|c| &mut c[at..at + n]).collect();
        process(&mut views);
        at += n;
        k += 1;
    }
    let cpu = started.elapsed().as_secs_f64();
    let audio = frames as f64 / sample_rate;
    if cpu > 0.0 {
        audio / cpu
    } else {
        f64::INFINITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_levels_and_blocks() {
        let mut s = test_signal(4800, 2, 48_000.0);
        assert!(all_finite(&s));
        let level = db(rms(&s, 0));
        assert!((-22.0..-12.0).contains(&level), "{level}");
        assert!(peak(&s, 0) < 0.5);
        let mut seen = Vec::new();
        let x = process_in_blocks(&mut s, 48_000.0, &[256, 100], |b| {
            seen.push(b[0].len());
            for c in b.iter_mut() {
                c.iter_mut().for_each(|v| *v = 0.0);
            }
        });
        assert!(x > 1.0);
        assert_eq!(seen.iter().sum::<usize>(), 4800);
        assert_eq!(&seen[..3], &[256, 100, 256]);
        assert_eq!(rms(&s, 0), 0.0);
    }

    #[test]
    fn a_panicking_check_fails() {
        let mut t = SelfTest::default();
        t.run("fine", || Ok("ok".into()));
        t.run("bad", || panic!("boom"));
        assert_eq!(t.passed(), 1);
        assert_eq!(t.checks[1].detail, "the check panicked");
    }
}

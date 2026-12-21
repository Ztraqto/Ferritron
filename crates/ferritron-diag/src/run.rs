//! How an instance has been processing, for the report: written by the audio thread (a few
//! relaxed atomic stores per block), read by the editor.
//!
//! ```ignore
//! // the plugin keeps an Arc<RunStats> and attaches it in `init`:
//! instance.attach(self.run.clone());
//! // activate:
//! self.run.activated(setup.sample_rate, setup.max_block_size, setup.offline);
//! // process:
//! let started = std::time::Instant::now();
//! /* ... */
//! self.run.block(frames, sample_rate, started.elapsed());
//! // the editor:
//! let facts = handle.shared::<RunStats>().map(|r| r.snapshot());
//! ```

use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64};
use std::time::Duration;

/// The audio thread's figures (all relaxed atomics; nothing allocates or locks).
#[derive(Debug, Default)]
pub struct RunStats {
    sample_rate: AtomicU64,
    max_block: AtomicU32,
    offline: AtomicBool,
    activations: AtomicU32,
    blocks: AtomicU64,
    frames: AtomicU64,
    busy_ns: AtomicU64,
    peak_ppm: AtomicU32,
    overruns: AtomicU64,
    last_frames: AtomicU32,
    non_finite: AtomicU64,
    checks_output: AtomicBool,
}

impl RunStats {
    pub fn new() -> Self {
        Self::default()
    }

    /// The host activated the instance (call from `activate`).
    pub fn activated(&self, sample_rate: f64, max_block: usize, offline: bool) {
        self.sample_rate.store(sample_rate.to_bits(), Relaxed);
        self.max_block
            .store(max_block.min(u32::MAX as usize) as u32, Relaxed);
        self.offline.store(offline, Relaxed);
        self.activations.fetch_add(1, Relaxed);
    }

    /// One block of `frames` samples at `sample_rate` took `took` (call at the end of `process`).
    /// A block of 16 samples or more that took longer than its real-time budget counts as late
    /// (not while rendering offline).
    pub fn block(&self, frames: usize, sample_rate: f64, took: Duration) {
        let ns = took.as_nanos().min(u64::MAX as u128) as u64;
        self.blocks.fetch_add(1, Relaxed);
        self.frames.fetch_add(frames as u64, Relaxed);
        self.busy_ns.fetch_add(ns, Relaxed);
        self.last_frames
            .store(frames.min(u32::MAX as usize) as u32, Relaxed);
        if frames >= 16 && sample_rate > 0.0 {
            let budget_ns = frames as f64 / sample_rate * 1e9;
            let ppm = (ns as f64 / budget_ns * 1e6).min(u32::MAX as f64) as u32;
            self.peak_ppm.fetch_max(ppm, Relaxed);
            if ppm > 1_000_000 && !self.offline.load(Relaxed) {
                self.overruns.fetch_add(1, Relaxed);
            }
        }
    }

    /// The plugin checked its output block (`finite`: every sample was finite). Once called, the
    /// report has an "Output" row.
    pub fn output_checked(&self, finite: bool) {
        self.checks_output.store(true, Relaxed);
        if !finite {
            self.non_finite.fetch_add(1, Relaxed);
        }
    }

    /// The figures now (any thread).
    pub fn snapshot(&self) -> RunFacts {
        RunFacts {
            sample_rate: f64::from_bits(self.sample_rate.load(Relaxed)),
            max_block: self.max_block.load(Relaxed),
            offline: self.offline.load(Relaxed),
            activations: self.activations.load(Relaxed),
            blocks: self.blocks.load(Relaxed),
            frames: self.frames.load(Relaxed),
            busy_ns: self.busy_ns.load(Relaxed),
            peak_ppm: self.peak_ppm.load(Relaxed),
            overruns: self.overruns.load(Relaxed),
            last_frames: self.last_frames.load(Relaxed),
            non_finite: self.non_finite.load(Relaxed),
            checks_output: self.checks_output.load(Relaxed),
        }
    }
}

/// A copy of [`RunStats`] at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunFacts {
    /// As of the last activation.
    pub sample_rate: f64,
    pub max_block: u32,
    pub offline: bool,
    pub activations: u32,
    /// Blocks and samples processed, and the time spent in them (ns).
    pub blocks: u64,
    pub frames: u64,
    pub busy_ns: u64,
    /// The highest share of its real-time budget one block took (parts per million).
    pub peak_ppm: u32,
    /// Blocks that took longer than real time.
    pub overruns: u64,
    pub last_frames: u32,
    /// Blocks whose output had a NaN or an infinity (when the plugin checks).
    pub non_finite: u64,
    pub checks_output: bool,
}

impl RunFacts {
    /// Seconds of audio processed.
    pub fn audio_seconds(&self) -> f64 {
        if self.sample_rate > 0.0 {
            self.frames as f64 / self.sample_rate
        } else {
            0.0
        }
    }

    /// The average share of real time the processing took (0.0 = none, 1.0 = all of one core).
    pub fn avg_load(&self) -> f64 {
        let audio = self.audio_seconds();
        if audio > 0.0 {
            self.busy_ns as f64 * 1e-9 / audio
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_blocks_and_late_ones() {
        let r = RunStats::new();
        r.activated(48_000.0, 512, false);
        r.block(480, 48_000.0, Duration::from_millis(1)); // 10% of 10 ms
        r.block(480, 48_000.0, Duration::from_millis(12)); // late
        r.output_checked(true);
        r.output_checked(false);
        let f = r.snapshot();
        assert_eq!(
            (f.blocks, f.frames, f.overruns, f.non_finite, f.activations),
            (2, 960, 1, 1, 1)
        );
        assert!(f.checks_output);
        assert_eq!(f.peak_ppm, 1_200_000);
        assert!((f.avg_load() - 0.65).abs() < 1e-9);
        // offline renders are never late
        r.activated(48_000.0, 512, true);
        r.block(480, 48_000.0, Duration::from_millis(50));
        assert_eq!(r.snapshot().overruns, 1);
    }
}

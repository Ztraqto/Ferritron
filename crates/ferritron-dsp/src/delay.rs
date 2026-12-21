//! Ring-buffer delay line, allocated in [`DelayLine::new`] and never changed. Its length is a
//! power of two (index by mask), except for a long line that rounding up would make much
//! larger: that one holds exactly `max_delay + 2` samples and wraps by comparing.

/// Lines of at most this many samples are rounded up to a power of two (at most 256 KB).
const POW2_MAX: usize = 1 << 16;

#[derive(Clone, Debug)]
pub struct DelayLine {
    buf: Vec<f32>,
    /// `len - 1` when the length is a power of two, else 0 (wrap by comparing).
    mask: usize,
    /// Index of the newest sample.
    pos: usize,
    max_delay: usize,
}

impl DelayLine {
    /// A line that can delay by up to `max_delay` samples (fractional reads included).
    pub fn new(max_delay: usize) -> Self {
        let need = max_delay + 2;
        let pow2 = need.next_power_of_two();
        // Rounded up when small, or when it adds at most an eighth.
        let size = if pow2 <= POW2_MAX || pow2 - need <= need / 8 {
            pow2
        } else {
            need
        };
        let mask = if size.is_power_of_two() { size - 1 } else { 0 };
        DelayLine {
            buf: vec![0.0; size],
            mask,
            pos: 0,
            max_delay,
        }
    }

    /// The index `back` samples before `from` (both below the buffer length).
    #[inline(always)]
    fn back(&self, from: usize, back: usize) -> usize {
        if self.mask != 0 {
            return from.wrapping_sub(back) & self.mask;
        }
        let size = self.buf.len();
        let i = from + size - back;
        if i >= size { i - size } else { i }
    }

    #[inline(always)]
    fn next(&self, i: usize) -> usize {
        if self.mask != 0 {
            (i + 1) & self.mask
        } else if i + 1 == self.buf.len() {
            0
        } else {
            i + 1
        }
    }

    pub fn max_delay(&self) -> usize {
        self.max_delay
    }

    /// Allocated length in samples: a power of two, or `max_delay + 2` for a long line that
    /// rounding up would make more than an eighth larger (over 65536 samples).
    pub fn capacity(&self) -> usize {
        self.buf.len()
    }

    pub fn clear(&mut self) {
        self.buf.fill(0.0);
    }

    /// Writes the newest sample.
    #[inline(always)]
    pub fn push(&mut self, x: f32) {
        self.pos = self.next(self.pos);
        self.buf[self.pos] = x;
    }

    /// The sample written `delay` pushes ago (`0` = the newest). `delay` is clamped to `max_delay`.
    #[inline(always)]
    pub fn read(&self, delay: usize) -> f32 {
        let d = delay.min(self.max_delay);
        self.buf[self.back(self.pos, d)]
    }

    /// Linear interpolation between the two neighbouring samples. `delay` is clamped to `[0, max_delay]`;
    /// NaN reads as 0.
    #[inline(always)]
    pub fn read_frac(&self, delay: f32) -> f32 {
        let d = if delay.is_nan() {
            0.0
        } else {
            delay.clamp(0.0, self.max_delay as f32)
        };
        let i = d as usize;
        let f = d - i as f32;
        let a = self.buf[self.back(self.pos, i)];
        let b = self.buf[self.back(self.pos, i + 1)];
        a + (b - a) * f
    }

    /// Delays a whole block in place by an integer `delay` (clamped to `max_delay`): the same as
    /// calling [`process`](Self::process) for every sample, done with straight copies instead
    /// of a masked index per sample (performance guide E-8).
    pub fn process_block(&mut self, buf: &mut [f32], delay: usize) {
        let d = delay.min(self.max_delay);
        let size = self.buf.len();
        let mut done = 0;
        // Each pass writes a piece and then reads it: the piece must not wrap the ring, and must
        // not reach the old samples it still reads (`size - d` past its start).
        while done < buf.len() {
            let start = self.next(self.pos);
            let piece = (buf.len() - done).min(size - start).min(size - d);
            // Write the piece, then read it `d` behind each written position.
            self.buf[start..start + piece].copy_from_slice(&buf[done..done + piece]);
            for (j, o) in buf[done..done + piece].iter_mut().enumerate() {
                *o = self.buf[self.back(start + j, d)];
            }
            self.pos = start + piece - 1;
            done += piece;
        }
    }

    /// Pushes `x`, then reads at an integer `delay`.
    #[inline(always)]
    pub fn process(&mut self, x: f32, delay: usize) -> f32 {
        self.push(x);
        self.read(delay)
    }

    /// Pushes `x`, then reads at a fractional `delay`.
    #[inline(always)]
    pub fn process_frac(&mut self, x: f32, delay: f32) -> f32 {
        self.push(x);
        self.read_frac(delay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nan_delay_reads_as_zero() {
        let mut d = DelayLine::new(8);
        d.push(1.0);
        assert_eq!(d.read_frac(f32::NAN), 1.0);
    }

    #[test]
    fn block_matches_sample_by_sample() {
        for (max, delay, len) in [
            (100usize, 0usize, 37usize),
            (100, 1, 300),
            (100, 37, 64),
            (100, 100, 513),
            (7, 3, 100),
        ] {
            let (mut a, mut b) = (DelayLine::new(max), DelayLine::new(max));
            for round in 0..5 {
                let x: Vec<f32> = (0..len).map(|i| (i * 7 + round * 13) as f32).collect();
                let want: Vec<f32> = x.iter().map(|&v| a.process(v, delay)).collect();
                let mut got = x.clone();
                b.process_block(&mut got, delay);
                assert_eq!(got, want, "max {max} delay {delay} len {len}");
            }
        }
    }

    #[test]
    fn capacity_is_a_power_of_two_unless_long_and_far_from_one() {
        for m in [0usize, 1, 2, 5, 62, 63, 64, 1000, 65534] {
            let d = DelayLine::new(m);
            assert!(d.capacity().is_power_of_two());
            assert!(d.capacity() >= m + 2);
        }
        // 2 s at 48 kHz: 131072 would waste 35 %; 2^20 - 100 is within an eighth
        assert_eq!(DelayLine::new(96_000).capacity(), 96_002);
        assert_eq!(DelayLine::new((1 << 20) - 100).capacity(), 1 << 20);
    }

    #[test]
    fn a_long_exact_line_matches_a_rounded_one() {
        let mut exact = DelayLine::new(70_000);
        assert_eq!(exact.capacity(), 70_002);
        let mut long = 0.0;
        for n in 0..300_000usize {
            long = exact.process(n as f32, 70_000);
        }
        assert_eq!(long, (300_000 - 1 - 70_000) as f32);
        assert_eq!(exact.read_frac(0.5), 299_999.0 - 0.5);
        let mut block: Vec<f32> = (0..5000).map(|i| i as f32).collect();
        let mut by_sample = exact.clone();
        let want: Vec<f32> = block
            .iter()
            .map(|&v| by_sample.process(v, 69_999))
            .collect();
        exact.process_block(&mut block, 69_999);
        assert_eq!(block, want);
    }

    #[test]
    fn integer_delay_is_exact() {
        let mut d = DelayLine::new(100);
        for delay in [0usize, 1, 7, 100] {
            d.clear();
            let mut out = Vec::new();
            for n in 0..300 {
                out.push(d.process(n as f32 + 1.0, delay));
            }
            for n in 0..300 {
                let want = if n >= delay {
                    (n - delay) as f32 + 1.0
                } else {
                    0.0
                };
                assert_eq!(out[n], want, "delay {delay} at {n}");
            }
        }
    }

    #[test]
    fn fractional_delay_interpolates_linearly() {
        let mut d = DelayLine::new(16);
        for n in 0..40 {
            d.push(n as f32);
        }
        // newest = 39; delay 2.25 is between 37 (delay 2) and 36 (delay 3)
        assert!((d.read_frac(2.25) - 36.75).abs() < 1e-5);
        assert_eq!(d.read_frac(0.0), 39.0);
        assert_eq!(d.read_frac(3.0), 36.0);
        // clamped at both ends
        assert_eq!(d.read_frac(-5.0), 39.0);
        assert_eq!(d.read_frac(1000.0), d.read(16));
        assert_eq!(d.read(1000), d.read(16));
    }

    #[test]
    fn wraps_around_many_times() {
        let mut d = DelayLine::new(5);
        let cap = d.capacity();
        let mut last = 0.0;
        for n in 0..(cap * 20) {
            last = d.process(n as f32, 3);
        }
        assert_eq!(last, (cap * 20 - 1 - 3) as f32);
    }
}

//! Real FFT of power-of-two length, and a uniformly partitioned convolver built on it.
//! Plans are created in `new` (allocation); `forward` / `inverse` / `process` allocate
//! nothing.
//!
//! The transform is `realfft` (on `rustfft`), whose planner picks AVX / FMA or SSE kernels
//! at run time (performance guide E-1: 6.5 to 8 times faster than the radix-2 code this
//! replaced). It is this crate's only dependency.
//!
//! Spectrum layout: `n / 2 + 1` bins in separate `re` / `im` slices (`im[0]` and `im[n/2]`
//! are zero). `forward` is unscaled; `inverse` divides by `n`, so `inverse(forward(x)) == x`.

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::{Arc, Mutex, OnceLock};

/// One planner for the process: it keeps one plan (with its tables) per length, which every
/// [`Fft`] of that length shares. Lengths are few, so the plans stay until the process ends.
fn plans(n: usize) -> (Arc<dyn RealToComplex<f32>>, Arc<dyn ComplexToReal<f32>>) {
    static PLANNER: OnceLock<Mutex<RealFftPlanner<f32>>> = OnceLock::new();
    let mut planner = PLANNER
        .get_or_init(|| Mutex::new(RealFftPlanner::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    (planner.plan_fft_forward(n), planner.plan_fft_inverse(n))
}

/// Real FFT plan of length `n`.
#[derive(Clone)]
pub struct Fft {
    n: usize,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    /// The forward transform overwrites its input: a copy of it.
    time: Vec<f32>,
    spec: Vec<Complex<f32>>,
    scratch_fwd: Vec<Complex<f32>>,
    scratch_inv: Vec<Complex<f32>>,
}

impl std::fmt::Debug for Fft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fft")
            .field("n", &self.n)
            .finish_non_exhaustive()
    }
}

impl Fft {
    /// `n` must be a power of two, at least 4.
    pub fn new(n: usize) -> Self {
        assert!(
            n >= 4 && n.is_power_of_two(),
            "Fft length must be a power of two >= 4"
        );
        let (fwd, inv) = plans(n);
        Fft {
            n,
            time: vec![0.0; n],
            spec: fwd.make_output_vec(),
            scratch_fwd: fwd.make_scratch_vec(),
            scratch_inv: inv.make_scratch_vec(),
            fwd,
            inv,
        }
    }

    /// The transform length.
    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// Number of bins of the spectrum, `n / 2 + 1`.
    pub fn bins(&self) -> usize {
        self.n / 2 + 1
    }

    /// Spectrum of `input` (`n` samples) into `re` / `im` (`n / 2 + 1` bins each).
    pub fn forward(&mut self, input: &[f32], re: &mut [f32], im: &mut [f32]) {
        let (n, m) = (self.n, self.n / 2);
        assert!(input.len() >= n && re.len() > m && im.len() > m);
        self.time.copy_from_slice(&input[..n]);
        let _ =
            self.fwd
                .process_with_scratch(&mut self.time, &mut self.spec, &mut self.scratch_fwd);
        for (k, c) in self.spec.iter().enumerate() {
            re[k] = c.re;
            im[k] = c.im;
        }
        im[0] = 0.0;
        im[m] = 0.0;
    }

    /// Time signal (`n` samples) from a spectrum of `n / 2 + 1` bins; scaled so that
    /// `inverse(forward(x)) == x`. Imaginary parts of bins 0 and `n / 2` are ignored.
    pub fn inverse(&mut self, re: &[f32], im: &[f32], out: &mut [f32]) {
        let (n, m) = (self.n, self.n / 2);
        assert!(out.len() >= n && re.len() > m && im.len() > m);
        for (k, c) in self.spec.iter_mut().enumerate() {
            *c = Complex::new(re[k], im[k]);
        }
        self.spec[0].im = 0.0;
        self.spec[m].im = 0.0;
        let _ = self
            .inv
            .process_with_scratch(&mut self.spec, &mut out[..n], &mut self.scratch_inv);
        let s = 1.0 / n as f32;
        out[..n].iter_mut().for_each(|v| *v *= s);
    }
}

crate::multiversion! {
    /// The complex multiply-add of one partition: `acc += x * h`, bin by bin (E-6: an AVX2
    /// copy chosen at run time; plain Rust arithmetic, so every copy gives the same result).
    fn cmac(acc_re: &mut [f32], acc_im: &mut [f32], xr: &[f32], xi: &[f32], hr: &[f32], hi: &[f32]) {
        let n = acc_re.len().min(acc_im.len()).min(xr.len()).min(xi.len()).min(hr.len()).min(hi.len());
        let (acc_re, acc_im, xr, xi, hr, hi) = (&mut acc_re[..n], &mut acc_im[..n], &xr[..n], &xi[..n], &hr[..n], &hi[..n]);
        for k in 0..n {
            acc_re[k] += xr[k] * hr[k] - xi[k] * hi[k];
            acc_im[k] += xr[k] * hi[k] + xi[k] * hr[k];
        }
    }
}

/// The spectra of an impulse response cut into partitions.
#[derive(Debug)]
struct Spectra {
    re: Box<[f32]>,
    im: Box<[f32]>,
}

/// Which response and partition size a [`Spectra`] is for: the length and two 64-bit hashes of
/// the samples, with keys drawn at random for the process (so no response can be made to
/// collide with another on purpose).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct SpectraKey {
    block: usize,
    len: usize,
    hash: [u64; 2],
}

impl Spectra {
    /// The spectra of `ir` for `block`, shared with every live convolver of the same response
    /// and block (several instances of a reverb with the same room hold them once); `build`
    /// makes them when there is none. Freed with the last convolver that uses them.
    fn of(block: usize, ir: &[f32], build: impl FnOnce() -> Spectra) -> Arc<Spectra> {
        use std::collections::HashMap;
        use std::hash::{BuildHasher, Hasher, RandomState};
        use std::sync::Weak;
        static KEYS: OnceLock<[RandomState; 2]> = OnceLock::new();
        static LIVE: OnceLock<Mutex<HashMap<SpectraKey, Weak<Spectra>>>> = OnceLock::new();
        let keys = KEYS.get_or_init(|| [RandomState::new(), RandomState::new()]);
        let hash = keys.each_ref().map(|k| {
            let mut h = k.build_hasher();
            for v in ir {
                h.write_u32(v.to_bits());
            }
            h.finish()
        });
        let key = SpectraKey {
            block,
            len: ir.len(),
            hash,
        };
        let live = LIVE.get_or_init(|| Mutex::new(HashMap::new()));
        if let Some(h) = live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&key)
            .and_then(Weak::upgrade)
        {
            return h;
        }
        // Built outside the lock (it takes a while for a long response).
        let built = Arc::new(build());
        let mut map = live.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, w| w.strong_count() > 0);
        match map.get(&key).and_then(Weak::upgrade) {
            Some(h) => h,
            None => {
                map.insert(key, Arc::downgrade(&built));
                built
            }
        }
    }
}

/// Uniformly partitioned convolution (overlap-save with a frequency-domain delay line).
///
/// The impulse response is cut into blocks of `block` samples. Every call to
/// [`PartitionedConvolver::process`] takes exactly `block` input samples and returns the
/// `block` output samples of the full convolution, aligned with the input (no added delay
/// beyond the block you hand in). Cost per block: two FFTs of size `2 * block` plus one
/// complex multiply-add per partition and bin.
#[derive(Clone, Debug)]
pub struct PartitionedConvolver {
    block: usize,
    fft: Fft,
    bins: usize,
    parts: usize,
    /// The response's spectra, shared by every convolver of the same response and block.
    h: Arc<Spectra>,
    /// Ring of input spectra, `parts` of them, newest at `pos`.
    x_re: Vec<f32>,
    x_im: Vec<f32>,
    pos: usize,
    window: Vec<f32>,
    acc_re: Vec<f32>,
    acc_im: Vec<f32>,
    time: Vec<f32>,
    cmac: cmac::Kernel,
}

impl PartitionedConvolver {
    /// `block` is a power of two (at least 2); `ir` must not be empty. Allocates everything.
    pub fn new(block: usize, ir: &[f32]) -> Self {
        assert!(
            block >= 2 && block.is_power_of_two(),
            "block must be a power of two >= 2"
        );
        assert!(!ir.is_empty(), "empty impulse response");
        let mut fft = Fft::new(2 * block);
        let bins = fft.bins();
        let parts = ir.len().div_ceil(block);
        let h = Spectra::of(block, ir, || {
            let mut h_re = vec![0.0; parts * bins];
            let mut h_im = vec![0.0; parts * bins];
            let mut buf = vec![0.0f32; 2 * block];
            for p in 0..parts {
                buf.fill(0.0);
                let seg = &ir[p * block..ir.len().min((p + 1) * block)];
                buf[..seg.len()].copy_from_slice(seg);
                fft.forward(
                    &buf,
                    &mut h_re[p * bins..(p + 1) * bins],
                    &mut h_im[p * bins..(p + 1) * bins],
                );
            }
            Spectra {
                re: h_re.into(),
                im: h_im.into(),
            }
        });
        PartitionedConvolver {
            block,
            fft,
            bins,
            parts,
            h,
            x_re: vec![0.0; parts * bins],
            x_im: vec![0.0; parts * bins],
            pos: 0,
            window: vec![0.0; 2 * block],
            acc_re: vec![0.0; bins],
            acc_im: vec![0.0; bins],
            time: vec![0.0; 2 * block],
            cmac: cmac::best(),
        }
    }

    pub fn block_size(&self) -> usize {
        self.block
    }

    pub fn partitions(&self) -> usize {
        self.parts
    }

    /// Forgets the input history.
    pub fn reset(&mut self) {
        self.x_re.fill(0.0);
        self.x_im.fill(0.0);
        self.window.fill(0.0);
    }

    /// Convolves one block. Both slices must be exactly `block_size()` long.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let b = self.block;
        assert!(
            input.len() == b && output.len() == b,
            "process() takes exactly one block"
        );
        // window = [previous block | this block]
        self.window.copy_within(b.., 0);
        self.window[b..].copy_from_slice(input);
        self.pos = (self.pos + self.parts - 1) % self.parts;
        let bins = self.bins;
        let at = self.pos * bins;
        self.fft.forward(
            &self.window,
            &mut self.x_re[at..at + bins],
            &mut self.x_im[at..at + bins],
        );
        self.acc_re.fill(0.0);
        self.acc_im.fill(0.0);
        for p in 0..self.parts {
            let slot = (self.pos + p) % self.parts * bins;
            let (xr, xi) = (&self.x_re[slot..slot + bins], &self.x_im[slot..slot + bins]);
            let (hr, hi) = (
                &self.h.re[p * bins..(p + 1) * bins],
                &self.h.im[p * bins..(p + 1) * bins],
            );
            (self.cmac)(&mut self.acc_re, &mut self.acc_im, xr, xi, hr, hi);
        }
        self.fft.inverse(&self.acc_re, &self.acc_im, &mut self.time);
        output.copy_from_slice(&self.time[b..]);
    }
}

/// Convolution with a long impulse response in two sizes of partition (performance guide E-6):
/// the first `8 * block` taps in partitions of `block` (as [`PartitionedConvolver`]), the rest in
/// partitions of `8 * block`, computed once every eight blocks. The long part of the response
/// starts eight blocks in, so what it gives for eight blocks of input is due over the next eight
/// blocks: no delay is added. Fewer, larger partitions make the work per sample several times
/// smaller for a long response; the price is that every eighth call computes the long part
/// (a larger, rarer step). Each call takes exactly `block` samples.
#[derive(Clone, Debug)]
pub struct TwoStageConvolver {
    block: usize,
    head: PartitionedConvolver,
    /// The long part, its input gathered over eight blocks, and its output for the next eight.
    tail: Option<PartitionedConvolver>,
    gather: Vec<f32>,
    filled: usize,
    pending: Vec<f32>,
    next: Vec<f32>,
    read: usize,
}

impl TwoStageConvolver {
    /// `block` is a power of two (at least 2); `ir` must not be empty. Allocates everything.
    /// A response no longer than `8 * block` uses one stage only.
    pub fn new(block: usize, ir: &[f32]) -> Self {
        let long = 8 * block;
        let head = PartitionedConvolver::new(block, &ir[..ir.len().min(long)]);
        let tail = (ir.len() > long).then(|| PartitionedConvolver::new(long, &ir[long..]));
        TwoStageConvolver {
            block,
            head,
            tail,
            gather: vec![0.0; long],
            filled: 0,
            pending: vec![0.0; long],
            next: vec![0.0; long],
            read: 0,
        }
    }

    pub fn block_size(&self) -> usize {
        self.block
    }

    /// Forgets the input history.
    pub fn reset(&mut self) {
        self.head.reset();
        if let Some(t) = &mut self.tail {
            t.reset();
        }
        self.gather.fill(0.0);
        self.pending.fill(0.0);
        self.next.fill(0.0);
        self.filled = 0;
        self.read = 0;
    }

    /// Convolves one block. Both slices must be exactly `block_size()` long.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let b = self.block;
        self.head.process(input, output);
        let Some(tail) = &mut self.tail else { return };
        // The long part's result for the previous eight blocks, sample by sample.
        for (o, p) in output
            .iter_mut()
            .zip(&self.pending[self.read..self.read + b])
        {
            *o += *p;
        }
        self.read += b;
        self.gather[self.filled..self.filled + b].copy_from_slice(input);
        self.filled += b;
        if self.filled == self.gather.len() {
            // Eight blocks gathered: their long-part result is due over the next eight.
            tail.process(&self.gather, &mut self.next);
            std::mem::swap(&mut self.pending, &mut self.next);
            self.filled = 0;
            self.read = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convolvers_of_the_same_response_share_its_spectra() {
        let ir: Vec<f32> = (0..3000)
            .map(|i| ((i * 37 % 101) as f32 - 50.0) / 50.0 * 0.999f32.powi(i))
            .collect();
        let a = PartitionedConvolver::new(256, &ir);
        let b = PartitionedConvolver::new(256, &ir);
        assert!(
            Arc::ptr_eq(&a.h, &b.h),
            "the same response and block: one copy"
        );
        let other = PartitionedConvolver::new(128, &ir);
        assert!(
            !Arc::ptr_eq(&a.h, &other.h),
            "another block size: other spectra"
        );
        let mut changed = ir.clone();
        changed[2999] += 1e-6;
        let c = PartitionedConvolver::new(256, &changed);
        assert!(!Arc::ptr_eq(&a.h, &c.h), "another response: other spectra");
        // the shared one gives the same output as a convolver of its own
        let (mut a, mut c) = (a, PartitionedConvolver::new(256, &ir));
        drop(b);
        let x: Vec<f32> = (0..256).map(|i| (i as f32 * 0.1).sin()).collect();
        let (mut ya, mut yc) = (vec![0.0; 256], vec![0.0; 256]);
        for _ in 0..20 {
            a.process(&x, &mut ya);
            c.process(&x, &mut yc);
            assert_eq!(ya, yc);
        }
        // freed with the last user
        let weak = Arc::downgrade(&a.h);
        drop((a, c));
        assert!(weak.upgrade().is_none());
    }
    use core::f64::consts::PI;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
        }
    }

    fn naive_dft(x: &[f32]) -> (Vec<f64>, Vec<f64>) {
        let n = x.len();
        let mut re = vec![0.0; n / 2 + 1];
        let mut im = vec![0.0; n / 2 + 1];
        for k in 0..=n / 2 {
            for (t, &v) in x.iter().enumerate() {
                let a = -2.0 * PI * (k * t % n) as f64 / n as f64;
                re[k] += v as f64 * a.cos();
                im[k] += v as f64 * a.sin();
            }
        }
        (re, im)
    }

    #[test]
    fn matches_a_direct_dft() {
        let mut rng = Rng(99);
        for n in [4usize, 8, 16, 64, 256] {
            let x: Vec<f32> = (0..n).map(|_| rng.next()).collect();
            let (wr, wi) = naive_dft(&x);
            let mut f = Fft::new(n);
            let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
            f.forward(&x, &mut re, &mut im);
            for k in 0..=n / 2 {
                assert!(
                    (re[k] as f64 - wr[k]).abs() < 2e-4 * (n as f64).sqrt(),
                    "n={n} k={k} re {} vs {}",
                    re[k],
                    wr[k]
                );
                assert!(
                    (im[k] as f64 - wi[k]).abs() < 2e-4 * (n as f64).sqrt(),
                    "n={n} k={k} im"
                );
            }
            assert_eq!((im[0], im[n / 2]), (0.0, 0.0));
        }
    }

    #[test]
    fn known_signals() {
        let n = 1024;
        let mut f = Fft::new(n);
        let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
        // impulse: flat spectrum of 1
        let mut x = vec![0.0f32; n];
        x[0] = 1.0;
        f.forward(&x, &mut re, &mut im);
        assert!(re.iter().all(|&v| (v - 1.0).abs() < 1e-6) && im.iter().all(|&v| v.abs() < 1e-6));
        // constant: all energy in bin 0
        f.forward(&vec![0.5f32; n], &mut re, &mut im);
        assert!((re[0] - 512.0).abs() < 1e-3);
        assert!(re[1..].iter().chain(&im[1..]).all(|&v| v.abs() < 1e-3));
        // cosine on bin 37: n/2 in that bin; sine gives -i n/2
        let c: Vec<f32> = (0..n)
            .map(|t| (2.0 * PI * 37.0 * t as f64 / n as f64).cos() as f32)
            .collect();
        f.forward(&c, &mut re, &mut im);
        assert!((re[37] - n as f32 / 2.0).abs() < 1e-2 && im[37].abs() < 1e-2);
        assert!(
            re.iter()
                .enumerate()
                .all(|(k, &v)| k == 37 || v.abs() < 1e-2)
        );
        let s: Vec<f32> = (0..n)
            .map(|t| (2.0 * PI * 5.0 * t as f64 / n as f64).sin() as f32)
            .collect();
        f.forward(&s, &mut re, &mut im);
        assert!(re[5].abs() < 1e-2 && (im[5] + n as f32 / 2.0).abs() < 1e-2);
        // Nyquist: alternating signs
        let alt: Vec<f32> = (0..n)
            .map(|t| if t % 2 == 0 { 1.0 } else { -1.0 })
            .collect();
        f.forward(&alt, &mut re, &mut im);
        assert!((re[n / 2] - n as f32).abs() < 1e-3);
        // Parseval
        let mut rng = Rng(5);
        let x: Vec<f32> = (0..n).map(|_| rng.next()).collect();
        f.forward(&x, &mut re, &mut im);
        let time: f64 = x.iter().map(|&v| (v * v) as f64).sum();
        let mut freq = (re[0] * re[0]) as f64 + (re[n / 2] * re[n / 2]) as f64;
        for k in 1..n / 2 {
            freq += 2.0 * (re[k] * re[k] + im[k] * im[k]) as f64;
        }
        assert!((freq / n as f64 - time).abs() / time < 1e-4);
    }

    #[test]
    fn inverse_round_trip() {
        let mut rng = Rng(1234);
        for n in [4usize, 16, 128, 1024, 8192] {
            let x: Vec<f32> = (0..n).map(|_| rng.next()).collect();
            let mut f = Fft::new(n);
            let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
            let mut y = vec![0.0; n];
            f.forward(&x, &mut re, &mut im);
            f.inverse(&re, &im, &mut y);
            let worst = x
                .iter()
                .zip(&y)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(worst < 2e-5, "n={n}: {worst}");
        }
    }

    fn direct(x: &[f32], h: &[f32]) -> Vec<f32> {
        (0..x.len())
            .map(|n| {
                (0..h.len().min(n + 1))
                    .map(|k| h[k] as f64 * x[n - k] as f64)
                    .sum::<f64>() as f32
            })
            .collect()
    }

    #[test]
    fn convolver_matches_direct_convolution() {
        let mut rng = Rng(77);
        for (block, ir_len) in [
            (8usize, 1usize),
            (8, 8),
            (8, 9),
            (16, 100),
            (64, 1000),
            (32, 31),
        ] {
            let h: Vec<f32> = (0..ir_len).map(|_| rng.next() * 0.3).collect();
            let blocks = 12;
            let x: Vec<f32> = (0..block * blocks).map(|_| rng.next()).collect();
            let want = direct(&x, &h);
            let mut c = PartitionedConvolver::new(block, &h);
            assert_eq!(c.partitions(), ir_len.div_ceil(block));
            let mut got = vec![0.0f32; x.len()];
            for (i, o) in x.chunks(block).zip(got.chunks_mut(block)) {
                c.process(i, o);
            }
            let worst = got
                .iter()
                .zip(&want)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(worst < 1e-4, "block {block}, ir {ir_len}: {worst}");
        }
    }

    #[test]
    fn convolver_impulse_response_and_reset() {
        let h: Vec<f32> = (0..50).map(|i| (i as f32 * 0.1).sin()).collect();
        let mut c = PartitionedConvolver::new(16, &h);
        let mut out = vec![0.0f32; 16 * 5];
        let mut imp = vec![0.0f32; 16 * 5];
        imp[0] = 1.0;
        for (i, o) in imp.chunks(16).zip(out.chunks_mut(16)) {
            c.process(i, o);
        }
        for n in 0..80 {
            let want = if n < 50 { h[n] } else { 0.0 };
            assert!((out[n] - want).abs() < 1e-5, "n={n}");
        }
        c.reset();
        let mut o = vec![0.0f32; 16];
        c.process(&[0.0; 16], &mut o);
        assert!(o.iter().all(|&v| v.abs() < 1e-7), "no tail after reset");
        assert_eq!(c.block_size(), 16);
    }

    #[test]
    fn two_stage_matches_direct_convolution() {
        let mut rng = Rng(77);
        for (block, ir_len) in [(4usize, 7usize), (4, 100), (8, 300), (16, 1000)] {
            let ir: Vec<f32> = (0..ir_len).map(|_| rng.next() * 0.5).collect();
            let x: Vec<f32> = (0..block * 60).map(|_| rng.next()).collect();
            let want = direct(&x, &ir);
            let mut c = TwoStageConvolver::new(block, &ir);
            let mut got = vec![0.0f32; x.len()];
            for (i, o) in x.chunks(block).zip(got.chunks_mut(block)) {
                c.process(i, o);
            }
            let worst = want
                .iter()
                .zip(&got)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(worst < 1e-3, "block {block}, IR {ir_len}: {worst}");
        }
    }
}

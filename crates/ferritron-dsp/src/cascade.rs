//! A cascade of double-precision biquads on two lanes (left and right, or any two
//! channels), computed with the *skewed* order (performance guide E-5).
//!
//! A cascade is slow when computed section by section: every sample of a section waits
//! for the previous sample of the same section (about 20 cycles). Here section `k`
//! works on sample `n - k` in step `n`, so the sections of one step are independent and
//! sit side by side in one AVX register: two sections × two lanes per register, three
//! registers (six sections) per pass. The first and last steps of a pass keep the state of
//! the sections whose sample lies outside the block. No latency is added.
//!
//! Three kernels, chosen once at run time ([`BiquadCascade::new`]):
//!
//! - **AVX2 + FMA**: fused multiply-adds. The result may differ from the others in the
//!   last bits (below 1e-13 of full scale in the tests).
//! - **AVX**: the same operations in the same order as [`Biquad64::tick`], so the output
//!   is the same, bit for bit, as running the sections one after the other.
//! - **Scalar**: the sample loop outside, the sections inside (bit for bit the same too).
//!
//! The coefficients of each section and lane may move linearly over the block, from
//! `cur` to `next` (sample `i` of `len` uses `t = (i + 1) / len`, as [`Biquad64::lerp`]).
//! The state is the caller's (`[State64; 2]` per section), so sections can be added,
//! removed or reordered between blocks without losing it. Nothing allocates.

/// The coefficients of one biquad, normalized (`a0 = 1`), Direct Form II Transposed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Biquad64 {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Biquad64 {
    /// Passes the signal unchanged (a zero state stays zero).
    pub const IDENTITY: Biquad64 = Biquad64 {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
    };

    /// One sample through the section.
    #[inline(always)]
    pub fn tick(&self, z: &mut State64, x: f64) -> f64 {
        let y = self.b0 * x + z.z1;
        z.z1 = self.b1 * x - self.a1 * y + z.z2;
        z.z2 = self.b2 * x - self.a2 * y;
        y
    }

    /// `self + (other - self) * t`, coefficient by coefficient.
    #[inline(always)]
    pub fn lerp(&self, o: &Biquad64, t: f64) -> Biquad64 {
        Biquad64 {
            b0: self.b0 + (o.b0 - self.b0) * t,
            b1: self.b1 + (o.b1 - self.b1) * t,
            b2: self.b2 + (o.b2 - self.b2) * t,
            a1: self.a1 + (o.a1 - self.a1) * t,
            a2: self.a2 + (o.a2 - self.a2) * t,
        }
    }
}

/// The state of one section on one lane.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct State64 {
    pub z1: f64,
    pub z2: f64,
}

/// One section of the cascade: its coefficients on both lanes at the start of the block
/// (`cur`) and at its end (`next`; equal to `cur` when they do not move).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CascadeSection {
    pub cur: [Biquad64; 2],
    pub next: [Biquad64; 2],
}

impl CascadeSection {
    /// The same coefficients on both lanes, not moving.
    pub fn both(c: Biquad64) -> Self {
        Self {
            cur: [c; 2],
            next: [c; 2],
        }
    }

    fn moving(&self) -> bool {
        self.cur != self.next
    }
}

/// Which kernel a [`BiquadCascade`] uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CascadeKernel {
    /// The sample loop outside, the sections inside; no SIMD.
    Scalar,
    /// AVX, the scalar arithmetic in the same order (bit for bit the same output).
    Avx,
    /// AVX2 with fused multiply-adds (fastest; the last bits may differ).
    Fma,
}

/// Sections per pass of the SIMD kernels (three registers of two sections).
const PASS: usize = 6;

/// Runs a cascade of [`CascadeSection`]s on two lanes (see the [module docs](self)).
#[derive(Debug, Clone, Copy)]
pub struct BiquadCascade {
    kernel: CascadeKernel,
}

impl Default for BiquadCascade {
    fn default() -> Self {
        Self::new()
    }
}

impl BiquadCascade {
    /// The fastest kernel this CPU runs: FMA, else AVX, else scalar.
    pub fn new() -> Self {
        Self {
            kernel: Self::best(),
        }
    }

    /// A given kernel; a SIMD kernel the CPU lacks falls back to the next one that it has.
    pub fn with_kernel(kernel: CascadeKernel) -> Self {
        let k = match kernel {
            CascadeKernel::Fma if Self::has_fma() => CascadeKernel::Fma,
            CascadeKernel::Fma | CascadeKernel::Avx if Self::has_avx() => CascadeKernel::Avx,
            _ => CascadeKernel::Scalar,
        };
        Self { kernel: k }
    }

    /// The kernel in use.
    pub fn kernel(&self) -> CascadeKernel {
        self.kernel
    }

    fn best() -> CascadeKernel {
        if Self::has_fma() {
            CascadeKernel::Fma
        } else if Self::has_avx() {
            CascadeKernel::Avx
        } else {
            CascadeKernel::Scalar
        }
    }

    fn has_avx() -> bool {
        #[cfg(target_arch = "x86_64")]
        {
            std::arch::is_x86_feature_detected!("avx")
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            false
        }
    }

    fn has_fma() -> bool {
        #[cfg(target_arch = "x86_64")]
        {
            std::arch::is_x86_feature_detected!("avx2")
                && std::arch::is_x86_feature_detected!("fma")
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            false
        }
    }

    /// Runs `sections` in order over `l` and `r` in place (the same length). `state[k]` is
    /// the state of section `k` on the left and right lane. The state is not flushed; values
    /// below the normal range are the caller's to handle (or FTZ, as on audio threads).
    ///
    /// # Panics
    /// When `state` is shorter than `sections` or the lanes differ in length.
    pub fn process(
        &self,
        sections: &[CascadeSection],
        state: &mut [[State64; 2]],
        l: &mut [f64],
        r: &mut [f64],
    ) {
        assert!(state.len() >= sections.len() && l.len() == r.len());
        if sections.is_empty() || l.is_empty() {
            return;
        }
        match self.kernel {
            CascadeKernel::Scalar => scalar(sections, state, l, r),
            #[cfg(target_arch = "x86_64")]
            CascadeKernel::Avx | CascadeKernel::Fma => {
                let fma = self.kernel == CascadeKernel::Fma;
                // Moving coefficients in a short block (a dynamic EQ: every 32 samples): the interpolation
                // positions of every step, made once for all the passes (making them per pass cost as much as
                // the filtering of a 32-sample block).
                let mut quad = [[0.0f64; 4]; x86::QUAD_LEN];
                let quad =
                    if l.len() <= x86::QUAD_BLOCK && sections.iter().any(CascadeSection::moving) {
                        x86::fill_quad(&mut quad, l.len());
                        Some(&quad[..])
                    } else {
                        None
                    };
                for (secs, st) in sections.chunks(PASS).zip(state.chunks_mut(PASS)) {
                    // SAFETY: the kernel was chosen for features the CPU has (`with_kernel`).
                    unsafe {
                        if fma {
                            x86::pass_fma(secs, st, l, r, quad)
                        } else {
                            x86::pass_avx(secs, st, l, r, quad)
                        }
                    }
                }
            }
            #[cfg(not(target_arch = "x86_64"))]
            _ => scalar(sections, state, l, r),
        }
    }
}

/// The scalar kernel: for each sample, every section in turn, both lanes.
fn scalar(sections: &[CascadeSection], state: &mut [[State64; 2]], l: &mut [f64], r: &mut [f64]) {
    let len = l.len() as f64;
    let moving = sections.iter().any(CascadeSection::moving);
    for i in 0..l.len() {
        let (mut x, mut y) = (l[i], r[i]);
        let t = (i + 1) as f64 / len;
        for (s, z) in sections.iter().zip(state.iter_mut()) {
            if moving && s.moving() {
                x = s.cur[0].lerp(&s.next[0], t).tick(&mut z[0], x);
                y = s.cur[1].lerp(&s.next[1], t).tick(&mut z[1], y);
            } else {
                x = s.cur[0].tick(&mut z[0], x);
                y = s.cur[1].tick(&mut z[1], y);
            }
        }
        l[i] = x;
        r[i] = y;
    }
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use super::{Biquad64, CascadeSection, PASS, State64};
    use std::arch::x86_64::*;

    const V: usize = PASS / 2;
    /// Steps of the skew beyond the block (the depth of a pass).
    const DEPTH: usize = 2 * V - 1;
    /// The longest block whose interpolation positions are made once per call ([`fill_quad`]).
    pub(super) const QUAD_BLOCK: usize = 64;
    pub(super) const QUAD_LEN: usize = QUAD_BLOCK + 2 * DEPTH;

    /// The four lanes of the interpolation position `t` for every step and register of a block of `len` samples
    /// (`len <= QUAD_BLOCK`): entry `j + DEPTH` holds [t(j), t(j), t(j - 1), t(j - 1)], with t(j) = (j + 1) / len
    /// (the value the scalar lerp computes) inside the block and 0 outside it. Register i at step n reads
    /// entry n - 2i + DEPTH.
    pub(super) fn fill_quad(quad: &mut [[f64; 4]; QUAD_LEN], len: usize) {
        let mut tdiv = [0.0f64; QUAD_BLOCK];
        for (i, t) in tdiv[..len].iter_mut().enumerate() {
            *t = (i + 1) as f64 / len as f64;
        }
        let t_at = |j: isize| {
            if j >= 0 && (j as usize) < len {
                tdiv[j as usize]
            } else {
                0.0
            }
        };
        for (e, q) in quad[..len + 2 * DEPTH].iter_mut().enumerate() {
            let j = e as isize - DEPTH as isize;
            *q = [t_at(j), t_at(j), t_at(j - 1), t_at(j - 1)];
        }
    }

    /// Lanes of register `i`: [left of section 2i, right of 2i, left of 2i+1, right of 2i+1].
    #[inline(always)]
    unsafe fn pack(
        secs: &[CascadeSection],
        i: usize,
        f: impl Fn(&CascadeSection) -> [Biquad64; 2],
        g: fn(&Biquad64) -> f64,
    ) -> __m256d {
        let id = CascadeSection::both(Biquad64::IDENTITY);
        let a = f(secs.get(2 * i).unwrap_or(&id));
        let b = f(secs.get(2 * i + 1).unwrap_or(&id));
        unsafe { _mm256_set_pd(g(&b[1]), g(&b[0]), g(&a[1]), g(&a[0])) }
    }

    macro_rules! pass {
        ($name:ident, $feat:literal, $fma:expr) => {
            /// One pass over the block for up to six sections of both lanes. `quad`: the interpolation positions
            /// of a short block ([`fill_quad`]), when coefficients move.
            #[target_feature(enable = $feat)]
            pub(super) unsafe fn $name(
                secs: &[CascadeSection],
                st: &mut [[State64; 2]],
                l: &mut [f64],
                r: &mut [f64],
                quad: Option<&[[f64; 4]]>,
            ) {
                unsafe {
                    let n_len = l.len();
                    let len = n_len as f64;
                    let depth = DEPTH;
                    let fields: [fn(&Biquad64) -> f64; 5] =
                        [|c| c.b0, |c| c.b1, |c| c.b2, |c| c.a1, |c| c.a2];
                    let co: [[__m256d; 5]; V] =
                        std::array::from_fn(|i| fields.map(|g| pack(secs, i, |s| s.cur, g)));
                    // Moving registers: the end coefficients too.
                    let mov: [bool; V] = std::array::from_fn(|i| {
                        secs.get(2 * i).is_some_and(CascadeSection::moving)
                            || secs.get(2 * i + 1).is_some_and(CascadeSection::moving)
                    });
                    let end: [[__m256d; 5]; V] = std::array::from_fn(|i| {
                        if mov[i] {
                            fields.map(|g| pack(secs, i, |s| s.next, g))
                        } else {
                            co[i]
                        }
                    });
                    let lane = |k: usize, f: fn(&State64) -> f64| -> [f64; 2] {
                        st.get(k)
                            .filter(|_| k < secs.len())
                            .map_or([0.0; 2], |z| [f(&z[0]), f(&z[1])])
                    };
                    let load = |i: usize, f: fn(&State64) -> f64| {
                        let (a, b) = (lane(2 * i, f), lane(2 * i + 1, f));
                        _mm256_set_pd(b[1], b[0], a[1], a[0])
                    };
                    let mut z1: [__m256d; V] = std::array::from_fn(|i| load(i, |z| z.z1));
                    let mut z2: [__m256d; V] = std::array::from_fn(|i| load(i, |z| z.z2));
                    let mut y: [__m256d; V] = [_mm256_setzero_pd(); V];
                    // Moving registers: `next - cur` once per pass (the value the lerp computes every step).
                    let delta: [[__m256d; 5]; V] = std::array::from_fn(|i| {
                        if mov[i] {
                            std::array::from_fn(|f| _mm256_sub_pd(end[i][f], co[i][f]))
                        } else {
                            [_mm256_setzero_pd(); 5]
                        }
                    });
                    // Short blocks: the positions come from the caller's table (one load per step and register);
                    // longer blocks divide per step (moving coefficients usually come in short blocks).
                    let quad: &[[f64; 4]] = match quad {
                        Some(q) if q.len() >= n_len + 2 * depth => q,
                        _ => &[],
                    };
                    let use_quad = !quad.is_empty();
                    for n in 0..n_len + depth {
                        let xin = if n < n_len {
                            _mm_set_pd(r[n], l[n])
                        } else {
                            _mm_setzero_pd()
                        };
                        let fast = n >= depth && n < n_len;
                        let mut i = V;
                        // Downwards, so each register still sees the outputs of the previous step.
                        while i > 0 {
                            i -= 1;
                            let x = if i == 0 {
                                _mm256_insertf128_pd(
                                    _mm256_castpd128_pd256(xin),
                                    _mm256_castpd256_pd128(y[0]),
                                    1,
                                )
                            } else {
                                _mm256_permute2f128_pd(y[i - 1], y[i], 0x21)
                            };
                            let [mut b0, mut b1, mut b2, mut a1, mut a2] = co[i];
                            if mov[i] {
                                // Section 2i is at sample n - 2i, section 2i+1 at n - 2i - 1:
                                // t = (sample + 1) / len, the values the scalar lerp computes
                                // (divided once per pass, not once per step).
                                let t = if use_quad {
                                    _mm256_loadu_pd(quad[n + depth - 2 * i].as_ptr())
                                } else {
                                    let ts = |k: usize| {
                                        if k > n || n - k >= n_len {
                                            0.0
                                        } else {
                                            ((n - k) + 1) as f64 / len
                                        }
                                    };
                                    let (t0, t1) = (ts(2 * i), ts(2 * i + 1));
                                    _mm256_set_pd(t1, t1, t0, t0)
                                };
                                let d = delta[i];
                                // `cur + (next - cur) t`: in the AVX kernel the same operations as `Biquad64::lerp`;
                                // the FMA kernel fuses the last two.
                                let lerp = |a: __m256d, d: __m256d| {
                                    if $fma {
                                        _mm256_fmadd_pd(d, t, a)
                                    } else {
                                        _mm256_add_pd(a, _mm256_mul_pd(d, t))
                                    }
                                };
                                b0 = lerp(b0, d[0]);
                                b1 = lerp(b1, d[1]);
                                b2 = lerp(b2, d[2]);
                                a1 = lerp(a1, d[3]);
                                a2 = lerp(a2, d[4]);
                            }
                            let (yy, n1, n2);
                            if $fma {
                                yy = _mm256_fmadd_pd(b0, x, z1[i]);
                                n1 = _mm256_fnmadd_pd(a1, yy, _mm256_fmadd_pd(b1, x, z2[i]));
                                n2 = _mm256_fnmadd_pd(a2, yy, _mm256_mul_pd(b2, x));
                            } else {
                                // The same operations in the same order as `Biquad64::tick`.
                                yy = _mm256_add_pd(_mm256_mul_pd(b0, x), z1[i]);
                                n1 = _mm256_add_pd(
                                    _mm256_sub_pd(_mm256_mul_pd(b1, x), _mm256_mul_pd(a1, yy)),
                                    z2[i],
                                );
                                n2 = _mm256_sub_pd(_mm256_mul_pd(b2, x), _mm256_mul_pd(a2, yy));
                            }
                            if fast {
                                z1[i] = n1;
                                z2[i] = n2;
                            } else {
                                let on = |k: usize| -> i64 {
                                    if k <= n && n - k < n_len { -1 } else { 0 }
                                };
                                let (lo, hi) = (on(2 * i), on(2 * i + 1));
                                let m = _mm256_castsi256_pd(_mm256_set_epi64x(hi, hi, lo, lo));
                                z1[i] = _mm256_blendv_pd(z1[i], n1, m);
                                z2[i] = _mm256_blendv_pd(z2[i], n2, m);
                            }
                            y[i] = yy;
                        }
                        if n >= depth {
                            let out = _mm256_extractf128_pd(y[V - 1], 1);
                            l[n - depth] = _mm_cvtsd_f64(out);
                            r[n - depth] = _mm_cvtsd_f64(_mm_unpackhi_pd(out, out));
                        }
                    }
                    let mut a = [0.0f64; 4];
                    let mut b = [0.0f64; 4];
                    for i in 0..V {
                        _mm256_storeu_pd(a.as_mut_ptr(), z1[i]);
                        _mm256_storeu_pd(b.as_mut_ptr(), z2[i]);
                        for half in 0..2 {
                            let k = 2 * i + half;
                            if k < secs.len() {
                                st[k][0] = State64 {
                                    z1: a[2 * half],
                                    z2: b[2 * half],
                                };
                                st[k][1] = State64 {
                                    z1: a[2 * half + 1],
                                    z2: b[2 * half + 1],
                                };
                            }
                        }
                    }
                }
            }
        };
    }

    pass!(pass_avx, "avx", false);
    pass!(pass_fma, "avx2,fma", true);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bell(f: f64, g: f64, q: f64, fs: f64) -> Biquad64 {
        let a = 10f64.powf(g / 40.0);
        let w0 = 2.0 * std::f64::consts::PI * f / fs;
        let (c, alpha) = (w0.cos(), w0.sin() / (2.0 * q));
        let a0 = 1.0 + alpha / a;
        Biquad64 {
            b0: (1.0 + alpha * a) / a0,
            b1: -2.0 * c / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: -2.0 * c / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }

    fn noise(n: usize, seed: u64) -> Vec<f64> {
        let mut x = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (0..n)
            .map(|_| {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ((x >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * 0.5
            })
            .collect()
    }

    /// Section after section, one lane at a time: the reference.
    fn reference(
        sections: &[CascadeSection],
        state: &mut [[State64; 2]],
        l: &mut [f64],
        r: &mut [f64],
    ) {
        let len = l.len() as f64;
        for (k, s) in sections.iter().enumerate() {
            for (lane, x) in [&mut *l, &mut *r].into_iter().enumerate() {
                let z = &mut state[k][lane];
                for (i, v) in x.iter_mut().enumerate() {
                    let c = if s.moving() {
                        s.cur[lane].lerp(&s.next[lane], (i + 1) as f64 / len)
                    } else {
                        s.cur[lane]
                    };
                    *v = c.tick(z, *v);
                }
            }
        }
    }

    /// `n` sections; every third one moves, every fourth one acts on the left lane only.
    fn sections(n: usize, moving: bool) -> Vec<CascadeSection> {
        (0..n)
            .map(|i| {
                let f = 40.0 * 1.27f64.powi(i as i32 + 1); // 51 Hz .. 12 kHz for 24 sections
                let c = bell(
                    f,
                    if i % 2 == 0 { 4.0 } else { -3.0 },
                    0.7 + 0.1 * i as f64,
                    48_000.0,
                );
                let mut s = CascadeSection::both(c);
                if i % 4 == 3 {
                    s.cur[1] = Biquad64::IDENTITY;
                    s.next[1] = Biquad64::IDENTITY;
                }
                if moving && i % 3 == 0 {
                    s.next = [bell(f * 1.1, 6.0, 0.9, 48_000.0); 2];
                }
                s
            })
            .collect()
    }

    fn run_both(kernel: CascadeKernel, n: usize, len: usize, moving: bool, states: bool) -> f64 {
        let secs = sections(n, moving);
        let cascade = BiquadCascade::with_kernel(kernel);
        let (mut st_a, mut st_b) = (
            vec![[State64::default(); 2]; n],
            vec![[State64::default(); 2]; n],
        );
        let mut worst = 0.0f64;
        // Several blocks, so the state carries over.
        for block in 0..5 {
            let (l0, r0) = (noise(len, 2 * block + 1), noise(len, 2 * block + 2));
            let (mut la, mut ra, mut lb, mut rb) = (l0.clone(), r0.clone(), l0.clone(), r0.clone());
            reference(&secs, &mut st_a, &mut la, &mut ra);
            cascade.process(&secs, &mut st_b, &mut lb, &mut rb);
            for (x, y) in la.iter().chain(&ra).zip(lb.iter().chain(&rb)) {
                worst = worst.max((x - y).abs());
            }
            if states {
                for (a, b) in st_a.iter().flatten().zip(st_b.iter().flatten()) {
                    worst = worst.max((a.z1 - b.z1).abs()).max((a.z2 - b.z2).abs());
                }
            }
        }
        worst
    }

    #[test]
    fn avx_and_scalar_are_bit_for_bit_the_reference() {
        for kernel in [CascadeKernel::Scalar, CascadeKernel::Avx] {
            for n in [1, 2, 5, 6, 7, 13, 24] {
                for len in [1, 7, 32, 512] {
                    for moving in [false, true] {
                        let d = run_both(kernel, n, len, moving, true);
                        assert_eq!(
                            d, 0.0,
                            "{kernel:?} {n} sections, {len} samples, moving {moving}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn fma_output_is_within_1e_12() {
        // The input is noise of 0.25 peak; the guide allows 1e-12 for the FMA kernel.
        let mut worst = 0.0f64;
        for n in [1, 6, 7, 24] {
            for len in [7, 32, 512] {
                for moving in [false, true] {
                    let d = run_both(CascadeKernel::Fma, n, len, moving, false);
                    assert!(
                        d < 1e-12,
                        "{n} sections, {len} samples, moving {moving}: {d:e}"
                    );
                    worst = worst.max(d);
                }
            }
        }
        println!("largest FMA difference: {worst:e}");
    }
}

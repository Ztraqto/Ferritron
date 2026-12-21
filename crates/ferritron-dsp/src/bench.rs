//! S8 micro-benchmarks (X7 of the 2.0 plan): ns per sample for every part.
//!
//! `cargo test --release -p ferritron-dsp s8 -- --ignored --nocapture`
//!
//! The numbers depend on the machine and are only meaningful from a release build. The
//! test checks nothing but that the work was done (finite results); it prints a table.

use crate::fastmath;
use crate::*;
use std::hint::black_box;
use std::time::Instant;

const BLOCK: usize = 512;

/// Best of 5 runs, in ns per sample.
fn measure(mut f: impl FnMut()) -> f64 {
    let reps = 400;
    f(); // warm-up
    (0..5)
        .map(|_| {
            let t = Instant::now();
            for _ in 0..reps {
                f();
            }
            t.elapsed().as_secs_f64() * 1e9 / (reps * BLOCK) as f64
        })
        .fold(f64::MAX, f64::min)
}

fn signal(n: usize) -> Vec<f32> {
    let mut s = 0x1234_5678u32;
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s >> 8) as f32 / (1 << 24) as f32 * 1.8 - 0.9
        })
        .collect()
}

#[test]
#[ignore]
fn s8_micro_benchmarks() {
    let input = signal(BLOCK);
    let mut buf = input.clone();
    let mut rows: Vec<(String, f64)> = Vec::new();
    let mut add = |name: &str, v: f64| rows.push((name.to_string(), v));

    // smoothing
    for (n, kind) in [
        ("Smoother linear", SmoothKind::Linear),
        ("Smoother log", SmoothKind::Log),
        ("Smoother exp", SmoothKind::Exp),
    ] {
        let mut s = Smoother::new(kind, 1.0);
        s.set_time_constant(100.0);
        let mut flip = false;
        add(
            n,
            measure(|| {
                flip = !flip;
                s.set_target(if flip { 2.0 } else { 1.0 }, BLOCK as u32);
                s.fill(black_box(&mut buf));
            }),
        );
    }

    // filters
    let c = design::peaking(48_000.0, 1000.0, 1.0, 6.0);
    let mut bq = Biquad::new(&c);
    add(
        "Biquad (1 filter)",
        measure(|| {
            buf.copy_from_slice(&input);
            bq.process_block(black_box(&mut buf));
        }),
    );
    let mut x4 = BiquadX4::new(&[c; 4]);
    let mut b4: Vec<Vec<f32>> = (0..4).map(|_| input.clone()).collect();
    add(
        "BiquadX4 (4 filters, per filter-sample)",
        measure(|| {
            let [a, b, c2, d] = &mut b4[..] else {
                unreachable!()
            };
            x4.process_block(black_box([a, b, c2, d]));
        }) / 4.0,
    );
    let mut x8 = BiquadX8::new(&[c; 8]);
    let mut inter = signal(BLOCK * 8);
    add(
        if x8.uses_avx2() {
            "BiquadX8 AVX2 (8 filters, per filter-sample)"
        } else {
            "BiquadX8 portable (per filter-sample)"
        },
        measure(|| {
            x8.process_interleaved(black_box(&mut inter));
        }) / 8.0,
    );
    let mut x8p = BiquadX8::with_isa(&[c; 8], Isa::Scalar);
    add(
        "BiquadX8 portable path (per filter-sample)",
        measure(|| {
            x8p.process_interleaved(black_box(&mut inter));
        }) / 8.0,
    );

    // delay, sliding, hold, fade
    let mut dl = DelayLine::new(2048);
    add(
        "DelayLine integer",
        measure(|| {
            for s in buf.iter_mut() {
                *s = dl.process(*s, 1000);
            }
            black_box(&buf);
        }),
    );
    add(
        "DelayLine fractional",
        measure(|| {
            for s in buf.iter_mut() {
                *s = dl.process_frac(*s, 1000.37);
            }
            black_box(&buf);
        }),
    );
    let mut sm = SlidingMax::new(64);
    add(
        "SlidingMax (window 64)",
        measure(|| {
            for s in buf.iter_mut() {
                *s = sm.push(*s);
            }
            black_box(&buf);
        }),
    );
    let mut ph = PeakHold::new(100, 4800.0);
    add(
        "PeakHold",
        measure(|| {
            for s in buf.iter_mut() {
                *s = ph.process(*s);
            }
            black_box(&buf);
        }),
    );
    let mut la = Lookahead::new(64);
    add(
        "Lookahead",
        measure(|| {
            for s in buf.iter_mut() {
                *s = la.process(*s, s.abs()).1;
            }
            black_box(&buf);
        }),
    );
    let mut out = vec![0.0f32; BLOCK];
    for (n, law) in [
        ("Crossfade linear (at rest)", FadeLaw::Linear),
        ("Crossfade equal power (at rest)", FadeLaw::EqualPower),
    ] {
        let mut cf = Crossfade::new(law, 0.3);
        add(
            n,
            measure(|| cf.process_block(black_box(&input), black_box(&input), &mut out)),
        );
    }
    let mut cf = Crossfade::new(FadeLaw::Linear, 0.0);
    let mut up = false;
    add(
        "Crossfade linear (ramping)",
        measure(|| {
            up = !up;
            cf.set_target(if up { 1.0 } else { 0.0 }, BLOCK as u32);
            cf.process_block(black_box(&input), black_box(&input), &mut out);
        }),
    );

    // math, tables, shapers, dither
    macro_rules! per_sample {
        ($name:expr, $f:expr) => {
            add(
                $name,
                measure(|| {
                    for (o, &x) in out.iter_mut().zip(input.iter()) {
                        *o = $f(black_box(x));
                    }
                    black_box(&out);
                }),
            );
        };
    }
    per_sample!("fastmath::log2", |x: f32| fastmath::log2(x.abs() + 0.01));
    per_sample!("std f32::log2 (reference)", |x: f32| (x.abs() + 0.01)
        .log2());
    per_sample!("fastmath::exp2", |x: f32| fastmath::exp2(x * 8.0));
    per_sample!("std f32::exp2 (reference)", |x: f32| (x * 8.0).exp2());
    per_sample!("fastmath::db_to_gain", |x: f32| fastmath::db_to_gain(
        x * 40.0
    ));
    per_sample!("fastmath::gain_to_db", |x: f32| fastmath::gain_to_db(
        x.abs() + 0.01
    ));
    per_sample!("fastmath::tanh", fastmath::tanh);
    per_sample!("std f32::tanh (reference)", |x: f32| (x * 3.0).tanh());
    let lut = Lut::new(-1.0, 1.0, 1024, |x| x.sin());
    per_sample!("Lut (1024)", |x: f32| lut.get(x));
    for (n, k) in [
        ("Shaper tanh (block, 4 lanes)", ShaperKind::Tanh),
        ("Shaper atan (block, 4 lanes)", ShaperKind::Atan),
        ("Shaper poly2 (block, 4 lanes)", ShaperKind::Poly2),
        ("Shaper poly3 (block, 4 lanes)", ShaperKind::Poly3),
        ("Shaper algebraic (block, 4 lanes)", ShaperKind::Algebraic),
    ] {
        let sh = Shaper::new(k);
        add(
            n,
            measure(|| {
                buf.copy_from_slice(&input);
                sh.process_block(black_box(&mut buf));
            }),
        );
    }
    let sh = Shaper::new(ShaperKind::Tanh);
    per_sample!("Shaper tanh (scalar)", |x: f32| sh.shape(x));
    let mut dither = Dither::new(1, 16);
    per_sample!("Dither TPDF quantize", |x: f32| dither.quantize(x));

    // 24 filters as three BiquadX8 groups: one by one, and stepped together (E-4)
    {
        let cs: [Coefs; 8] =
            core::array::from_fn(|i| design::peaking(48_000.0, 200.0 * (i + 1) as f64, 1.0, 3.0));
        let mut one: Vec<BiquadX8> = (0..3).map(|_| BiquadX8::new(&cs)).collect();
        let mut many = one.clone();
        let src: Vec<f32> = signal(8 * BLOCK);
        let mut bufs: Vec<Vec<f32>> = (0..3).map(|_| src.clone()).collect();
        add(
            "BiquadX8 x3 one by one (per filter-sample)",
            measure(|| {
                for (f, b) in one.iter_mut().zip(bufs.iter_mut()) {
                    b.copy_from_slice(&src);
                    f.process_interleaved(black_box(b));
                }
            }) / 24.0,
        );
        add(
            "BiquadX8 x3 process_interleaved_many (per filter-sample)",
            measure(|| {
                for b in bufs.iter_mut() {
                    b.copy_from_slice(&src);
                }
                let mut refs: Vec<&mut [f32]> = bufs.iter_mut().map(|v| v.as_mut_slice()).collect();
                BiquadX8::process_interleaved_many(&mut many, black_box(&mut refs));
            }) / 24.0,
        );
    }

    // double-precision cascade, skewed (E-5): per biquad, stereo
    for n in [6usize, 24] {
        let secs: Vec<CascadeSection> = (0..n)
            .map(|i| {
                CascadeSection::both(Biquad64 {
                    b0: 1.01,
                    b1: -1.9 + 0.001 * i as f64,
                    b2: 0.9,
                    a1: -1.9 + 0.001 * i as f64,
                    a2: 0.91,
                })
            })
            .collect();
        for kernel in [
            CascadeKernel::Fma,
            CascadeKernel::Avx,
            CascadeKernel::Scalar,
        ] {
            let c = BiquadCascade::with_kernel(kernel);
            let mut st = vec![[State64::default(); 2]; n];
            let x: Vec<f64> = input.iter().map(|&v| f64::from(v)).collect();
            let (mut l, mut r) = (x.clone(), x.clone());
            let t = measure(|| {
                l.copy_from_slice(&x);
                r.copy_from_slice(&x);
                c.process(black_box(&secs), &mut st, &mut l, &mut r);
            });
            add(
                &format!(
                    "BiquadCascade {n} sections {:?} (per biquad, 2 lanes)",
                    c.kernel()
                ),
                t / (2 * n) as f64,
            );
        }
    }
    // the same with the coefficients moving in 32-sample blocks (a dynamic EQ designs every 32 samples)
    for n in [6usize, 24] {
        let secs: Vec<CascadeSection> = (0..n)
            .map(|i| {
                let a = Biquad64 {
                    b0: 1.01,
                    b1: -1.9 + 0.001 * i as f64,
                    b2: 0.9,
                    a1: -1.9 + 0.001 * i as f64,
                    a2: 0.91,
                };
                let b = Biquad64 {
                    b0: 1.02,
                    b1: -1.89 + 0.001 * i as f64,
                    b2: 0.89,
                    a1: -1.89 + 0.001 * i as f64,
                    a2: 0.905,
                };
                CascadeSection {
                    cur: [a; 2],
                    next: [b; 2],
                }
            })
            .collect();
        for kernel in [
            CascadeKernel::Fma,
            CascadeKernel::Avx,
            CascadeKernel::Scalar,
        ] {
            let c = BiquadCascade::with_kernel(kernel);
            let mut st = vec![[State64::default(); 2]; n];
            let x: Vec<f64> = input.iter().map(|&v| f64::from(v)).collect();
            let (mut l, mut r) = (x.clone(), x.clone());
            let t = measure(|| {
                l.copy_from_slice(&x);
                r.copy_from_slice(&x);
                for (lc, rc) in l.chunks_mut(32).zip(r.chunks_mut(32)) {
                    c.process(black_box(&secs), &mut st, lc, rc);
                }
            });
            add(
                &format!(
                    "BiquadCascade {n} sections moving, 32-sample blocks {:?} (per biquad, 2 lanes)",
                    c.kernel()
                ),
                t / (2 * n) as f64,
            );
        }
    }

    // frequency domain
    for n in [256usize, 1024, 4096] {
        let mut f = Fft::new(n);
        let x = signal(n);
        let (mut re, mut im) = (vec![0.0f32; n / 2 + 1], vec![0.0f32; n / 2 + 1]);
        let mut y = vec![0.0f32; n];
        let t = measure(|| {
            f.forward(black_box(&x), &mut re, &mut im);
            f.inverse(&re, &im, &mut y);
        }) * BLOCK as f64
            / n as f64;
        add(&format!("Fft {n} forward+inverse"), t / 2.0);
        // The same with realfft (rustfft, AVX/FMA chosen at run time) for comparison (A-6).
        let mut planner = realfft::RealFftPlanner::<f32>::new();
        let (fwd, inv) = (planner.plan_fft_forward(n), planner.plan_fft_inverse(n));
        let (mut xin, mut spec, mut yout) = (x.clone(), fwd.make_output_vec(), vec![0.0f32; n]);
        let (mut sf, mut si) = (fwd.make_scratch_vec(), inv.make_scratch_vec());
        let t = measure(|| {
            xin.copy_from_slice(black_box(&x));
            let _ = fwd.process_with_scratch(&mut xin, &mut spec, &mut sf);
            let _ = inv.process_with_scratch(&mut spec, &mut yout, &mut si);
        }) * BLOCK as f64
            / n as f64;
        add(&format!("realfft {n} forward+inverse (reference)"), t / 2.0);
    }
    for (block, ir_len) in [(128usize, 2048usize), (512, 48_000)] {
        let ir = signal(ir_len);
        let mut c = PartitionedConvolver::new(block, &ir);
        let x = signal(block);
        let mut y = vec![0.0f32; block];
        let t = measure(|| c.process(black_box(&x), &mut y)) * BLOCK as f64 / block as f64;
        add(
            &format!("PartitionedConvolver block {block}, IR {ir_len}"),
            t,
        );
        let mut c2 = TwoStageConvolver::new(block, &ir);
        let t = measure(|| c2.process(black_box(&x), &mut y)) * BLOCK as f64 / block as f64;
        add(
            &format!("TwoStageConvolver block {block}, IR {ir_len} (E-6)"),
            t,
        );
    }
    for factor in [2usize, 4, 8, 16] {
        let mut os = Oversampler::new(factor, BLOCK);
        let mut hi = vec![0.0f32; BLOCK * factor];
        let mut back = vec![0.0f32; BLOCK];
        add(
            &format!("Oversampler {factor}x up+down (per host sample)"),
            measure(|| {
                os.upsample(black_box(&input), &mut hi);
                os.downsample(&hi, &mut back);
            }),
        );
    }
    black_box((&buf, &out, &b4, &inter));

    println!(
        "\nS8 micro-benchmarks, {BLOCK}-sample blocks, ISA in use: {:?}",
        isa()
    );
    for (name, v) in &rows {
        assert!(v.is_finite() && *v > 0.0, "{name}");
        println!("{name:<52} {v:>9.3} ns/sample");
    }
}

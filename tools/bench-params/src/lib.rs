//! Framework costs that grow with the number of parameters (performance guide,
//! phase A). The plugin has 650 unsmoothed parameters, the size of Athena-QX,
//! and a worker whose `tick` does nothing.
//!
//! ```bash
//! cargo test --release -p ferritron-bench-params -- --ignored --nocapture --test-threads=1
//! ```
//!
//! - **S10**: `process` of a plugin that does nothing (s1), the same calling
//!   `ctx.any_changed()`, dense automation of 8 parameters (s2), silence (s6).
//! - **S13**: `settings.get` with and without a file, with and without a held handle.
//! - **S14**: one worker round (`tick` empty, nothing changed), 1 and 100 instances.
//! - **Keys**: `InstanceHandle::value(key)` for the first, middle and last key.
//!
//! Each value is the quietest of 10 parts of the measurement (other programs
//! only ever add time).

use ferritron::prelude::*;
use std::cell::Cell;

thread_local! {
    /// When set, `process` asks `ctx.any_changed()` every block.
    static ASK_CHANGED: Cell<bool> = const { Cell::new(false) };
    static CHANGED: Cell<u64> = const { Cell::new(0) };
}

#[derive(Default)]
pub struct Many;

#[ferritron::plugin(worker = Idle)]
impl Process for Many {
    fn process(&mut self, ctx: &mut Context) {
        if ASK_CHANGED.with(Cell::get) && ctx.any_changed() {
            CHANGED.with(|c| c.set(c.get() + 1));
        }
    }
}

/// A worker with nothing to do. It counts its `tick` calls; `WANTS_TICK` is what it answers
/// to `wants_tick` (true, the default, for the S14 measurement).
pub struct Idle;

pub static TICKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub static WANTS_TICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

impl ferritron::Worker for Idle {
    type Plugin = Many;
    fn new(_: &mut ferritron::WorkerContext<'_, Many>) -> Self {
        Idle
    }
    fn tick(&mut self, _: &mut ferritron::WorkerContext<'_, Many>) {
        TICKS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    fn wants_tick(&self) -> bool {
        WANTS_TICK.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritron::testing::Harness;
    use std::hint::black_box;
    use std::time::{Duration, Instant};

    const PARTS: usize = 10;

    /// The quietest of `PARTS` parts of `reps` calls each, per call.
    fn best(reps: usize, mut f: impl FnMut()) -> Duration {
        let mut best = Duration::MAX;
        for _ in 0..PARTS {
            let t = Instant::now();
            for _ in 0..reps {
                f();
            }
            best = best.min(t.elapsed());
        }
        best / reps as u32
    }

    fn line(name: &str, d: Duration) {
        println!("{name:<60} {:>10.3} us", d.as_secs_f64() * 1e6);
    }

    #[test]
    fn keys_and_indices_agree() {
        let mut h = Harness::<Many>::new(48_000.0, 512);
        h.set_param("p649", 5.0);
        h.set_param("p007", -2.0);
        let inst = h.instance().clone();
        for i in 0..650 {
            assert_eq!(inst.index_of(&format!("p{i:03}")), Some(i));
        }
        assert_eq!(inst.index_of("nope"), None);
        assert_eq!(inst.value_at(649), Some(5.0));
        assert_eq!(inst.value("p007"), Some(-2.0));
        assert_eq!(inst.value_at(650), None);
        assert!((inst.normalized_at(649).unwrap() - 17.0 / 24.0).abs() < 1e-12);
    }

    /// PM-1, PM-2: 650 parameters take 8 bytes each, and the change bits one bit each per reader.
    #[test]
    fn memory_with_650_parameters() {
        let h = Harness::<Many>::new(48_000.0, 512);
        let m = h.memory_report();
        println!(
            "params {} B, seen {} B, smoothing {} B",
            m.params, m.seen, m.smoothing
        );
        assert!(m.params <= 650 * 8 + 64, "params {} B", m.params);
        assert!(m.seen <= 11 * 8, "seen {} B", m.seen);
        assert_eq!(m.smoothing, 0, "nothing is smoothed");
    }

    #[test]
    fn a_worker_that_wants_no_tick_runs_only_on_changes() {
        use std::sync::atomic::Ordering::SeqCst;
        WANTS_TICK.store(false, SeqCst);
        let mut h = Harness::<Many>::new(48_000.0, 512);
        h.run_workers();
        h.run_workers();
        let quiet = TICKS.load(SeqCst);
        for _ in 0..5 {
            h.run_workers();
        }
        assert_eq!(TICKS.load(SeqCst), quiet, "no change, no tick");
        h.set_param("p100", 1.0);
        h.run_workers();
        assert!(TICKS.load(SeqCst) > quiet, "a change calls tick");
        WANTS_TICK.store(true, SeqCst);
    }

    #[test]
    #[ignore]
    fn s10_many_parameters() {
        const BLOCK: usize = 512;
        let mut h = Harness::<Many>::new(48_000.0, BLOCK);
        let src: Vec<f32> = (0..BLOCK)
            .map(|i| ((i * 7919) % 1000) as f32 / 4000.0 - 0.125)
            .collect();
        let (mut l, mut r) = (src.clone(), src.clone());
        for _ in 0..50 {
            h.process(&mut [&mut l, &mut r]);
        }
        line(
            "S10 s1  process, 650 params, 512 samples, no change",
            best(2000, || {
                l.copy_from_slice(&src);
                r.copy_from_slice(&src);
                h.process(&mut [&mut l, &mut r]);
            }),
        );
        ASK_CHANGED.with(|a| a.set(true));
        line(
            "S10 s1 + ctx.any_changed() every block, no change",
            best(2000, || {
                l.copy_from_slice(&src);
                r.copy_from_slice(&src);
                h.process(&mut [&mut l, &mut r]);
            }),
        );
        // Plan 3.2: one parameter moving every block, with the plugin asking what changed.
        let events = [
            h.param_event(0, "p325", 1.0),
            h.param_event(0, "p325", -1.0),
        ];
        let mut flip = 0;
        line(
            "S10 s1 + ctx.any_changed(), 1 param moves every block",
            best(2000, || {
                l.copy_from_slice(&src);
                r.copy_from_slice(&src);
                flip ^= 1;
                h.process_events(&mut [&mut l, &mut r], &events[flip..=flip]);
            }),
        );
        ASK_CHANGED.with(|a| a.set(false));
        let keys: Vec<String> = (0..8).map(|i| format!("p{:03}", i * 80)).collect();
        // Only `process` is timed: scheduling the points looks the keys up by name.
        let mut parts = Vec::new();
        for _ in 0..PARTS {
            let mut spent = Duration::ZERO;
            for _ in 0..100 {
                for i in 0..BLOCK as u32 {
                    for (k, key) in keys.iter().enumerate() {
                        h.automate(i, key, if (i as usize + k) % 2 == 0 { 3.0 } else { -3.0 });
                    }
                }
                l.copy_from_slice(&src);
                r.copy_from_slice(&src);
                let t = Instant::now();
                h.process(&mut [&mut l, &mut r]);
                spent += t.elapsed();
            }
            parts.push(spent / 100);
        }
        line(
            "S10 s2  dense automation of 8 params (4096 points)",
            parts.into_iter().min().unwrap(),
        );
        let (mut zl, mut zr) = (vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]);
        for _ in 0..400 {
            h.process(&mut [&mut zl, &mut zr]);
        }
        line(
            "S10 s6  silence (asleep)",
            best(2000, || {
                h.process(&mut [&mut zl, &mut zr]);
            }),
        );
        black_box(CHANGED.with(Cell::get));
    }

    #[test]
    #[ignore]
    fn s13_settings() {
        let dir =
            std::env::temp_dir().join(format!("ferritron-bench-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // SAFETY: set before any settings are opened in this test process.
        unsafe { std::env::set_var("FERRITRON_SETTINGS_DIR", &dir) };
        let none = ferritron::settings_for("dev.ferritron.bench.none");
        line(
            "S13 settings.get, no file, handle held",
            best(2000, || {
                black_box(none.get("k"));
            }),
        );
        line(
            "S13 settings.get, no file, new handle each time",
            best(2000, || {
                black_box(ferritron::settings_for("dev.ferritron.bench.none2").get("k"));
            }),
        );
        let with = ferritron::settings_for("dev.ferritron.bench.file");
        with.set("k", 1.5);
        line(
            "S13 settings.get, file, handle held",
            best(2000, || {
                black_box(with.get("k"));
            }),
        );
        drop(with);
        line(
            "S13 settings.get, file, new handle each time",
            best(2000, || {
                black_box(ferritron::settings_for("dev.ferritron.bench.file").get("k"));
            }),
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore]
    fn s14_worker_rounds() {
        for count in [1usize, 100] {
            let hs: Vec<Harness<Many>> = (0..count)
                .map(|_| Harness::<Many>::new(48_000.0, 512))
                .collect();
            hs[0].run_workers();
            let d = best(200, || hs[0].run_workers());
            line(
                &format!("S14 one worker round, {count} instance(s), per instance"),
                d / count as u32,
            );
        }
    }

    /// S11: the editors' check for moved parameters, with nothing moved (650 parameters).
    /// The GPU editor makes it every frame period (16 ms), the web editor every refresh (33 ms);
    /// both use `ParamWatch` over the host's `get_param`.
    #[test]
    #[ignore]
    fn s11_editor_check() {
        let ui = ferritron::gpu_view::Ui::for_tests::<Many>(480.0, 240.0);
        let mut watch = ui.param_watch();
        let mut moved = 0;
        line(
            "S11 editor check, 650 params, nothing moved",
            best(10_000, || {
                moved += usize::from(ui.params_changed(&mut watch));
            }),
        );
        assert_eq!(moved, 0);
    }

    #[test]
    #[ignore]
    fn keys_by_name() {
        let h = Harness::<Many>::new(48_000.0, 512);
        let inst = h.instance();
        for key in ["p000", "p325", "p649"] {
            line(
                &format!("InstanceHandle::value({key:?})"),
                best(20_000, || {
                    black_box(inst.value(black_box(key)));
                }),
            );
        }
        let last = inst.index_of("p649").unwrap();
        line(
            "InstanceHandle::value_at(index of \"p649\")",
            best(20_000, || {
                black_box(inst.value_at(black_box(last)));
            }),
        );
        let all: Vec<String> = (0..650).map(|i| format!("p{i:03}")).collect();
        line(
            "InstanceHandle::value of every key (a preset save)",
            best(20, || {
                for k in &all {
                    black_box(inst.value(k));
                }
            }),
        );
    }
}

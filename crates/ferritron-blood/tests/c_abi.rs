//! Builds Blood plugins and drives them through the C ABI, as the format adapters do.
//! Without a Blood compiler there is nothing to test, and the tests say so.
//!
//! `cargo test --release -p ferritron-blood -- --ignored --nocapture bench` measures them; with
//! `FERRITRON_BENCH_ALSO=a.vst3;b.vst3` (plugin binaries) it measures those with the same calls.

use ferritron_core::abi::{self, Event, ParamInfoC, ParamPoint, ParamQueue, PluginApi};
use ferritron_core::transport::TransportC;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Builds the package in `dir` (from this crate's folder) and loads its table.
fn load(dir: &str, name: &str) -> Option<&'static PluginApi> {
    // Tests run at once: one build (and one loading) at a time.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(blood) = ferritron_blood::compiler() else {
        println!("no Blood compiler: not tested");
        return None;
    };
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
    let library = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("{name}{}", std::env::consts::DLL_SUFFIX));
    static BUILT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    let mut built = BUILT.lock().unwrap();
    if !built.contains(&library) {
        // A concurrent bundle may be compiling the example in place.
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        std::fs::create_dir_all(&dir).unwrap();
        for file in ["package.blood", "plugin.blood"] {
            std::fs::copy(source.join(file), dir.join(file)).unwrap();
        }
        ferritron_blood::write_binding(&dir).unwrap();
        ferritron_blood::compile(&blood, &dir, &library, None).unwrap_or_else(|e| panic!("{e}"));
        built.push(library.clone());
    }
    Some(table(&library))
}

/// The table of a library, which stays loaded.
fn table(library: &Path) -> &'static PluginApi {
    // SAFETY: a Ferritron plugin; the entry point is the C ABI's.
    unsafe {
        let library = Box::leak(Box::new(libloading::Library::new(library).unwrap()));
        let entry: libloading::Symbol<unsafe extern "C" fn() -> *const PluginApi> =
            library.get(b"ferritron_plugin_entry").unwrap();
        let api = entry().as_ref().expect("a table");
        assert_eq!(entry(), api as *const _, "always the same table");
        assert_eq!(api.abi_version, abi::ABI_VERSION);
        assert_eq!(api.struct_size as usize, size_of::<PluginApi>());
        api
    }
}

#[derive(Default)]
struct Block<'a> {
    events: &'a [Event],
    /// (key, points)
    queues: &'a [(&'a str, &'a [(u32, f64)])],
    sidechain: &'a [&'a [f32]],
    transport: Option<TransportC>,
    offline: bool,
}

struct Plugin {
    api: &'static PluginApi,
    instance: *mut c_void,
}

fn id(key: &str) -> u32 {
    ferritron_manifest::param_id(key)
}

// SAFETY (all of it): an instance of the table it came from, and arrays that live as long as the
// call; the C ABI's rules.
impl Plugin {
    fn new(api: &'static PluginApi, sample_rate: f64) -> Self {
        let instance = unsafe { (api.create)() };
        assert!(!instance.is_null());
        let p = Self { api, instance };
        assert!(p.activate(sample_rate));
        p
    }
    fn activate(&self, sample_rate: f64) -> bool {
        unsafe { (self.api.activate)(self.instance, sample_rate, 48_000) }
    }
    fn set(&self, key: &str, plain: f64) {
        unsafe {
            let normalized = (self.api.to_normalized)(id(key), plain);
            assert!((self.api.set_param)(self.instance, id(key), normalized));
        }
    }
    fn get(&self, key: &str) -> f64 {
        unsafe { (self.api.to_plain)(id(key), (self.api.get_param)(self.instance, id(key))) }
    }
    fn process(&self, channels: &mut [&mut [f32]], block: Block) -> bool {
        let frames = channels[0].len() as u32;
        let channels: Vec<*mut f32> = channels.iter_mut().map(|c| c.as_mut_ptr()).collect();
        let points: Vec<Vec<ParamPoint>> = block
            .queues
            .iter()
            .map(|(_, points)| {
                let point = |&(offset, normalized)| ParamPoint {
                    offset,
                    reserved: 0,
                    normalized,
                };
                points.iter().map(point).collect()
            })
            .collect();
        let queues: Vec<ParamQueue> = block
            .queues
            .iter()
            .zip(&points)
            .map(|((key, _), points)| ParamQueue {
                id: id(key),
                count: points.len() as u32,
                points: points.as_ptr(),
            })
            .collect();
        let sidechain: Vec<*const f32> = block.sidechain.iter().map(|c| c.as_ptr()).collect();
        let mut data = abi::ProcessData::new(
            channels.as_ptr(),
            channels.len() as u32,
            frames,
            block.events.as_ptr(),
            block.events.len() as u32,
            std::ptr::null(),
        );
        data.queues = queues.as_ptr();
        data.num_queues = queues.len() as u32;
        data.sidechain = sidechain.as_ptr();
        data.num_sidechain = sidechain.len() as u32;
        data.transport = block.transport.as_ref().map_or(std::ptr::null(), |t| t);
        if block.offline {
            data.flags |= abi::PROCESS_OFFLINE;
        }
        unsafe { (self.api.process)(self.instance, &data) }.ok()
    }
    fn save(&self) -> Vec<u8> {
        unsafe {
            let size = (self.api.save_state)(self.instance, std::ptr::null_mut(), 0);
            let mut state = vec![0; size as usize];
            assert_eq!(
                (self.api.save_state)(self.instance, state.as_mut_ptr(), size),
                size
            );
            state
        }
    }
    fn load(&self, state: &[u8]) -> bool {
        unsafe { (self.api.load_state)(self.instance, state.as_ptr(), state.len() as u32) }
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        unsafe { (self.api.destroy)(self.instance) }
    }
}

fn gain() -> Option<&'static PluginApi> {
    load("../../examples/blood-gain/blood", "gain")
}
fn synth() -> Option<&'static PluginApi> {
    load("../../examples/blood-synth/blood", "synth")
}
fn probe() -> Option<&'static PluginApi> {
    load("tests/probe", "probe")
}

#[test]
fn metadata_and_parameters_are_those_of_the_rust_core() {
    let Some(api) = gain() else { return };
    unsafe {
        let info = &*api.info;
        assert_eq!(info.id.to_str(), Some("dev.ferritron.examples.blood-gain"));
        assert_eq!(info.name.to_str(), Some("Ferritron Blood Gain"));
        assert_eq!(info.version.to_str(), Some("0.1.0"));
        assert_eq!(
            info.class_id,
            ferritron_manifest::class_id("dev.ferritron.examples.blood-gain")
        );
        assert_eq!((info.min_channels, info.max_channels), (1, 2));

        assert_eq!((api.param_count)(), 3);
        let of = |i| {
            let mut p = std::mem::MaybeUninit::<ParamInfoC>::uninit();
            assert!((api.param_info)(i, p.as_mut_ptr()));
            p.assume_init()
        };
        let p = of(0);
        assert_eq!((p.id, p.step_count, p.flags), (id("gain"), 0, 0));
        assert_eq!(
            (p.name.to_str(), p.unit.to_str()),
            (Some("Gain"), Some("dB"))
        );
        assert!((p.default_normalized - 60.0 / 72.0).abs() < 1e-12);
        assert_eq!(p.name.ptr, of(0).name.ptr, "texts are kept once");
        let p = of(2);
        assert_eq!(
            (p.id, p.step_count, p.flags),
            (id("ferritron.bypass"), 1, 2)
        );
        assert!(!(api.param_info)(
            3,
            std::mem::MaybeUninit::uninit().as_mut_ptr()
        ));
        assert!(!(api.param_info)(0, std::ptr::null_mut()));

        let text = |key, normalized, cap| {
            let mut buf = [0u8; 32];
            let n = (api.format_param)(id(key), normalized, buf.as_mut_ptr(), cap);
            String::from_utf8(buf[..n as usize].to_vec()).unwrap()
        };
        assert_eq!(text("gain", 0.0, 32), "-60.00");
        assert_eq!(text("gain", 0.5, 32), "-24.00");
        assert_eq!(text("gain", 0.83, 32), "-0.24");
        assert_eq!(text("gain", 0.0, 3), "-60");
        assert_eq!(text("invert", 1.0, 32), "1");
        assert_eq!(text("ferritron.bypass", 1.0, 32), "On");
        assert_eq!((api.format_param)(12345, 0.0, [0u8; 8].as_mut_ptr(), 8), -1);
        let parse = |key, text: &'static str| {
            let mut v = -1.0;
            (api.parse_param)(id(key), abi::FerritronStr::new(text), &mut v).then_some(v)
        };
        assert_eq!(parse("gain", " -24.0 dB"), Some(0.5));
        assert_eq!(parse("gain", "+12"), Some(1.0));
        assert_eq!(parse("gain", "loud"), None);
        assert_eq!(parse("ferritron.bypass", "on"), Some(1.0));

        assert!((api.get_extension)(c"ferritron.view.v1".as_ptr()).is_null());
        assert!((api.get_extension)(c"ferritron.latency.v12".as_ptr()).is_null());
        assert!((api.get_extension)(std::ptr::null()).is_null());
        let latency = abi::EXT_LATENCY.as_ptr();
        assert_eq!((api.get_extension)(latency), (api.get_extension)(latency));
    }
}

#[test]
fn smoothing_matches_the_core() {
    use ferritron_core::{testing::Harness, *};
    use std::sync::{OnceLock, atomic::AtomicU64};
    struct Params(SmoothedFloatParam, ParamChanges);
    impl Default for Params {
        fn default() -> Self {
            Self(SmoothedFloatParam::new(0.0), ParamChanges::new(1))
        }
    }
    impl ParamSet for Params {
        fn infos() -> &'static [ParamInfo] {
            &[ParamInfo {
                id: 7,
                key: "level",
                name: "Level",
                unit: "",
                kind: ParamKind::Float { min: 0.0, max: 1.0 },
                default: 0.0,
                scale: ParamScale::Linear,
                text: None,
            }]
        }
        fn cell(&self, _: usize) -> &ParamCell {
            self.0.cell()
        }
        fn changes(&self) -> &ParamChanges {
            &self.1
        }
        fn index_of(id: u32) -> Option<usize> {
            (id == 7).then_some(0)
        }
        fn smoothing(_: usize) -> Option<Smoothing> {
            Some(Smoothing {
                seconds: 0.01,
                kind: 0,
            })
        }
        fn shown(&self, _: usize) -> Option<&AtomicU64> {
            Some(self.0.shown())
        }
    }
    #[derive(Default)]
    struct Reference;
    impl __private::PluginMeta for Reference {
        const INFO: &'static PluginInfo = &PluginInfo {
            id: "dev.ferritron.tests.blood-ramp",
            name: "Ramp",
            vendor: "Ztraqto",
            version: "1",
            url: "",
            email: "",
            kind: PluginKind::Effect,
            class_id: [0; 16],
            isolation: isolation::Isolation::Guarded,
            process: isolation::ProcessOptions::DEFAULT,
            vst3_subcategories: "",
            clap_features: "",
            vst2_id: 0,
            audio: AudioConfig::DEFAULT,
        };
        fn localized() -> &'static i18n::Localized {
            static L: OnceLock<i18n::Localized> = OnceLock::new();
            L.get_or_init(|| i18n::Localized::new(Self::INFO.id, Params::infos(), &[]))
        }
    }
    impl Process for Reference {
        type Params = Params;
        fn process(&mut self, ctx: &mut Context<Params>) {
            let mut out = [0.0; 1024];
            let n = ctx.io().frames();
            ctx.ramp(&ctx.params().0, &mut out[..n]);
            ctx.io().channel_mut(0).copy_from_slice(&out[..n]);
        }
    }
    let Some(api) = probe() else { return };
    let p = Plugin::new(api, 48_000.0);
    p.set("listen", 1.0);
    p.set("level", 0.25);
    let state = p.save();
    let mut core = Harness::<Reference>::new(48_000.0, 1024);
    core.set_param("level", 0.25);
    let mut expected = [1.0; 800];
    for (a, b, target) in [(0, 17, 0.25), (17, 217, 1.0), (217, 800, 0.0)] {
        core.set_param("level", target);
        assert!(core.process(&mut [&mut expected[a..b]]));
    }
    let mut left = [0.0; 800];
    let mut right = [0.0; 800];
    assert!(p.process(
        &mut [&mut left[..300], &mut right[..300]],
        Block {
            queues: &[("level", &[(17, 1.0), (217, 0.0)])],
            ..Default::default()
        }
    ));
    assert_eq!(p.get("level"), 0.0);
    assert!(p.process(&mut [&mut left[300..], &mut right[300..]], Block::default()));
    for (i, (a, b)) in left.iter().zip(expected).enumerate() {
        assert!((a - b).abs() < 1e-6, "sample {i}: {a} vs {b}");
    }
    for i in [0, 17, 217, 300] {
        assert_eq!(right[i], left[i]);
    }
    p.set("level", 0.75);
    unsafe { (api.reset)(p.instance) };
    assert!(p.process(&mut [&mut left, &mut right], Block::default()));
    assert_eq!(left, [0.75; 800]);
    assert!(p.load(&state));
    assert!(p.process(&mut [&mut left, &mut right], Block::default()));
    assert_eq!(left, [0.25; 800]);
    assert!(p.activate(44_100.0));
    assert!(p.process(
        &mut [&mut left, &mut right],
        Block {
            queues: &[("level", &[(0, 1.0)])],
            ..Default::default()
        }
    ));
    assert_eq!(left[0], 0.25);
    assert!(left[440] < 1.0);
    assert_eq!(left[441], 1.0);
}

#[test]
fn choices_and_log_scale() {
    use ferritron_core::{ParamInfo, ParamKind, ParamScale};
    let Some(api) = probe() else { return };
    let reference = ParamInfo {
        id: id("freq"),
        key: "freq",
        name: "Frequency",
        unit: "",
        kind: ParamKind::Float {
            min: 20.0,
            max: 20_000.0,
        },
        default: 20.0,
        scale: ParamScale::Log,
        text: None,
    };
    unsafe {
        let mut info = std::mem::MaybeUninit::uninit();
        assert!((api.param_info)(0, info.as_mut_ptr()));
        let info = info.assume_init();
        assert_eq!((info.flags, info.step_count), (1, 4));
        for (j, label) in ["Report", "Trap", "Reset", "Sidechain", "Allocate"]
            .into_iter()
            .enumerate()
        {
            let n = j as f64 / 4.0;
            let mut buf = [0; 32];
            let len = (api.format_param)(info.id, n, buf.as_mut_ptr(), 32);
            assert_eq!(&buf[..len as usize], label.as_bytes());
            let mut parsed = -1.0;
            assert!((api.parse_param)(
                info.id,
                abi::FerritronStr::new(label),
                &mut parsed
            ));
            assert_eq!(parsed, n);
        }
        assert!(!(api.parse_param)(
            info.id,
            abi::FerritronStr::new("Tra"),
            &mut 0.0
        ));
        for n in [-0.1, 0.0, 0.125, 0.5, 0.9, 1.0, 1.1] {
            let v = reference.denormalize(n);
            assert!(((api.to_plain)(reference.id, n) - v).abs() < 1e-10 * v);
            assert!(((api.to_normalized)(reference.id, v) - reference.normalize(v)).abs() < 1e-10);
        }
    }
}

#[test]
fn midi_across_splits_and_tail_including_latency() {
    let Some(api) = probe() else { return };
    let p = Plugin::new(api, 48_000.0);
    p.set("listen", 1.0);
    unsafe {
        assert_ne!((*api.info).audio_flags & abi::AUDIO_MIDI_INPUT, 0);
        let ext = (api.get_extension)(abi::EXT_SLEEP.as_ptr()).cast::<abi::SleepApi>();
        assert!(!ext.is_null());
        assert_eq!(((*ext).tail)(p.instance), 24_048);
        assert!(p.activate(44_100.0));
        assert_eq!(((*ext).tail)(p.instance), 22_094);
    }
    let mut expected = [0.0; 64];
    let events = [(0, 0xb0), (15, 0xe0), (16, 0xd0), (32, 0xa0), (63, 0xc0)].map(|(i, status)| {
        expected[i] = (u32::from(status) * 65536 + 3 * 4096 + 7 * 128 + 13) as f32;
        Event::midi(i as u32, status, 3, 7, 13)
    });
    let mut right = [0.0; 64];
    assert!(p.process(
        &mut [&mut [0.0; 64], &mut right],
        Block {
            events: &events,
            queues: &[("freq", &[(16, 0.1), (32, 0.9)])],
            ..Default::default()
        }
    ));
    assert_eq!(right, expected);
}

#[test]
fn gain_automation_and_bypass_are_exact() {
    let Some(api) = gain() else { return };
    let p = Plugin::new(api, 48_000.0);
    let run = |p: &Plugin, block| {
        let (mut l, mut r) = (vec![1.0f32; 256], vec![0.5f32; 256]);
        assert!(p.process(&mut [&mut l, &mut r], block));
        (l, r)
    };
    assert_eq!(run(&p, Block::default()), (vec![1.0; 256], vec![0.5; 256]));
    p.set("gain", -20.0);
    p.set("invert", 1.0);
    let (l, r) = run(&p, Block::default());
    assert!(l.iter().all(|s| (s + 0.1).abs() < 1e-6), "{}", l[0]);
    assert!(r.iter().all(|s| (s + 0.05).abs() < 1e-6), "{}", r[0]);

    // Two queues, in time order at exact samples; a change past the block counts for the next.
    p.set("gain", 0.0);
    p.set("invert", 0.0);
    let queues: &[(&str, &[(u32, f64)])] = &[
        ("invert", &[(37, 1.0), (200, 0.0), (256, 1.0)]),
        ("gain", &[(100, 0.0), (101, 60.0 / 72.0)]),
    ];
    let (l, _) = run(
        &p,
        Block {
            queues,
            ..Default::default()
        },
    );
    for (i, s) in l.iter().enumerate() {
        let want = match i {
            0..37 => 1.0,
            100 => -0.001,
            37..200 => -1.0,
            _ => 1.0,
        };
        assert!((s - want).abs() < 1e-6, "{i}: {s}");
    }
    assert_eq!(p.get("invert"), 1.0);

    // The bypass is automatable too.
    let queues: &[(&str, &[(u32, f64)])] = &[("ferritron.bypass", &[(128, 1.0)])];
    let (l, _) = run(
        &p,
        Block {
            queues,
            ..Default::default()
        },
    );
    assert!(l[..128].iter().all(|s| (s + 1.0).abs() < 1e-6));
    assert!(l[128..].iter().all(|s| *s == 1.0));

    // Mono, and an empty block.
    p.set("ferritron.bypass", 0.0);
    let mut mono = vec![1.0f32; 100];
    assert!(p.process(&mut [&mut mono], Block::default()));
    assert!(mono.iter().all(|s| (s + 1.0).abs() < 1e-6));
    assert!(p.process(&mut [&mut [], &mut []], Block::default()));
}

#[test]
fn state_round_trips_and_instances_are_separate() {
    let Some(api) = gain() else { return };
    let (a, b) = (Plugin::new(api, 48_000.0), Plugin::new(api, 44_100.0));
    a.set("gain", -30.0);
    a.set("invert", 1.0);
    assert_eq!((b.get("gain"), b.get("invert")), (0.0, 0.0));
    let state = a.save();
    assert!(b.load(&state));
    assert!((b.get("gain") + 30.0).abs() < 1e-9);
    assert_eq!(b.get("invert"), 1.0);

    // Pre-smoothing FRTB state containing just the normalized gain.
    let mut legacy = b"FRTB\x01\0\0\0".to_vec();
    legacy.extend(id("gain").to_le_bytes());
    legacy.extend(0.5f64.to_le_bytes());
    assert!(b.load(&legacy));
    assert_eq!(b.get("gain"), -24.0);

    // Broken states change nothing; parameters that are gone are skipped.
    b.set("invert", 0.0);
    assert!(!b.load(&state[..state.len() - 1]));
    assert!(!b.load(b"FRTSxxxxxxxx"));
    assert_eq!(b.get("invert"), 0.0);
    let mut other = state.clone();
    other[8..12].copy_from_slice(&7u32.to_le_bytes());
    b.set("gain", 6.0);
    assert!(b.load(&other));
    assert!((b.get("gain") - 6.0).abs() < 1e-9);
    assert_eq!(b.get("invert"), 1.0);
}

#[test]
fn a_host_thread_changes_parameters_while_audio_runs() {
    let Some(api) = gain() else { return };
    let p = Plugin::new(api, 48_000.0);
    let instance = p.instance as usize;
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut i = 0u32;
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                i += 1;
                let on = (i & 1) as f64;
                let p = instance as *mut c_void;
                // SAFETY: both may be called from any thread while the instance lives.
                unsafe {
                    assert!((api.set_param)(p, id("invert"), on));
                    assert_eq!((api.get_param)(p, id("invert")), on);
                }
            }
        });
        for _ in 0..20_000 {
            let mut l = [1.0f32; 64];
            assert!(p.process(&mut [&mut l], Block::default()));
            assert!(l.iter().all(|s| *s == l[0]) && l[0].abs() == 1.0);
        }
        done.store(true, std::sync::atomic::Ordering::Relaxed);
    });
}

#[test]
fn latency_transport_and_sidechain_arrive() {
    let Some(api) = probe() else { return };
    let p = Plugin::new(api, 44_100.0);
    let ext = unsafe { (api.get_extension)(abi::EXT_LATENCY.as_ptr()) } as *const abi::LatencyApi;
    assert_eq!(unsafe { ((*ext).get)(p.instance) }, 44);
    assert_ne!(unsafe { (*api.info).audio_flags } & abi::AUDIO_SIDECHAIN, 0);

    let (mut l, mut r) = (vec![0.0f32; 64], vec![0.0f32; 64]);
    assert!(p.process(&mut [&mut l, &mut r], Block::default()));
    assert_eq!(
        l[..11],
        [
            64.0, 44_100.0, 120.0, 0.0, 0.0, 0.0, 4.0, 4.0, 0.0, 0.0, 0.0
        ]
    );

    // The stretch after a change is further on in the song.
    // FERRITRON_TRANSPORT_*: tempo, time signature, playing, position, bar start, samples.
    let transport = Some(TransportC {
        flags: 1 | 1 << 1 | 1 << 2 | 1 << 4 | 1 << 5 | 1 << 6,
        numerator: 7,
        denominator: 8,
        tempo: 90.0,
        position_beats: 10.0,
        bar_start_beats: 7.0,
        position_samples: -512,
        ..Default::default()
    });
    let (a, b) = (
        vec![3.0f32; 64],
        (0..64).map(|i| i as f32).collect::<Vec<_>>(),
    );
    let queues: &[(&str, &[(u32, f64)])] = &[("mode", &[(32, 0.0)])];
    let sidechain: &[&[f32]] = &[&a, &b];
    let block = || Block {
        queues,
        transport,
        sidechain,
        offline: true,
        ..Default::default()
    };
    assert!(p.process(&mut [&mut l, &mut r], block()));
    assert_eq!(
        l[..11],
        [
            32.0, 44_100.0, 90.0, 10.0, 7.0, -512.0, 7.0, 8.0, 1.0, 1.0, 2.0
        ]
    );
    let beats = 10.0 + 32.0 * 90.0 / (60.0 * 44_100.0);
    assert!((l[32 + 3] as f64 - beats).abs() < 1e-5, "{}", l[35]);
    assert_eq!(l[32 + 5], -480.0);

    p.set("mode", 3.0);
    assert!(p.process(
        &mut [&mut l, &mut r],
        Block {
            queues: &[],
            ..block()
        }
    ));
    assert_eq!((&l, &r), (&a, &b));
}

#[test]
fn a_trap_silences_one_instance_until_it_is_activated_again() {
    let Some(api) = probe() else { return };
    let (p, other) = (Plugin::new(api, 48_000.0), Plugin::new(api, 48_000.0));
    let silent = |p: &Plugin| {
        let (mut l, mut r) = (vec![1.0f32; 64], vec![1.0f32; 64]);
        let ok = p.process(&mut [&mut l, &mut r], Block::default());
        assert!(ok || l.iter().chain(&r).all(|s| *s == 0.0));
        !ok
    };
    assert!(!silent(&p));
    p.set("mode", 1.0);
    assert!(silent(&p));
    p.set("mode", 0.0);
    assert!(silent(&p), "it stays silent");
    assert!(!silent(&other));
    assert!(p.activate(48_000.0));
    assert!(!silent(&p));

    // In `reset`, and in `Plugin.new`.
    p.set("mode", 2.0);
    assert!(!silent(&p));
    unsafe { (api.reset)(p.instance) };
    assert!(silent(&p));
    assert!(!p.activate(1.0));
    assert!(silent(&p));
    assert!(p.activate(48_000.0));
    assert!(!silent(&p));
    // Never activated.
    let fresh = Plugin {
        api,
        instance: unsafe { (api.create)() },
    };
    assert!(silent(&fresh));
}

#[test]
fn process_does_not_allocate() {
    let Some(api) = probe() else { return };
    let p = Plugin::new(api, 48_000.0);
    // Sample 12: the allocations Blood counted on this thread so far.
    let count = |events: &[Event], mode: f64| {
        let (mut l, mut r) = (vec![0.0f32; 128], vec![0.0f32; 128]);
        let queues: &[(&str, &[(u32, f64)])] = &[
            ("mode", &[(64, mode / 4.0)]),
            ("level", &[(0, 1.0), (64, 0.0)]),
        ];
        assert!(p.process(
            &mut [&mut l, &mut r],
            Block {
                events,
                queues,
                ..Default::default()
            }
        ));
        l[64 + 12]
    };
    let note = Event::note(3, true, 60, 0, 1.0, -1);
    let midi = Event::midi(64, 0xb0, 0, 7, 127);
    let before = count(&[note, midi], 0.0);
    for _ in 0..100 {
        count(&[note, midi], 0.0);
    }
    assert_eq!(count(&[note], 0.0), before);
    assert!(count(&[note], 4.0) > before, "an allocation is seen");
}

#[test]
fn notes_sound_at_their_sample_in_tune_and_reset_clears_them() {
    let Some(api) = synth() else { return };
    assert_eq!(unsafe { (*api.info).kind }, 1);
    let p = Plugin::new(api, 48_000.0);
    unsafe {
        let ext = (api.get_extension)(abi::EXT_SLEEP.as_ptr()).cast::<abi::SleepApi>();
        assert!(!ext.is_null());
        assert_eq!(((*ext).tail)(p.instance), abi::TAIL_UNKNOWN);
    }
    p.set("volume", 0.0);
    let render = |frames: usize, events: &[Event], queues: &[(&str, &[(u32, f64)])]| {
        let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        let block = Block {
            events,
            queues,
            ..Default::default()
        };
        assert!(p.process(&mut [&mut l, &mut r], block));
        assert_eq!(l, r);
        l
    };
    // The note is after a split of the block: its offset counts from there.
    let on = Event::note(100, true, 69, 0, 1.0, -1);
    let out = render(48_000, &[on], &[("release", &[(60, 0.04)])]);
    assert!(out[..=100].iter().all(|s| *s == 0.0));
    assert!(out[101] != 0.0, "starts exactly at its offset");
    let cycles = out.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    assert!((438..=441).contains(&cycles), "~440 Hz, got {cycles}");
    let peak = out.iter().fold(0.0f32, |a, s| a.max(s.abs()));
    assert!((0.99..=1.0).contains(&peak), "{peak}");

    let out = render(48_000, &[Event::note(0, false, 69, 0, 0.0, -1)], &[]);
    assert!(out[..4_000].iter().any(|s| *s != 0.0));
    assert!(out[12_000..].iter().all(|s| *s == 0.0));
    let bent = render(
        48_000,
        &[
            Event::note(0, true, 69, 0, 1.0, -1),
            Event::midi(0, 0xe0, 1, 0, 0),
            Event::midi(24_000, 0xe0, 0, 127, 127),
        ],
        &[],
    );
    let count = |s: &[f32]| s.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    assert!((219..=221).contains(&count(&bent[..24_000])));
    assert!((246..=248).contains(&count(&bent[24_000..])));
    unsafe { (api.reset)(p.instance) };

    // More notes than voices; then reset, and the bypass of an instrument is silence.
    let chord: Vec<Event> = (0..20)
        .map(|k| Event::note(0, true, 60 + k, 0, 0.5, -1))
        .collect();
    let peak = render(48_000, &chord, &[])
        .iter()
        .fold(0.0f32, |a, s| a.max(s.abs()));
    assert!(peak > 1.0 && peak <= 8.0, "{peak}");
    unsafe { (api.reset)(p.instance) };
    assert!(render(4_800, &[], &[]).iter().all(|s| *s == 0.0));
    render(4_800, &chord, &[]);
    p.set("ferritron.bypass", 1.0);
    let mut l = vec![1.0f32; 64];
    assert!(p.process(&mut [&mut l], Block::default()));
    assert!(l.iter().all(|s| *s == 0.0));

    // The held chord does not come back after it: its note-offs may have been missed.
    p.set("ferritron.bypass", 0.0);
    assert!(render(4_800, &[], &[]).iter().all(|s| *s == 0.0));
    // Within one block too: sound, silence, and only the new note.
    let queues: &[(&str, &[(u32, f64)])] = &[("ferritron.bypass", &[(1_000, 1.0), (2_000, 0.0)])];
    let out = render(
        4_800,
        &[chord[0], Event::note(3_000, true, 69, 0, 1.0, -1)],
        queues,
    );
    assert!(out[..1_000].iter().any(|s| *s != 0.0));
    assert!(out[1_000..=3_000].iter().all(|s| *s == 0.0));
    assert!(out[3_001..].iter().any(|s| *s != 0.0));
}

/// Mean and median time of one `process` call.
#[test]
#[ignore]
fn bench() {
    let also = std::env::var("FERRITRON_BENCH_ALSO").unwrap_or_default();
    let mut plugins = Vec::new();
    for (name, api) in [("blood gain", gain()), ("blood synth", synth())] {
        plugins.extend(api.map(|api| (name.to_string(), api)));
    }
    for path in also.split(';').filter(|p| !p.is_empty()) {
        plugins.push((
            path.rsplit('/').next().unwrap().into(),
            table(Path::new(path)),
        ));
    }
    // Interleaved, so that the computer's other work falls on all of them.
    for _ in 0..3 {
        for (name, api) in &plugins {
            let synth = unsafe { (*api.info).kind } == 1;
            let p = Plugin::new(api, 48_000.0);
            for frames in [64usize, 512] {
                let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
                if synth {
                    unsafe { (api.reset)(p.instance) };
                    let chord: Vec<Event> = (0..16)
                        .map(|k| Event::note(0, true, 48 + k, 0, 0.5, -1))
                        .collect();
                    let block = Block {
                        events: &chord,
                        ..Default::default()
                    };
                    assert!(p.process(&mut [&mut l, &mut r], block));
                }
                let channels = [l.as_mut_ptr(), r.as_mut_ptr()];
                let data = abi::ProcessData::new(
                    channels.as_ptr(),
                    2,
                    frames as u32,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                );
                let rounds = if synth { 4_000 } else { 200_000 };
                let mut times = Vec::with_capacity(rounds);
                for _ in 0..rounds {
                    // Not silence: Rust plugins sleep on it.
                    if !synth {
                        l.fill(0.5);
                        r.fill(0.5);
                    }
                    let start = std::time::Instant::now();
                    let result = unsafe { (api.process)(p.instance, &data) };
                    times.push(start.elapsed().as_nanos() as u64);
                    assert!(result.ok());
                }
                assert!(l.iter().any(|s| *s != 0.0));
                times.sort_unstable();
                println!(
                    "BENCH {name}: {frames} frames, mean {} ns, median {} ns",
                    times.iter().sum::<u64>() / rounds as u64,
                    times[rounds / 2]
                );
            }
        }
    }
}

#[test]
fn sine_accuracy() {
    let Some(api) = synth() else { return };
    let p = Plugin::new(api, 48_000.0);
    p.set("volume", 0.0);
    let mut l = vec![0.0f32; 48_000];
    let mut r = l.clone();
    let block = Block {
        events: &[Event::note(0, true, 69, 0, 1.0, -1)],
        ..Default::default()
    };
    assert!(p.process(&mut [&mut l, &mut r], block));
    // One coherent period of the sampled 440 Hz tone (11 cycles), past attack.
    let samples = &l[1200..2400];
    let phase = |i: usize| std::f64::consts::TAU * 11.0 * i as f64 / 1200.0;
    let error = samples
        .iter()
        .enumerate()
        .map(|(i, &x)| (f64::from(x) - phase(i).sin()).abs())
        .fold(0.0, f64::max);
    let power = |h: usize| {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &x) in samples.iter().enumerate() {
            let (s, c) = phase(i * h).sin_cos();
            re += f64::from(x) * c;
            im += f64::from(x) * s;
        }
        re * re + im * im
    };
    let thd = 10.0 * ((2..=54).map(power).sum::<f64>() / power(1)).log10();
    println!("max error {error:e}, THD {thd:.2} dB");
    assert!(error < 1e-6 && thd < -120.0);
}

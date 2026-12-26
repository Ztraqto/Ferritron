# Ferritron: guide for AI agents

How to go from a clean checkout to a working **VST3 / CLAP / LV2 / AU / AUv3 /
AAX / ARA 2** plugin, standalone app, Android app or **WAM** (web) with Ferritron. For details, the README is the reference ([README.en.md](README.en.md) in English,
[README.md](README.md) in Japanese) and
[docs/architecture.md](docs/architecture.md) (Japanese) is the design document.

Ferritron is a Rust audio plugin framework. A plugin is two files: a **project
file** (`<name>.ferritroject`, TOML) that declares everything static, and a **Rust
`lib.rs`** that implements `process`. The macro `#[ferritron::plugin]` generates
the typed parameters, stable parameter IDs and the VST3/CLAP entry points from
the project file.

**Version: 3.0.0** (3.0.0 Experimental 1, on the `experimental` branch; `main` has 2.5.0 Alpha 8; all crates share it; history in [CHANGELOG.en.md](CHANGELOG.en.md)).
3.0 has no breaking changes from 2.5, but a pin of `"2.x"` must become `"3.0.0"` (`docs/migration-3.0.md`). 2.5 has none from 2.2 (see `docs/migration-2.5.md`), 2.2 none from 2.1 (`docs/migration-2.2.md`), and 2.1 none from 2.0 (`docs/migration-2.1.md`).
**Ferritron 1.4.x and older are deprecated**: new plugins and fixes target 2.5.0 or 3.0.0; do not start
work against an older version, and move existing plugins up (see `docs/migration-2.0.md` and
"Moving up from 1.4.x" in the CHANGELOG: `Context` fields became methods, automation is
applied per control period, the C ABI is v2, the built-in bypass crossfades).
When you develop against Ferritron, state the version you target and pin it:
`ferritron = { path = "...", version = "3.0.0" }`. `ferritron::VERSION` and
`cargo ferritron --version` report the version in use.

**Current state (read first):** [release/plans/ferritron-2.5-status.md](release/plans/ferritron-2.5-status.md) says which branch holds the latest 2.5.0, what is verified and what is not ([2.2](release/plans/ferritron-2.2-status.md), [2.1](release/plans/ferritron-2.1-status.md) and [2.0](release/plans/ferritron-2.0-status.md) have the earlier history).

## 1. Prerequisites

- Rust 1.99+ (workspace `rust-version`), MSVC toolchain on Windows (Visual
  Studio Build Tools provide the C++17 compiler).
- **Plugin-format SDKs are never bundled and must not be committed.** The user
  gets them and accepts their licenses, by hand or with
  `cargo ferritron sdk fetch <id>` (it shows the license and asks; never pass
  `--accept-license` for the user). `cargo ferritron sdk status` shows where
  each SDK is found. Builds find SDKs by one rule (`ferritron_build::sdk`): a
  version pinned in the project file's `[sdk]`, else `source` in `sdk.toml`
  (`auto` default: the environment variable, else Ferritron's SDK folder
  `C:\Ferritron\SDK` / `~/Ferritron/SDK`, `<root>/<id>/<version>`), else the
  build stops and lists where it looked. The environment variables:

| Variable | Needed for | Folder to point at | Source |
|---|---|---|---|
| `VST3_SDK_DIR` | VST3 (default) | the one containing `pluginterfaces/` | Steinberg VST3 SDK |
| `CLAP_SDK_DIR` | CLAP (default) | the one containing `include/clap/clap.h` | github.com/free-audio/clap |
| `VST2_SDK_DIR` | VST 2 (feature `vst2`, off by default) | the one containing `pluginterfaces/vst2.x` | **Not fetched or shipped by Ferritron.** Steinberg no longer licenses VST 2; only people who already have the SDK under an existing agreement can use it. `cargo ferritron sdk fetch` does not offer it. Without it the crate builds empty with a warning. |
| `ARA_SDK_DIR` | ARA 2 (feature `ara`) | the one containing `ARA_API` and `ARA_Library` | `git clone --recursive https://github.com/Celemony/ARA_SDK` (Apache 2.0) |
| `AAX_SDK_DIR` | AAX (feature `aax`) | the one containing `Interfaces/AAX.h` | Avid developer site (sign up; the user gets it) |
| `ANDROID_NDK_HOME` | Android apps (`--target android`) | the NDK root (`meta/platforms.json`) | developer.android.com/ndk (also `C:\Ferritron\SDK\ndk\<version>`) |
| `XCLANG_DIR` | macOS builds from Windows/Linux | the one containing `bin/xclang` | github.com/clice-io/xclang (Apache 2.0); Apple's macOS SDK through `cargo ferritron sdk fetch macos` (Apple's terms, the user's decision) |

Set them as user environment variables, or in `.cargo/config.toml`:

```toml
[env]
VST3_SDK_DIR = "C:/SDKs/vst3sdk"
CLAP_SDK_DIR = "C:/SDKs/clap"
ARA_SDK_DIR  = "C:/SDKs/ARA_SDK"
```

If a variable is missing, the build script fails with a message that names it.
Formats are features of the `ferritron` dependency, and none is on by default (only `dsp` is):
`ferritron = { ..., features = ["vst3", "clap"] }`. Or list them in the project file,
`[build] formats = ["vst3", "clap"]` (and `targets = ["windows-x64", "macos-universal"]`), and run
`cargo ferritron sync <package>` to write them into Cargo.toml; `cargo ferritron bundle` builds what
`[build]` says. `--fast` builds a quick release to listen to, `--shipping` a hardened one to ship.
(2.1) Parts of the core are features too, on by default: `mcp`, `directlink`, `megalink`, `share`,
`isolation`, `hot-reload`. `sync` keeps them when the defaults were on and adds what the project file and the
sources need; the build names a missing one. `bundle --dev` turns `hot-reload` on.

Note that `cargo build --workspace` builds the ARA crate and therefore needs all
three variables. A single package (`cargo build -p gain`) needs only what its
features use.

## 2. Create a plugin

Inside this repository, copy [examples/gain](examples/gain). Outside it:

```bash
cargo install --path crates/ferritron-cli      # provides `cargo ferritron`
cargo ferritron new my-plugin
```

(Inside the repository `cargo ferritron` works through a Cargo alias without
installing. An installed `cargo-ferritron` finds the framework through
`FERRITRON_HOME`, the folder containing `crates/ferritron`; new projects depend
on it by path. The Ferritron Editor, closed source and downloaded from
Releases, makes the same projects.)

A plugin package needs:

- `Cargo.toml` with `[lib] crate-type = ["cdylib"]` and a `ferritron`
  dependency.
- `<name>.ferritroject` next to `Cargo.toml` (exactly one per package;
  `<name>.frtx` from before 1.2 is still read, but not both at once).
- `src/lib.rs`.

### Effect

`gain.ferritroject`:

```toml
[plugin]
id     = "dev.ferritron.examples.gain"   # unique, stable; never change after release
name   = "Ferritron Gain"
vendor = "Ztraqto"

[params]
gain = { type = "float", range = [-60, 12], default = 0, unit = "dB" }
```

`src/lib.rs`:

```rust
use ferritron::prelude::*;

#[derive(Default)]
struct Gain;

#[ferritron::plugin]
impl Process for Gain {
    fn process(&mut self, ctx: &mut Context) {
        let gain = db_to_gain(ctx.params().gain.value());
        ctx.io().for_each_sample(|s| *s *= gain);
    }
}
```

The plugin type must implement `Default`. `ctx.params().<key>` exists because the
key is declared in `[params]`.

### Parameter types

| `type` | Keys | Read with |
|---|---|---|
| `float` | `range = [min, max]`, `default`, `unit` | `.value() -> f32` |
| `int` | `range = [min, max]`, `default`, `unit` | `.value() -> i32` |
| `bool` | `default` | `.value() -> bool` |
| `enum` | `choices = ["A", "B"]`, `default = "A"` | `.index() -> usize` |

Optional `name` sets the display name; `automatable = false` keeps it out of
host automation, `hidden = true` out of host parameter lists (internal state).
**The key is the parameter's identity in saved projects and automation: do not
rename it after release.**

### Instances (1.2)

Each instance has an `InstanceHandle` (`ferritron::InstanceHandle`): the
plugin gets it in `fn init(&mut self, instance: &InstanceHandle)` and as
`ctx.instance()`; GPU editors as `ui.instance()`; web editors see
`ferritron.instance`. It gives the saved `id()`, the host's `track()`
(name, color, index), parameter edits from any non-audio thread that the
host records (`begin`/`set`/`end`/`edit`), `wake()` for a sleeping
instance, a `store()` saved with the project, and JSON messages with the
web editor (`on_message`/`post` ↔ `ferritron.send`/`ferritron.onMessage`).
`ferritron::instances::<MyPlugin>()` lists the live instances in the
process. Reference: [examples/instances](examples/instances). Handles need
the plugin and editor in the host's process (not with `[isolation]` or
`[view] process = true`).

### Instrument

Add `kind = "instrument"` under `[plugin]`. The plugin then receives notes
instead of audio input: iterate `ctx.notes()` (each has `offset` in samples,
`key`, `velocity`, `kind: NoteKind::On | Off`) and write to
`ctx.io().channel_mut(0)`. Reference: [examples/sine-synth](examples/sine-synth).

### Editor (optional)

- **HTML/JS**: `[view] backend = "web"`, `entry = "ui"` (folder with
  `index.html`), `size = [w, h]`, and the `web` feature on `ferritron`. The
  page talks to the plugin through `window.ferritron` (`params`, `set`,
  `begin`/`end` for gestures, `onChange`, `t` for translations).
  See [examples/gain/ui](examples/gain/ui). Set `background = "#rrggbb"`
  (the page's background) to avoid a white flash. The browser behind the
  editor starts when an instance is created (`preload`, default true), so
  editors open in well under 100 ms. Right click shows no browser menu; a
  page that wants a menu listens to `contextmenu` and draws its own.
- **GPU (wgpu)**: `backend = "gpu"`, `editor = "<Type>"` implementing
  `ferritron::gpu_view::GpuEditor`. See [examples/gpu-view](examples/gpu-view).
- `[view] process = true` runs any editor in its own process.
- (2.2) GPU editors open external windows of their own (`Ui::open_window`, framed or frameless,
  docking magnetically): [docs/external-windows.en.md](docs/external-windows.en.md),
  [examples/gpu-windows](examples/gpu-windows). Windows tested; macOS type-checked only.
- (2.5) **ZKR editors** (the recommended GUI for new plugins; FNG's successor): `backend = "gpu"`,
  `editor = "ZkrAdapter<Editor>"` from the `zkr-ferritron` crate of the ZKR repository, the screen in
  a `.zkr` file. Setup and limits: [docs/zkr.md](docs/zkr.md). FNG editors keep working unchanged.

### Blood and companion editors (3.0, experimental)

See `examples/blood-gain` for `ferritron_macros::companion_web!` and an embedded `[view]`.
For a GPU/CPU screen see [docs/zkr.md](docs/zkr.md#companion) and ZKR's separate `examples/blood-gain`.
Use `zkr_ferritron::companion_zkr!` there. Keep the dependency from ZKR to Ferritron only.
Declare each non-bypass key and kind once in the macro. The editor checks them against the ABI
and uses the library for labels and conversions. No instance messages or streams. Editors run
in the host process and honor `preload`. Keep `companion_plugin!` for headless shells. Blood 0.0.23,
Windows x64 only tested. Keep the MIT notice with blood-synth's two vendored audio functions.

### 2.0 additions (see `docs/migration-2.0.md` and the CHANGELOG)

- `[process] automation = "control" | "sample" | "events"` and `control_block = 32`: parameter changes are applied at the
  start of each control period (default). `ctx.param_events()` serves `"events"`.
- `smooth = "20ms"` (or `{ time, kind = "linear" | "log" | "exp" }`) on a float parameter; `ctx.ramp(&p, &mut buf)` gives the
  per-sample values (allocate `buf` in `activate`). `value()` is smoothed, `target()` is the host's.
- `ctx.changed(&p)`, `any_changed()`, `changed_indices()`; `Process::scratch` + `ctx.scratch::<f32>(n)` (no allocation);
  `ctx.set_param` and `ctx.midi_out` send events to the host from the audio thread; `Process::STATE_VERSION` +
  `migrate_state` upgrade old projects.
- `[params.band] repeat = 24` with `[params.band.fields]` makes repeated parameters (`ctx.params().band[i].freq`).
- `ferritron::dsp` (feature `dsp`, default on): SIMD, `Biquad*`, `DelayLine`, `Smoother`, `Fft`, `Oversampler`, ...
  `FERRITRON_ISA=scalar` caps the instruction set for debugging.
- GPU editors can draw with Ferritron Native Graphics: feature `fng`, `editor = "FngAdapter<Editor>"`
  ([examples/fng-view](examples/fng-view)).
- Without a GPU, an FNG editor (`FngAdapter`) is drawn on the CPU in its window (Windows); `FERRITRON_GPU_VIEW=cpu` forces the CPU mode.
- Graph nodes report and fix where they run: `Graph::placement(id)` and `Graph::set_placement(id, device)`.
- When the GPU is lost, `IirNode`, `KernelNode` and `MatrixMixerNode` switch to their CPU candidate from the next `Graph::process` call, and `Graph::take_latency_changed()` reports a latency change (loss simulated by hand only).
- Settings kept across projects: `ferritron::settings::<P>()` / `settings_for(id)` (JSON per plugin ID, safe across
  processes, `on_change`); the web editor's `ferritron.settings` uses the same file. Not for the audio thread.
- `Harness` also drives parameters by index / ID (`set_param_index`, `param_id`, `flags`), runs `host_latency()`,
  `load_values`, `set_automation_mode`, `process_events` / `param_event`, and reports `memory_report()`.
  `testing::check_fixture::<P>(json)` checks IDs, class ID and a saved state against `tests/fixtures/1.4.0/`.
- Isolation sizes its audio shared memory in `activate` (channels × max block); shims sort events with the shared
  allocation-free sort (`ferritron_events.h` in C/C++, `abi::sort_events` in Rust). Never use `sort_by_key` (allocates)
  or `Vec` on the audio path of an adapter.
- Checked on 2.0.0: every example passes the VST3 `validator`; `clap-validator` fails only `midi-out`,
  `multiband-test` and `wasm-crusher` (the sandbox guest crashes / hangs on purpose), by design; its preset
  discovery crawl / load tests deadlock in 0.4.1 with 2+ presets and are skipped. DAW: FL Studio's plugin scan loads the VST2 build ("ok"); VST3/CLAP not
  played in a DAW; AAX built only (no Pro Tools);
  macOS: VST3, CLAP and AU seen working on an Intel Mac by the user (2.0.0 Alpha 4); Apple silicon, iOS and AUv3 type-checked only. MIDI output and the plugin's own parameter edits compile against the SDK; not run in Pro Tools. VST2 is checked with a simulated host only; LV2 MIDI output is not checked in an LV2 host; device loss is only simulated. Say so. The wasm-sandbox example did not load in 2.0.0 before audit fix f1 (its guest did not build); it loads and is checked again after f2.
- `ctx.notify(code)` / `InstanceHandle::notify` from any thread (the audio thread too) run the `on_notify` handler on the
  main thread. `instances_watch(|event| ..)` follows instances and editors (one Ferritron thread); `editors::<P>()`,
  `SingletonView`. `TrackInfo` also has `kind`, `location`, `channels` (mute / solo / fader: no format tells them).
- `[presets]` become the VST3 program list, CLAP `preset-load` / preset discovery and VST2 programs (a hidden built-in
  "Program" parameter); user presets: `presets::save_user` / `load_user`. `poly = true` (floats): CLAP per-note
  modulation; `Process::VOICES` turns on CLAP `voice-info` and VST3 Note Expression; read `ctx.voice_events()`.
- Voices: `Process::REPORTS_VOICE_END` and `ctx.voice_ended` report CLAP NOTE_END; `VoiceMods` keeps a released voice until `end()`.
- Measure before you optimize: `cargo run --release -p ferritron-bench-fx`; `ferritron-testhost <bundle> --bench N` (through the shim, S9; with
  `FERRITRON_ISOLATION=process`, S7); `AllocGuard` (feature `alloc-check`) and
  `Harness::assert_no_alloc()` check that `process` allocates nothing.

### Silence and quality

- Ferritron stops calling `process` while the input is silent and the
  plugin's tail is over (`fn tail(&self) -> Tail`, default `Tail::Auto`).
  A plugin that makes sound from silence or whose output pauses for more
  than two seconds (long delays, loopers) returns `Tail::Infinite` or
  `Tail::Samples(n)`.
- `ctx.quality()` is `Quality::Best` while the host exports and
  `Quality::Normal` otherwise. `[quality]` in the project file adds a
  user switch (Auto / Normal / Best). Allocate for `Best` in `activate`.

### Localization

Fluent files in `locales/<lang>/*.ftl`: `param-<key> = ...`,
`param-<key>-<index>` for enum choices. They are validated at compile time.
`cargo ferritron i18n check <package>` lists missing strings. UI-facing text for
the project's user is **Japanese**; keep English as the fallback.

## 3. Build, bundle, validate

```bash
cargo ferritron bundle gain
```

Builds in release mode and writes `target/bundled/<Name>.vst3` and
`<Name>.clap` (and `.component` on macOS). `--target aarch64-apple-darwin`
(or `x86_64-`, `universal-apple-darwin`) builds for macOS into
`target/<target>/bundled/`, through xclang when not on a Mac (macOS 13.0
minimum). `cargo ferritron notarize <bundle>` notarizes on a Mac.

For quick iteration inside a running host, build a dev bundle once and then use
plain `cargo build`; the new code is swapped in between audio blocks (debug
builds only):

```bash
cargo ferritron bundle gain --dev --install
cargo build -p gain
```

Test without a DAW:

```bash
cargo run -p ferritron-testhost -- "target/bundled/Ferritron Gain.vst3" --seconds 60
```

For unit tests, `ferritron::testing::Harness::<MyPlugin>::new(48_000.0, 512)` runs
the plugin through the same path as hosts (`set_param`, `automate`, `process`,
notes, state, `params()`, `instance()`, `set_track`, `send_message`). GPU
editor logic can be tested with `gpu_view::Ui::for_tests::<MyPlugin>(w, h)`.
`ferritron-testhost` takes `--instances N`, `--gui DIR` (PNG screenshots),
`--drag`, `--move`, `--wheel`, `--leave`.

Official validators:

- VST3: build the SDK's `validator` target, run
  `validator -e "target/bundled/<Name>.vst3"`.
- CLAP: `clap-validator validate "target/bundled/<Name>.clap"`.

## 3b. Other outputs (1.3)

```bash
cargo ferritron bundle gain                     # + LV2 folder, standalone app (Windows .exe; macOS .app with AUv3)
cargo ferritron bundle gain --target web        # WAM 2.0 folder (rustup target add wasm32-wasip1); serve over HTTP
cargo ferritron bundle gain --target android    # APK (NDK, Android SDK, JDK 17-21); x86_64-linux-android for the emulator
cargo ferritron bundle gain --target ios        # app + AUv3; needs a Mac with Xcode
```

- LV2, standalone and AUv3 are features like VST3 and CLAP (new projects list them); AAX is `features = ["aax"]`
  and needs the user's AAX SDK (the crate builds empty with a warning without it).
- Phone and web editors are the plugin's HTML/JS editor with the same
  `window.ferritron`; plugins without one get an editor made from their parameters.
- Verified on this machine: LV2 (test host), standalone on Windows, WAM in a
  browser, Android on the emulator. Not verified: iOS and Apple-silicon macOS (type-checked
  only; VST3/CLAP/AU were seen working on an Intel Mac), AAX (compiles and links against the AAX SDK, exports the ACF entry points, but never run in Pro Tools; mono sidechain; no AudioSuite). Say so; do not claim otherwise.
- Test LV2 bundles from `target/bundled`, never install them into `%APPDATA%\LV2`
  while testing (same rule as VST3/CLAP).

## 4. ARA 2 plugin

ARA hands the plugin whole audio files and their regions. Required changes to
an ordinary plugin:

1. `ferritron = { ..., features = ["ara"] }` and `ARA_SDK_DIR` set.
2. In the project file, add a plugin `url` (ARA requires one) and an empty
   `[ara]` table:

   ```toml
   [plugin]
   url = "https://example.com/my-plugin"

   [ara]
   ```

3. Implement `AraRender`:

   ```rust
   use ferritron::ara::{AraRender, Source};

   impl AraRender for MyPlugin {
       fn render_region(&mut self, params: &Params, source: &Source<'_>,
                        start: i64, out: &mut [&mut [f32]]) {
           source.copy_to(start, out);   // or read source.channel(c) freely
       }
   }
   ```

   The rendered region audio then runs through `process` like any input.

Optional switches on the trait: `const TIME_STRETCH: bool = false` to opt out of
host time stretching; `const ANALYZES_NOTES: bool = true` (with
`analyze_notes`, default YIN for monophonic sources) to give the host the notes
of each file. Both buses may be mono. Without `[ara]` nothing ARA is linked.
References: [examples/ara-reverse](examples/ara-reverse),
[examples/ara-stretch](examples/ara-stretch).

ARA limits (current behavior): the bridge renders only the parts of a region whose audio file has the
host's sample rate (other rates are silent; Ferritron does not resample). Each audio file is read into
memory whole (channels × samples × 4 bytes); a region of a file that could not be read is silent. A part of
a region longer than the maximum block size the host announced is not rendered.

## 5. Optional project-file features

| Table | Effect |
|---|---|
| `[quality]` | A "Quality" switch (Auto / Normal / Best) for `ctx.quality()`; Auto is Best while the host exports |
| `[mcp]` | Lets AI clients reach the running plugin through the `ferritron-mcp` hub, behind a user-controlled "AI Access" switch (off by default) |
| `[isolation] mode = "process"` | Plugin runs in its own process; a crash silences it instead of taking down the host. Also `share`, `pipeline` |
| `[view]` | Editor (see above) |

By default a panic in plugin code is caught and the plugin outputs silence.
GPU processing, node graphs, Slang kernels, C++, C# and Blood plugins and WebAssembly
sandboxing exist too; see the README sections of the same names.

## 6. Rules for agents working in this repository

- **Never `--install` into the system plugin folders while testing**
  (`C:\Program Files\Common Files\VST3` / `CLAP`). Test from `target/bundled`
  with `ferritron-testhost` or the validators.
- Do not download or commit SDKs into the repository, and do not assume the
  user accepted a license: ask them to download, or ask before you do it.
- Do not rename a parameter key or a plugin `id` that has shipped.
- Design principle: a **simple core with open extension points**; do not trade
  flexibility away for convenience.
- Real-time code (`process`) must not allocate, lock or block.
- (2.1) The C ABI's layout comes from the Rust structs (`ferritron_core::abi_layout`). After changing
  an ABI struct, run `FERRITRON_UPDATE_ABI=1 cargo test -p ferritron-core --lib abi_layout` to rewrite
  `ferritron_abi_layout.h`, `bindings/csharp/FerritronAbi.g.cs`, `bindings/blood/abi.g.blood` and `crates/ferritron-wam/web/abi.js`;
  never edit those by hand. Keep structs append-only.
- (2.1) A new extension goes into `abi::EXTENSIONS`, and the hot-reload proxy, process isolation and
  WebAssembly isolation each declare how they answer it (`abi::Coverage`); the tests fail otherwise.
- (2.1) Logic two shims share goes into `ferritron_events.h` (C) with its Rust twin in the core, and
  a comparison test in `tools/shim-tests`.
- Windows is the verified platform. **macOS: VST3, CLAP and AU were seen working on an
  Intel Mac by the user with 2.0.0 Alpha 4; Apple silicon, AUv3 and the other macOS
  paths are type-checked only**; say so rather than claim more. Linux has no
  editor yet.
- The framework is named **Ferritron** (`Rvst` is only a codename); the
  vendor/author is **Ztraqto**; keep the `dev.ferritron.*` IDs.

## 7. Crate map

| Path | Role |
|---|---|
| `crates/ferritron` | The crate plugins depend on (prelude, features) |
| `crates/ferritron-core` / `-macros` / `-manifest` | Runtime, `#[plugin]` macro, `.ferritroject` parsing |
| `crates/ferritron-vst3` / `-clap` / `-au` / `-lv2` / `-auv3` / `-aax` | Plugin format adapters |
| `crates/ferritron-standalone` | Standalone apps (Windows, macOS, Linux, iOS, Android) |
| `crates/ferritron-wam` | Web Audio Module (WAM 2.0) files for `--target web` |
| `crates/ferritron-ara` | ARA 2 |
| `crates/ferritron-web` / `-gpu-view` | HTML/JS and wgpu editors |
| `crates/ferritron-dsp` / `-native-graphics` | DSP building blocks; Ferritron Native Graphics (2D drawing, wgpu and CPU) |
| `crates/ferritron-gpu` / `-graph` / `-slang` / `-vulkan` | GPU processing |
| `crates/ferritron-wasm` | Isolation level 2 (WebAssembly) |
| `crates/ferritron-cli` | `cargo ferritron` (new, bundle, i18n) |
| `crates/ferritron-build` | Shared build-script helpers (SDK lookup, `FERRITRON_SKIP_NATIVE`) |
| `crates/ferritron-blood` | Builds plugins written in Blood (experimental; the binding is `bindings/blood`, tested through the C ABI in its `tests/`) |
| `tools/testhost` | Minimal VST3 host for testing |
| `tools/ferritron-mcp` | MCP hub for AI clients |
| (Releases) | Ferritron Editor: closed source, not in this repository; downloaded alone or in the starter kit |
| `examples/*` | Working plugins: start from `gain`, `sine-synth`, `ara-reverse` |

# Changelog

**English** | [日本語](CHANGELOG.md)

All notable changes to Ferritron. Versions follow [Semantic Versioning](https://semver.org/):
every crate of the workspace shares one version (`[workspace.package]` in
`Cargo.toml`). A plugin can pin it with
`ferritron = { path = "...", version = "2.0.0" }`, and read it at run time as
`ferritron::VERSION`.

## 2.5.2 Alpha 10 — 2026-12-30

Mostly fixes for macOS (Apple Silicon), and small additions. No breaking changes; every crate is 2.5.2,
and a pin of `version = "2.5.0"` accepts it.

**What was checked**: most of the macOS fixes and `Input::Pinch` were tested by [@asonas](https://github.com/asonas)
on Apple Silicon, with the fixes applied to 2.5.0 Alpha 8 or 2.5.1 Alpha 9 (with test programs and `auval`, not in a
DAW). Universal bundles of 2.5.2, built on Windows, ran in a virtual machine with macOS 26.7 for Intel: the test
programs, `auval` for the AU v2 and the AUv3, AUv3s starting in their own process, and resizing the standalone app. 2.5.2 has
not run on a Mac with Apple Silicon or in a DAW.

**Thanks** to @asonas, who found these issues on macOS, reproduced them and wrote the patches
(everything under "Fixed on macOS" except the class name in universal builds, the fixes for `auval` and
`family()`, and the Command key), and also added `Input::Pinch`.

### Added

- GPU editors (macOS): a trackpad pinch arrives as `Input::Pinch { x, y, factor, modifiers }`. `factor`
  multiplies the current scale: above 1 when the fingers spread, and it comes repeatedly during a gesture.
  `Input` is `#[non_exhaustive]`, so existing editors build unchanged. Tested with a simulated event only,
  not with fingers. Windows does not send it yet.
- FNG: a scene's recorded commands can be read (`Scene::commands`, `fng::Command`, `Stops::iter`), so that
  another renderer (ZKR, for example) can draw an FNG editor's picture.

### Fixed on macOS

- AUv3: `cargo ferritron bundle` stopped at the AUv3, and the CLAP and VST3 after it were not made.
- AUv3: opened by a host in a separate process, the extension never finished starting: it loaded the plugin's
  dylib in a way the sandbox denies. The start itself was tested on 2.5.0 Alpha 8.
- AUv3: in a universal build the two architectures had different class names, so the AUv3 could not open on
  one of them (a fix of our own; only the Intel side was run).
- AUv3: it did not pass `auval`: its saved state carried another manufacturer code (`FrV2`) than the plugin's.
  States saved before still load. (Found by @asonas; the fix is our own.)
- AU: a web editor panicked while opening, and no view appeared. The editor now opens when its view enters
  the host's window. When an editor cannot open, the host has an empty view instead of `nil`,
  and Ferritron's log says so.
- AU: closing the unit on a thread other than the main one with its editor open could crash.
- AU: in a block the plugin failed to process, the input could stay in the output, or zeros could be written
  past the end of the host's buffers.
- AU: notes and scheduled parameter changes sent from another thread during a render were sometimes refused
  (-50) and lost. The event queue no longer uses a lock.
- GPU editors: a change made while the window was covered was not drawn when it became visible again (tested
  with a simulated covered window).
- GPU editors: a key with Command (⌘C, ⌘V, ⌘A, ...) reaches the focused editor before the host's menu (only
  the keys `wants_key` accepts). Letters typed with Command or Control held do not come as `Input::Char`.
- FNG: bold Menlo got the regular face.
- FNG: a font with names in the old Macintosh form only (Helvetica, for one) had an empty `family()`, and was not
  found by its name when registered.
- Standalone: the editor follows the window's size; its minimum, maximum and aspect ratio hold, and its own
  resize requests (`request_resize`) work. The app has a menu (Hide, Quit, Minimize, Close; in English). The
  aspect ratio and request_resize were tested with a hidden window only.
- `cargo ferritron bundle --dev` stopped at the code signature.

### Fixed on Windows

- GPU editors (D3D12): after the GPU's device was lost (an error, a driver update or
  reset) the editor froze for about five seconds. The new device was given the old surface,
  so the first attempt always failed and the view waited for the next one. The surface is now made
  again too, and the editor draws again after about 0.3 s; its last frame stays until then. The
  process also no longer ends when the device is destroyed on purpose (`wgpu::Device::destroy`).
  macOS takes the same path (type-checked only).
- `cargo ferritron bundle --target universal-apple-darwin` stopped at the app's launcher when run on an
  OS other than macOS.
- `cargo ferritron bundle` for macOS from Windows, signed with `rcodesign`: the AUv3 extension was signed without
  its App Sandbox entitlement, and macOS did not register the AUv3.

## 2.5.1 Alpha 9 — 2026-12-27

2.5.0 Alpha 8 with one fix, and nothing else. No breaking changes; every crate is 2.5.1, and a pin of
`version = "2.5.0"` accepts it.

- Fixed (macOS on Apple Silicon): shared memory (DirectLink, MegaLink, `ferritron::share`) could
  not always be opened a second time, in the same or another process. `shm_open` was declared
  with fixed arguments, but it is variadic: on arm64 the permissions of a new region were chance.
  Intel Macs, Windows and Linux were not affected.

## 2.5.0 Alpha 8 — 2026-12-21

For plugins whose editor is made with ZKR. No breaking changes (`docs/migration-2.5.md`). Every
crate is 2.5.0; a pin of `version = "2.2.0"`, `"2.1.0"` or `"2.0.0"` accepts it.

### Wipper precheck

- J11 Plugins that open their own capture devices set `Process::OWNS_INPUT`; the standalone host (Windows, Linux, macOS, iOS) then opens no default input (`AUDIO_OWNS_INPUT` in `audio_flags`, clear for older plugins).

- A01 AU pulls the optional sidechain separately from the main output.
- A02 AU reports the core tail duration and keeps an unknown tail open.
- A03 AU preserves scheduled offsets and carries sample ramps across renders.
- A04 AU accepts both transport callbacks and retains play state on missing data.
- A05 AU propagates activation and render failures to the host.
- A06 AU releases the editor on failed view creation.
- A07 AU and LV2 forward editor resize requests to their containers.
- V01 Wipper identifies editors without access to the recording instance.
- V02 LV2 captures control baselines at restore time.
- V03 Empty LV2 runs leave control changes pending.
- V04 LV2 retries state copies when the serialized state grows.
- V05 LV2 splits at transport events and tracks negative playback speeds.
- V06 LV2 advances bar starts and retains partial time signatures.
- V07 LV2 marks sidechain ports optional and groups stereo pairs.
- V08 Cocoa LV2 returns the new child view and rejects missing children.
- F01 Wipper applies smoothed recording gains per sample.
- F02 State loading validates entries and store data before applying values.
- F03 CLAP processes transport changes at their event offsets.
- F04 CLAP retains rejected edits and coalesces pending gain gestures.
- F05 VST3 and CLAP preserve final values beyond automation capacity.
- F06 AU and CLAP audio consumers skip busy edit queues without spinning.
- F07 VST3 and CLAP retain the actual window size on a refused restore.
- F08 Transparent recorders can opt into processing during bypass.
- F09 Successful state loads cancel earlier pending bulk values.
- F10 macOS VST3 polls pending host notifications on the main queue.
- F11 CLAP sends editor changes before sorted timed output events.
- F12 AU MIDI packets retain their sample offsets.
- I01 Wipper uses independent live keys across format modules.
- I02 DirectLink serializes claims at the first unpublished slot.
- I03 DirectLink recovers abandoned writers when a port is reopened.
- I04 Peers can finish shared header initialization and retry transient opens.
- I05 Darwin mapping leases recover stale names on reuse and clean up sizing failures.
- I06 Darwin serializes name changes against concurrent opens and closes.
- I07 MegaLink reports overruns before the next successful read.
- I08 Unbounded MegaLink presence checks verify the writer process.
- I09 Wipper reports rejected audio and keeps sending through reader stalls.
- G01 Cocoa resize requests use points independently of backing scale.
- G02 Wipper restores compact full windows within the actual resize limits.
- G03 Explicit minimum dimensions may be below 100 px for compact editors.
- G04 Open editors can track state restores independently of local changes.

### ZKR editors

- ZKR (Ztraqto Kanvas Renderer, FNG's successor) draws a plugin's editor from a `.zkr` screen:
  its `zkr-ferritron` crate makes it a `gpu_view::GpuEditor` (`ZkrAdapter<E>`, `backend = "gpu"`),
  on the GPU (wgpu) or the CPU, with the parameters, automation gestures, DPI scale, External
  Floating Canvas (the external windows below), external 3D and a Development Mode that reloads
  the screen while the plugin runs. ZKR is its own repository and depends on Ferritron, never the
  other way round; FNG stays and is unchanged. How to set a plugin up: `docs/zkr.md`.

### External windows (`gpu_view`)

- `Ui::open_window::<E>(id, WindowOptions)` opens a top-level window beside the editor, drawn by
  editor `E` of its own (any `GpuEditor`, `FngAdapter<_>` too) with its own `Ui`, on the same
  parameters, instance and GPU device. Any number at once, each with a `WindowId`;
  `close_window`, `is_window_open`, `window_ids`, `window_id`, `window_rect`, `move_window`,
  `window_group`, `take_window_events` (`WindowEvent::Closed` when the user closes one,
  `ScaleChanged`). Closing the editor closes its windows.
- Options: title, size, placement (centered on the editor, relative to it, or on the screen),
  min / max size, resizable, framed or frameless (`Decorations::Frameless`: rounded corners on
  Windows 11, the system's shadow, a resize border), always on top, owned by the host's window,
  a taskbar button. Frameless windows are moved and resized through `GpuEditor::hit_test`
  (`FngEditor::hit_test`): `HitTest::Caption` / `Resize(Edge)` / `Client`.
- Magnetic docking (`DockOptions`: on, threshold in logical pixels scaled per monitor, targets:
  other windows, the editor, the screen's work area). Docked windows form a group; dragging the
  group's leader (the editor when it is in the group, else the window opened first) moves the
  group, another member is held within the threshold and leaves the group when pulled farther.
  When the host's window moves, the windows docked to the editor follow.
- Per-monitor DPI: the windows are made per-monitor aware (`Input::ScaleChanged` on a change).
  Keys their editor does not want go to the host, as from the editor view.
- Windows: complete and tested (`tests/external_window.rs`). macOS: `NSWindow`, type-checked
  only, untested; no docking or taskbar option. A frameless macOS window resizes by its
  `resize_border` and the editor's `HitTest::Resize` parts like on Windows (the view tracks the
  drag; `min_size` / `max_size` hold; resize pointers, diagonal ones from macOS 15), with a
  checklist for a Mac in `docs/external-windows.md`. The frameless panel of
  `examples/gpu-windows` is resizable. Linux, iOS, an AUv3 app extension and the web:
  `WindowError::Unsupported`. Details: `docs/external-windows.md`; example:
  `examples/gpu-windows`.

## 2.2.0 Alpha 7 — not published on its own; released with Alpha 8

No breaking changes (`docs/migration-2.2.md` lists what behaves differently). Every crate is
2.2.0; a pin of `version = "2.1.0"` or `"2.0.0"` accepts it.

### FNG: much less memory, and a still part drawn once ("bake")

- Memory of an FNG editor at 1800×1050 pixels (1200×700 at 1.5×), measured in one process with
  `examples/mem_bench.rs` (numbers in `docs/performance.md`): CPU rendering 105 MB → about 16 MB
  private memory; GPU rendering 397 MB → about 146 MB, of which about 110 MB is the graphics
  driver's own (the D3D12 instance, adapter and device before FNG makes anything).
- `FngEditor::draw_still` and `FngEditor::still_version` (both with defaults, so existing editors
  are unchanged): what does not move (panels, labels, scales, images) is drawn once and kept;
  `draw` then only draws the moving part (knobs, meters, values, animations). On the GPU the still
  part is one layer texture (`fng::LayerId(u32::MAX)` is reserved for it); on the CPU no extra
  buffer is kept, and each frame draws the still part again only under where the moving part was
  (about 59 → 23 ms per frame in the measured editor).
- New `fng::CpuRenderer::render_baked`, `fng::Bake`, `fng::BakeStats` for the same thing without
  `gpu-view`, and `CpuRenderer::trim` to drop the caches after a full frame.
- CPU renderer: layers are 8-bit premultiplied (they were 32-bit floats), the window frame is
  drawn straight into the view's buffer, large fills are drawn in bands, shadow masks are 16-bit
  and keep the repeated middle rows once, and the glyph and shadow caches are limited to 4 MB each.
  Pictures in `PixelFormat::Rgba8` may differ from before by up to 3 per byte (8-bit rounding, the
  same as the GPU).
- System fonts are memory-mapped on Windows instead of read into memory (most of the 48 MB the
  fonts took before).
- GPU renderer: the atlas keeps no copy in memory (it grows by copying the texture on the GPU),
  masks larger than 256×256 are kept as 128×128 tiles, shelves unused for two frames are reused
  before the atlas grows, and an image's pixels are dropped once uploaded. `gpu-view` asks wgpu for
  8 MB memory blocks and only the bind group size FNG needs.

### Less memory outside the editor

- Web editors (Windows): the browser started ahead of time (`[view] preload`, about 230 MB) now
  ends after 5 minutes with instances but no editor open; the next editor then opens as the first
  one did (300 ms or more instead of about 60 ms).
- ARA: the whole audio file kept in memory (4 bytes per sample and channel, about 115 MB for five
  minutes of 48 kHz stereo) is freed when the host turns sample access off, and read again when it
  turns it back on. The notes found stay.
- AI Access (MCP): the capture rings (7.7 MB per instance at 48 kHz, 31 MB at 192 kHz) are freed
  when AI Access is turned off, and the rings replaced after a sample rate change are freed too
  (they were kept until the instance was destroyed).
- Data streams (`[streams]`, not taps): their buffers (16 bytes per value) exist only while an
  editor is open; only the newest values stay for readers.
- Process isolation: the instance in the host's process that saves and loads the state is made
  the first time it is needed, not with every instance.
- VST3: automation queue buffers (266 KB each) beyond the number of active instances are freed
  when an instance is deactivated.
- `dsp::Oversampler` works in chunks of at most 512 input samples (about 1 MB per channel less at
  4096 × 8; slightly faster). `dsp::DelayLine` longer than 65536 samples is no longer rounded up to
  a power of two when that would add more than an eighth (`capacity()` is then `max_delay + 2`).
  `PartitionedConvolver` / `TwoStageConvolver` share the impulse response's spectra between every
  convolver of the same response and block, and every FFT of one length shares its plan.
- GPU: the IIR bank's and convolver's input queues hold 4 blocks (or twice the latency) instead of
  16.
- WebAssembly isolation: the sandbox for calls without an instance (`to_plain`, `format_param`,
  ...) is made on demand and freed with the last instance (about 1.2 MB of guest memory).
- Node graphs: the nodes share one set of input buffers, as wide as the widest node.

### Plugins that host other plugins, Ear Safety, files in and out

- **Instruments can have a sidechain input** (`[audio] sidechain` in an instrument's project
  file). It is the instrument's only audio input: VST3 audio input bus 0 (aux), CLAP input port
  0, LV2 sidechain ports before the outputs; `ctx.sidechain()` reads it as for effects. Before,
  the shims dropped it for instruments; instruments without one keep their buses and ports.
- **An instance's own parameter names** (`ferritron.param-labels.v1`, C ABI header and both
  shims): `InstanceHandle::set_param_label(index, name, hidden)`, `param_label`,
  `set_param_text` (a function for the value texts) and `labels_changed`. For parameters that
  stand for something only known at run time: declare slots (`[params.slot] repeat = N`) and name
  them per instance. The host is told on its main thread through the new
  `REQUEST_LABELS` bit (VST3 `restartComponent(kParamTitlesChanged)`, CLAP
  `params->rescan(INFO | TEXT)`). The hot-reload proxy forwards it; process isolation and
  WebAssembly isolation keep the project file's names (`abi::Coverage`). `testing::Harness`'s
  `host_param` and `text_index` show the labels as a host does.
- **Ear Safety** (`ferritron::ear_safety`, every plugin, **off by default**): after the plugin
  and the bypass, each block's output is measured as BS.1770 short-term loudness (K-weighted,
  3 s, in 10 ms steps). Above 0 LUFS, or on a NaN or infinite sample, the output fades to silence
  within 5 ms and stays cut until the user resumes it: `InstanceHandle::ear_safety_tripped()`,
  `resume_ear_safety()`. `InstanceHandle::ear_safety()` / `set_ear_safety(on)` read and set it per
  plugin (kept in the plugin's settings as `ferritron.ear_safety`, for every instance of it at
  once). Loudness at the ear (the system volume, headphones) cannot be known by a plugin; 0 LUFS
  short-term is far above any mastered music. It is off until plugins show that the output was
  cut and offer to resume it: a cut nobody can resume leaves the plugin silent until the host
  loads it again. A plugin turns it on with `set_ear_safety(true)` (`ear_safety::DEFAULT_ON` is
  `false`).
- `gpu_view::Ui::window()`: the view's native window (`HWND` / `NSView`), for editors that place a
  native window of their own inside the view.
- `gpu_view` files in and out (Windows): files dropped on the editor arrive as
  `Input::FilesDropped` (their paths: `Ui::take_dropped_files`); `Ui::drag_files(paths)` drags
  files out of the editor as Explorer does (onto a host's track, the desktop), with the shell's own
  data object (`SHCreateDataObject`, `SHDoDragDrop`). A drop of the editor's own drag on itself is
  ignored. Nothing happens on macOS yet. Drops are taken through an OLE `IDropTarget` registered
  on the view's window (`RegisterDragDrop`; `WM_DROPFILES` remains when OLE cannot run on the
  thread): hosts register their own target on their windows, which took the drop before the
  view's `WM_DROPFILES` could.

### Fixed

- LV2: `ferritron-lv2` holds definitions written out from LV2 1.18, whose ISC license asks for
  its notice in all copies: `crates/ferritron-lv2/LICENSE-LV2` is added and the crate's license is
  `(MIT OR Apache-2.0) AND ISC`.
- CLAP: the shim did not compile without the ARA SDK (`CLAP_PLUGIN_FEATURE_ARA_SUPPORTED` is
  defined by the ARA SDK's `ARACLAP.h`).
- gpu-view: a resize that reached the view while a frame was being drawn (an editor calling
  `Ui::request_resize` from `draw`, and a host that resizes the window at once) configured the
  surface while its texture was held: wgpu's validation error replaced the device, and the next
  frames could crash the host. The resize now waits until the frame is presented (GPU and CPU).
- macOS: named shared memory (DirectLink, MegaLink, `share`, the runtime counter) could not
  be opened at all: its `shm_open` names were 32–37 bytes and macOS allows 31 (`ENAMETOOLONG`).
  A name that is too long is now `/fr-` and a hash of the whole name (`shmem::short_path`, and the
  same in `ferritron_megalink.h`). Linux and Windows names are unchanged.
- macOS: `megalink::now_ns` (and every timestamp of DirectLink and MegaLink) was always 0:
  the clock was asked with Linux's `CLOCK_MONOTONIC` number, which is no clock on macOS. It now
  uses libc's constant.

## 2.1.0 Alpha 6 — 2026-12-05

No breaking changes, except that `gpu_view::FileDialog` has a new field (`folder`): code that
builds a `FileDialog` with every field named and no `..Default::default()` adds `folder: false`.

**Rust 1.99 or newer is required** (workspace `rust-version`; it was 1.89). Update with
`rustup update stable`.

### Security fixes

- WebAssembly isolation (`ferritron-wasm`, isolation Level 2): wasmtime 50.0.3 → **50.0.4**, which
  fixes RUSTSEC-2026-0633 to 0648 (among them memory corruption, Cranelift offset overflows, missing
  Spectre guards on bulk memory and a stale stack limit, through which a guest could crash or
  corrupt the host).
- Unix shared memory (DirectLink, MegaLink, resource sharing, process isolation): a region or a
  signal pipe that already exists is used only if it belongs to the same user and is large enough.
  `/dev/shm` and `/tmp` are shared by every user, so another user could make one first and read or
  change the data, or make the plugin fault on a region that was too small. `ferritron_megalink.h`
  refuses another user's region the same way (`FERRITRON_MEGALINK_ERROR`).
- Log files in the temporary folder (`ferritron-isolation.log`, `ferritron-companion.log`,
  `ferritron-wasm.log`): on Unix they are opened without following a symbolic link and only when
  they belong to the user (new `util::open_temp_file`, `util::append_temp_log`), so a link planted
  in `/tmp` cannot make the plugin append to another file.
- Hot reload (debug builds): on Unix the copies of the library it loads, and its logs, are kept in
  `<temp>/ferritron-hot-reload-<uid>`, a folder only the user can open (`util::private_temp_dir`);
  a shared `/tmp/ferritron-hot-reload` made by another user could have let them swap a copy before
  it was loaded.
- MCP: `capture_audio` writes its WAV files to `<Ferritron data folder>/mcp-captures` instead of
  `<temp>/ferritron-mcp` (the same reason). The hub, the plugins and the bridge read handshake lines
  of at most 64 KiB (`mcp::read_handshake_line`) until the other side has proven it holds the
  token, so a local program can no longer make them keep an unbounded line in memory.
- `pin-project-lite` 0.2.17 (yanked) → 0.2.19.
- Android: `ferritron-core` did not build for Android since 2.0 (`extend.rs` used `libc::Elf64_Ehdr`,
  which libc does not have there); the ELF header is now read at its offsets, as the Windows and
  macOS paths already did.
- With Rust 1.99, `AtomicU32::fetch_update` (deprecated) became `try_update`.

### A folder dialog

- `gpu_view::FileDialog::folder(title)` (field `folder`): the system's folder picker, so a plugin
  no longer borrows the save dialog to choose an output folder. Windows (`IFileOpenDialog` with
  `FOS_PICKFOLDERS`) and macOS (`NSOpenPanel`). Used by Wipper on Windows; not tried on a Mac.

### An editor's own size limits

- `Ui::set_size_limits(Some(SizeLimits { min, max, aspect }))`: a GPU editor sets its own resize
  limits and the width : height it keeps, and may change them while it runs (e.g. a compact layout
  that only scales, next to a full layout that resizes freely). `None` goes back to the `[view]`
  limits. Set them before `request_resize` to a size outside the old ones.
- New extension `ferritron.view-limits.v1` (`ferritron_view_limits_api`, `ferritron_view_limits`
  in `ferritron_abi.h`; `abi::ViewLimitsApi`, `abi::ViewLimits`): `get(view, out)` returns the open
  editor's limits; while it does they take the place of the `ferritron_view_api` limits and of
  `ferritron.view-aspect.v1`. GPU views offer it (generated `PluginMeta::view_limits`), not from
  `[view] process`. The hot-reload proxy forwards it; process and WebAssembly isolation do not.
- VST3: `checkSizeConstraint` follows those limits and keeps the ratio (the `[view] keep_aspect`
  ratio too, which VST3 did not keep before), following the side the user moved more.
- CLAP: `get_resize_hints` and `adjust_size` follow them; `set_size` accepts a size within a pixel
  of the adjusted one. The editor's `request_resize` now works in CLAP: the host is told the hints
  changed, then asked; an accepted size is applied by the shim.
- Standalone (Windows): the window follows the editor's limits and ratio while it is dragged
  (`WM_SIZING`, `WM_GETMINMAXINFO`), and `request_resize` resizes the window (it did nothing
  before). Audio Units and the macOS standalone keep the `[view]` limits.
- Tested: `ferritron-gpu-view`'s `cpu_view` test (the limits as given, the ratio as whole numbers), the ABI
  layout files regenerated. The shims were built with Wipper; resizing was not tried in a host.

### MegaLink from C and C++

- New `crates/ferritron-core/include/ferritron_megalink.h`: the reader side of MegaLink for
  programs not written with Ferritron (an OBS source, a streaming tool, a game engine). One
  header of `static inline` functions, no library: `ferritron_megalink_join` (never creates a
  channel; `FERRITRON_MEGALINK_NOT_FOUND` until someone made it), `_read` (1 a record, 0 caught
  up, `_TOO_SMALL` with the size needed), `_wait`, `_has_writer`, `_pending`, `_max_record`,
  `_now_ns` (the records' clock: `QueryPerformanceCounter` on Windows, as OBS's
  `os_gettime_ns`), `_close`. It reads the format as **MegaLink 1** (`FML1`): the layout is fixed
  for that format, and a channel of another one is refused (`FERRITRON_MEGALINK_INCOMPATIBLE`).
  Windows and Unix, 64-bit targets. For Wipper's OBS source "Wipper Audio".
- Checked on Windows: `tools/shim-tests` compiles it as C11 and as C++17 (MSVC) and reads the Rust
  writer with both: order, tag, time and bytes; 5000 records around a 4 KiB ring; a reader left
  behind skips and counts exactly as the Rust reader; a small buffer keeps the record next; no
  torn record with a writer thread at full speed; presence both ways; records from another
  process; a channel nobody made is not created by joining. Also compiled with Clang (C and C++)
  and GCC (MinGW), whose atomics take the other path of the header; not run on Linux or macOS.

## 2.1.0 Alpha 5 — not published on its own; released with Alpha 6

No breaking changes to plugin code, the C ABI (version 3), parameter IDs or saved state. One
case needs a command: a plugin whose Cargo.toml was written by `cargo ferritron sync` in 2.0
(`default-features = false`) and that uses `[mcp]`, process isolation or `[view] process = true`
runs `cargo ferritron sync` once; the build says so. Details: [docs/migration-2.1.md](docs/migration-2.1.md).

### MegaLink: streams between plugins and processes

- New `ferritron::megalink` (feature `megalink`, on by default): where DirectLink carries 64 floats a
  port, a MegaLink channel carries a stream of records through one ring of named shared memory
  (4 KiB to 1 GiB). One writer, which never waits, locks or allocates (safe on the audio thread) and
  gathers a record from several slices (`write(tag, &[as_bytes(left), as_bytes(right)])`); any number
  of readers at their own pace, which skip ahead when a full ring behind, count what they lost and
  never return a torn record (the writer marks the bytes it is about to change before changing
  them). Records carry a tag, a sequence number and a time stamp on `megalink::now_ns()`, one
  monotonic clock for all processes (the clock DirectLink already used, now in `shmem::clock_ns`).
  `has_reader` / `has_writer` tell whether the other side is there; a writer whose process ended
  without letting go is replaced. `cargo ferritron sync` turns it on when the sources use
  `ferritron::megalink`. For Wipper (a recorder taking the master bus out of the DAW).
- Checked on Windows: 11 unit tests (order, wrapping, a reader left behind, no torn record with a
  writer thread at full speed, small buffers, record size limit, one writer and replacing a dead
  one, capacity from the first user, presence, **records from another process**) in debug and
  release, and `tests/megalink_alloc.rs` (`--features alloc-check`: 1000 blocks written and read
  with no allocation). Type-checked for x86_64-unknown-linux-gnu and aarch64-apple-darwin; not run
  there.

### The C ABI from one source

- The Rust structs are the source of the ABI's layout. `ferritron_core::abi_layout` names every
  field as C calls it; a test checks it against the Rust structs (size, alignment, every offset).
  From it come `include/ferritron_abi_layout.h` (static asserts on every size and offset, for 64-bit
  targets and wasm32, included by `ferritron_abi.h`), `bindings/csharp/FerritronAbi.g.cs` (the C#
  binding's explicit layouts use it and check every struct's size at registration) and
  `crates/ferritron-wam/web/abi.js`. `FERRITRON_UPDATE_ABI=1 cargo test -p ferritron-core --lib abi_layout`
  rewrites them; without it the test fails while one is out of date. `ferritron-wasm` checks its
  wasm32 constants against the same table.
- **Fixed: web builds (WAM) did not load since 2.0.** `guest.js` still required ABI version 1 and
  called the 1.x `process`. It now reads the generated layout, hands parameter changes over as
  ABI 3 queues and the block as `ferritron_process_data`. Checked in Node with the gain and
  sine-synth web bundles (parameters, notes, state); not run in a browser's AudioWorklet.

### Paths between shim and plugin

- `abi::EXTENSIONS` lists every extension; each path that stands between a shim and the plugin
  says how it answers each one (`abi::Coverage`: `Forward`, or `Unsupported` with the reason), and
  a test fails when an extension is missing from a path's list.
- The hot-reload proxy (`bundle --dev`) forwarded only latency, render and the editor; plugins in a
  dev bundle had no sleep, host edits, track info, main-thread requests, speaker layout, voices,
  role, description, editor size or aspect. It now forwards all of them to the code each instance
  runs, and gives the settings a shim made (role, host callbacks, track, layout) to the instance
  that replaces the old one on reload. ARA is not reloaded (documented).
- Process isolation also forwards describe, view-aspect and voices; WebAssembly isolation lists
  what it does not pass on.

### Shims

- One MIDI conversion: `ferritron_event_from_midi` / `ferritron_event_to_midi` in
  `ferritron_events.h` and `Event::from_midi` / `Event::to_midi` in the core, used by the VST2,
  CLAP and AAX shims and the LV2, AU and standalone adapters (six copies before). The AAX input
  did not take the key and velocity bytes as 7 bits.
- `tools/shim-tests`: the shared C helpers compiled as C11 and C++17 and compared with the Rust core
  (every MIDI status and velocity byte, note velocity rounding, the event sort, the silence test).
  Needs no SDK; the Windows workflow runs it.

### Runtime

- The worker pool is shared per vendor. 2.0 shared one Runtime between every Ferritron library in
  a process, whatever the vendor or Ferritron version. Runtime ABI version 2 has a vendor key
  (the plugin's `vendor`); `ferritron_runtime_v2` replaces `ferritron_runtime_v1`, so 2.0 and 2.1
  libraries keep separate pools.

### Optional parts of the core

- `mcp`, `directlink`, `share`, `isolation` and `hot-reload` are features of `ferritron-core` and
  `ferritron`, on by default. A plugin that turns the defaults off leaves them out (a gain plugin
  with CLAP only: 536 KB instead of 868 KB, release, Windows). `hmac`, `sha2` and `getrandom` are
  needed only with `mcp`.
- `cargo ferritron sync` keeps every default feature of a dependency that had them on, and turns on
  what the project file needs (`[mcp]`, `[isolation] mode = "process"`, `[view] process = true`,
  `[ara]`) and what the sources use (`ferritron::directlink`, `ferritron::share`).
- `#[ferritron::plugin]` stops the build with a message naming the feature when the project file
  needs one that is off. `bundle --dev` always turns `hot-reload` on.
- The workspace's `ferritron-core` dependency turns the core's defaults off; crates that use the
  core alone (the C++ and C# examples, `ferritron-mcp`) list the parts they need.

## 2.0.0 Alpha 1–4 (changes after 2.0.0)

- `[view] keep_aspect = true`: a resizable editor keeps the width : height of its default size (`ferritron.view-aspect.v1`; older cores return NULL). CLAP only for now: the shim gives the host the `preserve_aspect_ratio` hint and `adjust_size` follows the ratio; the VST3 and other shims do not yet.
- `ferritron::log`: the plugin's own log, kept in memory (panics caught in plugin code, GPU fallbacks). `ferritron-diag` adds it to reports (`Report::add_log`) and writes a report as plain text (`to_text`).
- AU (macOS): hosts found no editor. Nothing referred to `objc/view_factory.m`, so the linker dropped the Cocoa view class that `kAudioUnitProperty_CocoaUI` names; the class name now comes from that file, which keeps it in the binary. The view also asks the unit for its own view factory (`kFerritronProperty_ViewFactory`), so the same plugin loaded as AU and VST3 in one process makes its view with the right copy of the code. With this, AU, VST3 and CLAP were seen working on an Intel Mac (2.0.0 Alpha 4).
- GPU editors on macOS: a plain `CAMetalLayer`; CPU frames shown as the layer's contents without Metal; file dialogs (`NSOpenPanel` / `NSSavePanel`); `Ui::screen_rect` / `monitor_rect`. FNG finds fonts through CoreText on macOS. Type-checked; not checked on their own on a Mac.
- `process`: a block with no automation points, events or smoothing is one piece; `channels_mut` writes only the channels it lends.
- CLAP: each block costs about 12 ns less, and a host that passes separate input and output buffers 1.2 ns less per stereo frame (measured with Metis Clipper, 2026-11-30). `ferritron_copy_quiet` copies with `memcpy` and then tests the copy, stopping at the first loud sample (the loop that tested while copying was not vectorized by MSVC: 0.65 ns per sample); the shim reads the editor's edit count without its lock and locks only when edits wait; `get_extension` compares the two IDs the shim asks for on every block first. Output is bit for bit the same.
- Security: dependencies with RustSec advisories updated. wasmtime / wasmtime-wasi 50.0.1 → 50.0.3 (WebAssembly isolation; guest-triggered aborts, a WASI path escape on Windows that Ferritron did not expose, since guests get no folders), time 0.3.45 → 0.3.55, url 2.5.8 → 2.5.9, cookie → 0.18.3. wasmtime 50.0.3 needs Rust 1.97 or later for the `wasm` feature.
- Parameter queues (LV2, AU): two changes of one parameter at the same sample offset now keep the host's order, so the last one wins. `QueueBuilder` sorted them with an unstable sort and could end on the earlier value.
- `ferritron::diag::reveal` selects files whose path has spaces in Explorer (the quoted `/select,` argument made it open Documents).
- FNG: small text is no longer thin and grey (reported with Metis Clipper). Glyphs are rasterized without hinting and blended without gamma correction, so stems at small sizes were spread over two pixels at partial coverage, worst for light text on a dark ground. Now partial coverage of glyphs is raised for small sizes (stem darkening, as macOS and FreeType do): fully up to 11 device pixels, fading out by 26; full and empty pixels are unchanged. Both the CPU and the GPU renderer (they share `glyph::rasterize`).
- Editors no longer freeze the host's clicks (reported with Athena-LX, Athena DIXA and Dixastor: the editor kept animating while clicks did nothing, in the plugin and in the host's own windows, and dragging the window stuttered). Windows gives a thread its posted messages before its input; the view's frame ticks are posted, so with frames as long as the frame period a tick was always waiting and input never came through. Now (Windows) a tick that finds mouse or keyboard input waiting puts the frame off by 2 ms (four times in a row at most), and in GPU mode too a frame starts no sooner than twice the last one took on the UI thread (it was so only in CPU mode), so at least half of that thread stays free for the host.
- Editors can follow their window on the screen (from Dixastor's light reflections): `Ui::track_screen_position(true)` makes the view draw a frame whenever its window moved on the screen (a plugin's window is a child of the host's and is not told when that is dragged; the view compares `Ui::screen_rect` at each check of its timer). `Ui::monitor_rect()` gives the monitor the window is on (physical pixels). `Ui::set_screen_for_tests(window, monitor)` sets both for tests. Windows only for now; elsewhere both are `None`.
- Diagnostic reports: the `ferritron-diag` crate, `ferritron::diag` with the new `diag` feature (from Athena-QX's report, made general). `Report` (findings, sections of rows marked OK / CHECK / FAIL) written as a PDF with its data attached as JSON (`to_pdf`, `write_pdf`; no dependencies, standard Helvetica, so Latin text); `system::collect()` (OS, CPU, SIMD, memory, the host by its file name and version, the format this copy was loaded as; no user or computer name, no folder paths); `Graphics::current()` (with `gpu-view`); `RunStats`, relaxed atomics the audio thread updates per block (load against the real-time budget, late blocks, non-finite output) and the editor reads through `InstanceHandle::attach` / `shared`; `SelfTest` with a fixed test signal and block-size helpers for a plugin's own offline checks; `reveal()` shows the saved file. Used by Athena-LX. Type-checked for macOS, Linux and WebAssembly; run on Windows only.
- **Breaking (parameter storage, plan PM-1..PM-6):**
  - A `ParamCell` is 8 bytes: the value only. `ParamCell::set` is gone; `ParamCell::store` writes without telling anyone. Write through the set: `params.write(&params.gain, -6.0)` (kept in range) or `ParamSet::set_value(index, plain)`; both mark the change. `Process::migrate_state` may still store into cells: every parameter counts as changed after it.
  - A float parameter with `smooth` is a `SmoothedFloatParam` (16 bytes: the host's value and the smoothed one). `value()` and `target()` are unchanged; code that names the type of a smoothed field changes from `FloatParam`. `FloatParam::value()` is now one read.
  - Change tracking: every parameter set has a `ParamChanges` (one epoch, and one bit per parameter for the audio thread and for the worker). `ParamEpoch`, `ParamSet::epoch`, `ParamSet::bind_epoch`, `ParamCell::version` and `InstanceHandle::params_revision` are gone. `InstanceHandle::params_epoch()` and `Context::params_epoch()` return `u64` (no longer `Option`). A hand-written `ParamSet` implements `changes()` (hold a `ParamChanges::new(n)`); `shown()` publishes smoothed values.
  - `ctx.changed(&p)` is one table read and one bit test; `changed_indices()` visits only the set bits; the index of a cell comes from its offset inside `Params` (`ParamSet::index_of_cell`), not a search. `ramp`, `ramp_linear`, `is_smoothing` and `value_for` take any float parameter (`AnyFloatParam`).
  - Smoothing keeps a slot only for smoothed parameters.
  - `ParamInfo::text` is a `ParamText` (`Display(..)` or `Custom { format, parse, param }`) and `ParamScale::Custom` holds `param: ParamRef`, with the plugin's two functions shared by every parameter: the macro no longer writes two closures per parameter.
- **Breaking (C ABI 3, plan RT-4..RT-6, RT-8, RF-2, RF-3):** `FERRITRON_ABI_VERSION` is 3; v2 shims and plugins do not mix with it.
  - One `process` call per block. `ferritron_process_data` carries the sidechain, the transport, the offline flag (`FERRITRON_PROCESS_OFFLINE`) and which inputs are silent (`silent_inputs` with `FERRITRON_PROCESS_SILENCE_KNOWN`); `process` returns `ferritron_process_result { status, out_count }` (`FERRITRON_RESULT_OK`, `FERRITRON_RESULT_SILENT`). The `out_count` pointer, `ferritron.sidechain.v1`, `ferritron.transport.v1`, `ferritron.param-queues.v1` and `ferritron_sleep_api::silent` are gone; `ferritron.render.v1` stays for the notice before `activate`.
  - Parameter changes reach `process` only as one queue per parameter (`queues`); `events` carry notes, MIDI and per-note events. The shims no longer merge and sort parameter changes; the core no longer turns queues into events (`queued` pool and `events_with_queues` removed). Past 256 parameters in one block a shim sets the others' last values with `set_param` first.
  - Shims pass the host's silence flags (VST3 `silenceFlags`, CLAP `constant_mask`) or find silence while copying the input (`ferritron_copy_quiet`, -120 dBFS like the core, tested as bits: no slow denormal compares), so the core reads no input samples to decide sleeping. Helpers for shims: `ferritron_group_queues` (C), `abi::QueueBuilder` (Rust).
  - All shims (VST3, CLAP, VST2, AAX, LV2, AU, standalone, WebAssembly sandbox, isolation, hot reload), `ferritron.hpp` and the C# binding are on ABI 3. The WebAssembly host takes the guest's result through a hidden result pointer (the wasm32 C ABI) or a packed `i64`.
- `[process] automation = "ramp"` (plan RT-8): the block is not split; `ctx.param_ramps()` gives each control period's start and end value of every parameter that moves (`ParamRamp`), and `value()` reads the block's end value.
- `cargo ferritron sync` keeps `dsp` when the dependency had its default features on (it wrote `default-features = false` and dropped it).
- `[build] shuffle_layout = true` now takes effect (plan PX-5): in a build with a seed (`cargo ferritron bundle --shipping`), the parameters' order in memory (the fields of `Params` and of each group, `#[repr(C)]`) follows the seed; a new seed rebuilds the plugin. Indices, IDs and saved state do not change. Other builds keep the written order.
- The three `[build]` errors (`not-list`, `unknown-value`, `empty-list`) have English and Japanese texts in the editor's catalog.
- `extend::module::path()` builds for WebAssembly again (it returned the OS module's path unconditionally).
- **Breaking (build settings, plan BL-2):** the `ferritron` crate's default features are now only `dsp`. A plugin lists its formats (`features = ["vst3", "clap", ...]`), or names them in the project file's new `[build]` section (`formats`, `targets`, `post_link`, `shuffle_layout`) and runs `cargo ferritron sync <package>` to write them into Cargo.toml. `cargo ferritron bundle` builds `[build] formats` for each of `[build] targets`, and skips (and names) formats a target cannot have. New projects list the old default formats.
- `cargo ferritron bundle --fast` builds the `release-fast` profile (no LTO, 16 code units, incremental) to listen to; `--shipping` builds to ship: the `shipping` feature, remapped source paths, no symbols, Control Flow Guard (Rust and the format shims: `/guard:cf /GS`), a new build seed in `FERRITRON_BUILD_SEED` (or `--seed <hex>`), recorded with the formats and features in `target/bundled/<name>.build.json`. New projects get `dev` / `release-fast` / `release` profiles; the workspace has them too.
- Extension points (plan PX-1, PX-2, PX-4, PX-6, PX-7, PX-10): `Process::admit` (asked once before the first instance), `set_block_hook` (a function before and after the plugin in every block), `reserve_blob!` (room in the binary a tool fills after linking, `extend::find_blob`), `module::path()` / `module::sections()`, `background::schedule` (work at a randomized interval on Ferritron's pump thread), `halt()` (every instance goes silent, editors go blank, no new instance; the host keeps running). Example: `examples/extend-points`.
- `i18n::system_language()`: the OS user's language, ignoring Ferritron's settings and `FERRITRON_LANGUAGE` (for a product that must follow the OS, such as a demo). `FERRITRON_LANGUAGE` is a developer variable like the others: a `shipping` build does not read it.
- Idle hosts no longer wake Ferritron (plan ID-1..ID-6): the notification fallback and the instance watches run on one pump thread that looks every 30 ms only while audio runs or work waits, and otherwise sleeps until woken (a block wakes it once when audio starts again). The parallel workers park without a timeout. The VST3 shim's timer polls only instances with work and allocates nothing when idle.
- Automation queues no longer cost about 315 KB per VST3 instance (plan MW-1): the shim's and Ferritron's buffers come from process-wide pools (one per active instance, up to 32), claimed lock-free per block. `MemoryReport::shared` reports the pool.
- Translations are read from the `.ftl` files at build time (plan LD-1): a plugin parses no Fluent when it loads (only a user's language pack is parsed).
- Each parameter event is looked up and converted once per block instead of up to three times (RT-1); the transport is converted once per block (RT-7); the denormal guard writes MXCSR/FPCR only when the host has not set flush-to-zero already (RT-9).
- `ferritron-core` no longer depends on `ferritron-manifest` (and so on `toml` and `serde`) at run time (MW-6).
- GPU editors build only the backend they use: DX12 on Windows, Metal on Apple, Vulkan elsewhere (no OpenGL, no Vulkan on Windows; MW-8).
- Security (SC-1): web editors compare the page's host exactly (`ferritron.localhost.example.com` and user-info URLs are refused), refuse IPC from other pages, and serve every page with a Content-Security-Policy. (SC-3) Development environment variables (`FERRITRON_WEB_DIALOG_ANSWER`, `FERRITRON_MCP_TOKEN`/`_PORT`, `FERRITRON_SETTINGS_DIR`, `FERRITRON_PRESETS_DIR`, `FERRITRON_WORKERS`, `FERRITRON_MIDI_OUT`, `FERRITRON_ISA`, `WGPU_BACKEND`, `FERRITRON_GPU_POLICY`, `FERRITRON_WASM_NO_CACHE`, ...) are not read in `shipping` builds. (PX-9) Shipping builds give Ferritron's threads short neutral names.
- Smooth drawing (from Immerith FE's spectrum, used by Athena-QX): `Path::smooth_through` (a Catmull-Rom curve through every point, as cubic Béziers), `Path::monotone_through` (Fritsch-Carlson: never swings past the points, for steps, notches and peaks) and `Path::closed_to(baseline)` (the area under a curve). `Ui::frame_dt` (seconds since the previous frame, 0 at first, at most 0.25; set by `Ui::begin_frame`, which `FngAdapter` calls before `draw`) and `gpu_view::Ballistics` (fast rise, slow fall at the same speed on any refresh rate; `Ballistics::ANALYZER`). `renderer_info()` for diagnostics.
- dsp: the `Oversampler` accepts x32; cascade interpolation is faster (bench cases added).
- New in FNG: `Scene::backdrop_blur(rect, radius, blur)` blurs what is already drawn under a rounded rectangle (a frosted backdrop behind a panel), on the wgpu and the CPU backends.
- Sample-accurate automation ("sample" mode) no longer drops notes or fails the block when an event sits at the very end of the block.
- `ctx.changed()` / `changed_indices()` now also report a smoothed parameter while its smoothed value moves.
- A sleeping instance now wakes up when its sidechain input has sound.
- `ctx.transport()` now moves with each piece when Ferritron splits a block; new `ctx.block_offset()`.
- Preset values (`load_values`, `presets::load`) are what hosts read and save right away, not only after the next block.
- Loading a state now gives parameters it does not hold (added later) their default instead of keeping the current value.
- LV2: program changes and channel pressure (two-byte MIDI) reach the plugin.
- LV2: the transport position moves on between the host's position updates.
- A settings file that cannot be read is kept as `<name>.json.damaged-<time>` before it is written again.
- `on_notify` handlers of VST3, VST2 and AAX plugins always run on the host's main thread, even when it is busy for a while.
- GPU convolution: a tail block is no longer lost when the GPU thread holds its lock for a moment.
- GPU editors open again after a host unloads and reloads the plugin library.
- Web editors refuse to navigate away from the plugin's own pages and to open new windows.
- A panic in `migrate_state`, custom parameter text or scale functions, or an on_notify / on_message handler no longer reaches the host.
- VST3 and CLAP: when a block carries more events than the shim holds, notes are kept first and the extra parameter changes apply after the block in order.
- New: the C ABI has `reset` (at the end of the table); CLAP hosts' reset() now clears the plugin. C++ and C# headers updated.
- Saving state retries when the state grows between the size query and the copy, instead of saving zeros.
- `ctx.midi_out` keeps keys, controller numbers and values in 0..=127.
- A panic in a plugin's custom parameter scale no longer reaches the host from the wake-up check, the editor, or the instance handle's conversions.
- After the built-in bypass is turned off, the plugin is reset before it runs again: notes held across the bypass stop and old delay contents do not come back.
- Ferritron's notification and watch threads keep their DLL loaded, so a host that unloads the plugin while they sleep does not crash.
- All Notes Off and All Sound Off (CC 123, 120) release held notes for the silence check, so an instrument can sleep again.
- CLAP: the plugin reports the end of each voice (`CLAP_EVENT_NOTE_END`) when its note-off arrives, so hosts release per-voice modulation; `Process::REPORTS_VOICE_END` and `ctx.voice_ended` let a plugin report it when its release tail ends. NOTE_CHOKE arrives as a note-off. Overlapping notes on one key are no longer claimed.
- `VoiceMods` keeps a released voice's offsets until `end()`; a full table reuses released voices. A note ID alone reaches only the voice with that note ID.
- MIDI and parameter events a plugin sends with `midi_out` and `set_param` are placed at their offset in the host's block, not in the piece.
- A data stream written from two threads at once drops the second write instead of corrupting the buffer.
- MCP: removing an instance waits for a request the hub is serving on it, instead of letting it read freed memory. The capture follows sample rate changes and old WAV files are removed.
- MCP: the hub and the plugins prove that they hold the token (HMAC challenge and response) instead of sending it, so a program waiting on the port cannot take it. The token file is readable only by its owner on Unix.
- Isolation waits up to 30 s per block while the host renders offline and 5 s for the first block after activation; pipeline mode no longer allocates when a block is longer than the latency. (The host's offline flag now reaches the isolation client.)
- WebAssembly isolation: the guest is called by one thread at a time; parameter reads come from a host-side copy and edits reach the guest at the next block.
- WebAssembly isolation: a state larger than the guest's scratch area is not saved as zeros; the shims then save an empty state and a message goes to stderr.
- VST3: the main-thread poll skips instances the host destroyed during it, and on Windows a latency change found in setActive is reported on the next poll instead of from inside setActive.
- Web editors pause their refresh while a file dialog is open.
- Parameter IDs are checked against the program parameter and the VST3 MIDI controller range too.
- Documented the limits of [vst3] controller_id, LV2 presets, the standalone app and VST3 on Linux.
- wasm-sandbox: the WebAssembly guest builds again on Windows; a failed guest build now fails the build instead of embedding an empty module.
- WebAssembly plugins: the host passes the complete plugin table (reset), so the VST3 shim accepts them.
- MCP: a request line split across the 200 ms read timeout is no longer cut in two.
- Isolation: the child process knows when the host renders offline, so ctx.quality() is Best there too.
- WebAssembly isolation: parameter changes from the host's automation and from the guest update the host-side copy, so the controller and saved state stay in sync.
- WebAssembly isolation: the guest's output events (`ctx.set_param`, `ctx.midi_out`, voice ends) reach the host, and the host-side parameter copy follows the guest's own edits.
- Process isolation: the plugin's output events (`ctx.set_param`, `ctx.midi_out`, voice ends) come back from the child process to the host.
- VST2: the plugin's MIDI output (`audioMasterProcessEvents`) and its own parameter edits (`audioMasterAutomate`) reach the host. Not tested in a DAW.
- LV2: plugins have a MIDI output port (midi_out) that carries ctx.midi_out.
- LV2: a preset chosen inside the plugin survives saving and reopening the project; the host's port values no longer overwrite the restored state.
- LV2: the recorded port values are kept across deactivate and activate, so a host that re-sends unchanged values does not overwrite the plugin's state.
- Standalone: `ctx.midi_out` is sent on Windows and Linux to the MIDI output named in `standalone/midi-out.txt` (or the `FERRITRON_MIDI_OUT` variable); the names found are listed in `standalone/midi-out-ports.txt`.
- AU: MIDI output through `kAudioUnitProperty_MIDIOutputCallback`, and parameter-change notifications for the plugin's own edits. Type-checked only; not run on a Mac.
- AAX: the plugin's own parameter edits reach Pro Tools from the host timer. Compiled and linked against the AAX SDK 2.10; not run in Pro Tools.
- VST3 `[vst3] controller_id`: the controller's own instance is hidden from instances() and MCP, and the editor attaches to the processor's instance when the host connects them in one process.
- Windows GPU editors survive a lost GPU device: the shared device is replaced after a loss or an uncaptured wgpu error, and the editor is opened again on it (not tested on real device loss).
- A panic in an editor's window code stops that view from drawing instead of unwinding out of the host's window procedure.
- Input for a GPU editor no longer draws inside the input message; the frame is drawn by the next check, within one frame.
- Japanese and other IME text reaches GPU editors that take text, and the composition window sits at the editor's caret (`Ui::set_text_input`; not tested with a real IME).
- Losing the mouse capture while a button is held releases the button for the editor and frees a pointer lock.
- GPU editors read the refresh rate of the display their window is on, and surfaces are limited to the device's maximum texture size.
- The GPU convolver restarts its input stream when the GPU falls behind, instead of leaving the tail off for good; `Convolver::restarts()` counts the restarts. Not tested on a real stall.
- A GPU round that does not finish within two seconds, or a device call that panics, marks the convolver as lost: it then passes its input through (`Convolver::device_lost()`). Not tested on a real device loss.
- `Convolver::process` and `Graph::process` process blocks longer than `max_block` in pieces, so no frame is left unprocessed.
- The GPU thread sleeps until work arrives instead of waking every millisecond, and a thread that ended by panic is replaced by the next convolver or bank.
- `choose_keyed` reuses a placement by configuration key and accepts a fixed placement; the GPU nodes do not use it yet.
- Vulkan records a lost device and fence waits are bounded to two seconds; mixers and persistent modal banks then output silence. Not tested on a real device loss.
- The FNG mask atlas evicts its least recently used shelves when full instead of starting the frame over; masks past a frame's budget are kept for that frame only. GPU behaviour was not tested on a device that runs out of atlas space (not tested on real device loss either).
- The FNG CPU renderer keeps its buffers between frames, has `render_into` for caller-owned output in `Rgba8` or `Bgra8Premultiplied`, and refuses pictures larger than 16384 pixels a side instead of truncating them.
- Opacity groups in FNG composite only the part they drew; blurred shadows compute the flat interior once and cache their coverage per shape.
- FNG glyph masks (upright and outlined) share a 32 MB budget and are evicted oldest first; outlined glyphs are cached too.
- Layers in FNG are drawn at the zoom of the transform they are placed with (capped at 4096 pixels a side), so a zoomed layer is sharp on both backends.
- `Scene::push_clip_rect` documents that rectangle clips round to whole device pixels.
- The FNG editors (`FngAdapter`) are drawn on the CPU in the window when no GPU device can present to it or the device stays lost after three attempts (Windows only); the view tries the GPU again every five seconds. Setting `FERRITRON_GPU_VIEW=cpu` takes the CPU mode at once. Editors that need the GPU still do not open without one. The GPU path on device loss is not yet verified on a real device loss.
- The GPU convolver is built again on a new device after the GPU is lost (simulated by hand; not tested on a real device loss); `Convolver::rebuilds()` and `device_generation()` report it. Its input stream starts again from the current position.
- The shared Vulkan device is replaced after it is lost, at most once per five seconds while that fails; `PersistentModalBank::revive` and `TensorMixer::revive` build the bank or mixer again. Not tested on a real device loss.
- `Graph::placement` reports where a node runs and `Graph::set_placement` fixes it (rebuilding the node and preparing the graph again). GPU nodes remember their placement per configuration.
- A GPU node whose device is lost (`IirNode`, `KernelNode`, `MatrixMixerNode`) runs its CPU candidate from the next control period; the candidate starts empty, so filter and delay contents are not carried over. `Graph::take_latency_changed()` reports a latency change. Tested with hand-set loss flags; a real device loss was not tested.
- `Graph::prepare` calls each node's `revive`: a lost persistent kernel or Tensor-core mixer is built again (`PersistentModalBank::revive`, `TensorMixer::revive`) and the node returns to the GPU when that works. `ConvolverNode` has no CPU candidate and builds itself again on its own GPU thread. No retry every five seconds for the first two. Not tested on a real device loss.
- After the GPU is lost, the shared device is reopened on the next use, and every later call gets the same device; devices it replaced are kept until the process ends. Once the wgpu side has handed a device over, the Vulkan side does not open a device of its own after a loss; before any hand-over it still does. Not tested on a real device loss.
- A convolution called with a block longer than its `max_block` still processes the whole block. The first such call prints a warning from the GPU thread; the tail blocks the GPU cannot deliver in real time are counted by `missed_blocks()`. Build the convolver with a `max_block` at least as large as the host's block to avoid this. (Measured at real-time pace: 1024-sample calls with `max_block` 256 missed 5 of 300 calls in 6.4 s; with `max_block` 1024 none in a 2 s run.)
- FNG keys each path and glyph mask without its whole-pixel position or the target size, so one mask serves every whole-pixel position of a shape and survives a resized target; the offset is rounded to a quarter pixel (up to an eighth of a pixel shift), and shapes wider than 4000 pixels keep the old key.
- FNG keeps layer textures within the device's largest texture side by drawing the layer smaller and stretching it back when composited, so it is blurred rather than rejected; group textures are sized to their parent and are not limited separately.
- FNG images get a mip chain when they are stored, and both backends sample it by the same level of detail, so a large image drawn small no longer shimmers (nearest sampling still uses the full-size image).
- The FNG stroker keeps its buffers in the renderer, so a dashed or round-capped stroke no longer allocates each time it is drawn on the CPU backend.
- FNG CPU opacity groups store only the part they draw and give back unused buffers after two pictures; in a 2560 by 1440 test picture with nested groups the peak working set fell from about 140 MB to about 76 MB (measured, Windows).
- The GPU layer zoom test leaves out pixels whose alpha is 2/255 or less from its count of color differences, because straight color is noise there (the coverage rounding of the two backends still differs at those pixels; not fixed at its source).
- AAX: MIDI output through an output MIDI node. Compiled and linked against the AAX SDK 2.10; not run in Pro Tools.
- `cargo ferritron bundle --features` also packages formats that are off by default (VST 2, AAX) for plugins outside the Ferritron workspace; they were built but not packaged (`docs/external-fixes.md` X1).
- New in FNG: `Picture` (a recording placed again and again with `Scene::draw_picture`) and `Scene::draw_scene`; `Scene::inner_shadow`; `Scene::text_line` (a line placed by its baseline and an alignment), `Layout::baseline`, `Fonts::fit` (cut with an ellipsis to a width) and `TextStyle::letter_spacing` / `with_letter_spacing` (`TextStyle` built by hand needs the new field). `FngEditor::render_gpu`, `draw_without_gpu` and `draw_over` put an editor's own wgpu drawing between two FNG scenes. Taken from PanStudio (`docs/external-fixes.md` X4).
- FNG: a mask wider than the mask atlas (a full-window shadow on a large window) no longer puts later masks outside the atlas texture, which made wgpu report a validation error every frame (`docs/external-fixes.md` X3).
- New: `[bundle]` in the project file (`install`, `shortcuts`, `shortcut_prefix`) and `bundle --shortcuts` / `--no-shortcuts` / `--no-install`: install after every bundle, and shortcuts to each format's install folder next to the bundles (`_VST3 Plugins.lnk`, ...; symbolic links outside Windows). VST 2 has an install folder (`{VSTPLUGINS}`: the registry's `VSTPluginsPath`, else `%COMMONPROGRAMFILES%\VST2`). `--install` skips formats without an install folder (the standalone app) instead of failing (`docs/external-fixes.md` X2).

## 2.0.0 — 2026-11-10

**Ferritron 1.4.x and older are deprecated.** New plugins and fixes target 2.0.0. The plan and the
item-by-item results are in `release/plans/` (not exported). Everything marked as run was run on Windows (i7-10700KF, Windows 10).

### Moving up from 1.4.x

Details and a conversion table: `docs/migration-2.0.md`.

1. **Automation is applied per control period** (32 samples, `[process] automation = "control"`).
   `"sample"` restores 1.x timing; `"events"` hands the changes to the plugin
   (`ctx.param_events()`). Float parameters can glide with `smooth = "20ms"`.
2. **`Context` fields are methods**: `ctx.params()`, `ctx.io()`, `ctx.notes()`, `ctx.midi()`,
   `ctx.sample_rate()`, `ctx.quality()`, `ctx.transport()`. `Context` is `#[non_exhaustive]`.
3. **C ABI v2**: `process` takes a `ferritron_process_data*` (C++ and C# bindings moved).
4. **The built-in bypass** crossfades over 10 ms and delays the dry signal by the plugin's
   latency; while fully bypassed `process` is not called.
5. **GPU editors**: `gpu_view::Input` is `#[non_exhaustive]`; pointer events carry `modifiers`,
   `Wheel` has `delta_x`.
6. `FloatParam::value()` is the smoothed value; `target()` is the host's.
7. **`.frtx` project files are no longer read.** `cargo ferritron migrate-frtx <package>` renames
   them to `.ferritroject`.
8. **Windows VST3: explicit GUIDs show as written.** `[vst3] class_id`, `controller_id` and
   `compatibility.id` are stored in COM order on Windows, so hosts show them exactly as written
   (before, the first three fields appeared byte-swapped). Plugins that shipped with an explicit
   `class_id` list the old ID, as hosts showed it, under `compatibility.replaces`
   (`examples/multiband-test` does). IDs derived from `plugin.id` do not change.

9. **New fields** in public structs that code may build by hand: `TrackInfo` (`kind`, `location`,
   `channels`), `voice::Expression` (`tuning`, `volume`, `pan`, `vibrato`, `expression`; its
   default is now neutral: volume 1, pan 0.5), `ParamOptions` (`poly`); C: `ferritron_track_info`
   grew three fields and `ferritron_event` has a `voice` member (the event's size is unchanged).
   Add `..Default::default()` where you build them.
10. **Voice ends**: Ferritron reports the end of each CLAP voice (`NOTE_END`) when its note-off arrives.
    A plugin with a release tail sets `Process::REPORTS_VOICE_END` and reports the end itself with
    `ctx.voice_ended`. `VoiceMods` keeps a released voice's modulation until `end(id)` is called.
11. **`ctx.midi_out` and `ctx.set_param` events** are placed at their offset in the host's block, not in the
    piece Ferritron split the block into.

Parameter keys, parameter IDs, class IDs derived from `plugin.id` and saved states stay compatible:
states saved by 1.4.0 for 13 examples are kept in `tests/fixtures/1.4.0/` and loaded by tests
(`ferritron::testing::check_fixture`).

### Added

- **Parameter flow**: `[process]` (`automation`, `control_block`), `smooth` (linear, log, exp),
  `ctx.ramp`, `ctx.changed` / `any_changed` / `changed_indices`, `ctx.set_param` and `ctx.midi_out`
  (output events; VST3 run in a test host, CLAP built and not run), repeated parameters and groups
  (`[params.<group>] repeat = N`, `ctx.params().band[i].freq`), display formats (`display`,
  `format`, `digits`), factory presets (`[presets.<name>]`, `ferritron::presets`), polyphonic
  modulation in the core (`VoiceMods`, `ctx.value_for`), `Process::STATE_VERSION` and `migrate_state`.
- **Threads and memory**: `Process::scratch` and `ctx.scratch` (lent without allocating), workers
  (`#[ferritron::plugin(worker = ...)]`), `[streams]` and analysis taps (`examples/analyzer`),
  `InstanceHandle::attach` / `shared` / `is_editor_open`, `util::Swap`, `util::CachePadded`.
- **Settings across projects**: `ferritron::settings::<P>()` / `settings_for(id)` — one JSON file per
  plugin ID, safe for several processes, change callbacks. The web editor's `ferritron.settings`
  uses the same file inside a plugin.
- **`ferritron-dsp`** (`ferritron::dsp`, feature `dsp`, on by default): SIMD with run-time ISA choice,
  biquads (4 and 8 at once), delay lines, smoothing, sliding min/max, FFT, partitioned convolution,
  oversampling, dither and more. AVX2 and SSE2 run here; AVX-512 and NEON not run.
- **Ferritron Native Graphics** (`crates/ferritron-native-graphics`) and `FngEditor` / `FngAdapter`
  (feature `fng` of `ferritron-gpu-view`): drawn in a real VST3 window on Windows. macOS, iOS, Linux,
  Android and Web: type-checked or not built; not run.
- **Editors**: GPU editor frame pacing (no redraw while idle, DWM refresh), pointer lock, theme
  changes, `request_resize` and `scale_factor` (VST3); web editor theme, settings, a context menu of
  its own and file dialogs (Windows). The VST2 adapter gets editors (test host; not in a DAW).
- **VST3**: `[vst3] controller_id`, `compatibility` (`IRemapParamID` for the 1.3.0 built-in
  parameter IDs) and `moduleinfo.json`.
- **Notifications to the main thread**: `InstanceHandle::notify(code)` / `ctx.notify(code)` from any
  thread, the audio thread included (lock-free, no allocation; 64 codes wait at most, a code already
  waiting is not queued twice, overflow is counted), and `on_notify(|code, handle| ..)` on the main
  thread: delivered by the shims' main-thread poll (VST3, VST2, AAX every 30 ms; CLAP through
  `request_callback`), by a Ferritron thread for formats without one (LV2, standalone, AU, WAM),
  inside the plugin's process under isolation.
- **Presets in the formats**: plugins with `[presets]` get a hidden built-in "Program" parameter that
  becomes the VST3 program list (`IUnitInfo`, `kIsProgramChange`), CLAP `preset-load` and preset
  discovery, and VST2 programs; choosing one loads it on the main thread. User presets:
  `presets::save_user` / `user_list` / `load_user` / `delete_user` (JSON by parameter key in
  Ferritron's data folder), `presets::current`.
- **Per-note modulation from the host**: `poly = true` on a float parameter makes it modulatable per
  note in CLAP (`PARAM_MOD`, per note ID / key / channel, and for every note); CLAP note expressions and
  VST3 Note Expression (volume, pan, tuning, vibrato, expression, brightness) for instruments that
  set `Process::VOICES`, which CLAP `voice-info` reports. The plugin reads `ctx.voice_events()`;
  `VoiceMods::feed_note` / `feed_voice` turn them into per-voice offsets and `Expression`.
- **Watching instances and editors**: `instances_watch(|event| ..)` (added, removed, changed, parameters
  moved, editor opened / closed / focused) on one Ferritron thread for the whole process,
  `RedrawHandle::wake_on`, `editors::<P>()` in opening order, `SingletonView` (one editor does the
  shared work and hands it on), `InstanceHandle::params_revision`.
- **More of the mixer**: `TrackInfo::kind` (track, return, bus, master; CLAP), `location` (before or
  after the fader, panner; VST3) and `channels` (CLAP). No format tells mute, solo or the fader
  (`docs/host-mixer-info.md`).
- **Testing and measuring**: `tools/bench-fx` (`--json`, `--compare`, `--golden`), `AllocGuard`
  (feature `alloc-check`), and on `Harness`: `assert_no_alloc`, `measure_latency`, parameter access
  by index and ID, `flags`, `host_latency`, `load_values`, `set_automation_mode`, `process_events`,
  `param_event`, `memory_report`; `testing::check_latency`, `check_fixture`, `time_blocks`.
  `cargo ferritron check` (reported vs measured latency), `bundle --size`, `bundle --pgo` (steps
  written; not run: `llvm-tools` not at hand). `ferritron-testhost --bench N` times blocks through
  the VST3 / VST2 shim (S9) and, with `FERRITRON_ISOLATION=process`, through isolation (S7).

### Changed

- Dense automation: `process` runs once per control period instead of once per point, and only
  the last value of each parameter in a period is looked up and converted
  (8 parameters automated every sample, 512-sample blocks: 512 → 16 calls, 142.3 → 67.2 µs).
- The per-block cost without automation is the same as 1.4.0 (0.25 µs vs 0.29 µs at 512 samples).
- Process isolation maps shared memory by the real channel count and block length
  (about 41 KB per stereo instance at 512 samples, 2.1 MB before).
- Every adapter sorts events the same way: stable, O(n log n), no allocation (the LV2, AU, AAX and
  VST2 adapters allocated or sorted in O(n²) before; the LV2 adapter also allocated every block).
- Framework memory per instance is about 1.6 KB (1.4.0: about 1 KB). The bypass crossfade's copy of
  the input comes from a pool of four buffers shared by the process; with more than four instances
  crossfading in the same moment, the others switch without a fade.

### Fixed while validating

- The worker thread could outlive the plugin library: it is now joined when the last worker goes.
- CLAP: `clap_host_latency::changed` is called only inside `activate`; ports whose channel count has no
  speaker layout are no longer typed `surround`.
- C# binding: the plugin info struct had not been extended in 1.3.1 (CLAP read past it); NativeAOT finds the
  linker through `vswhere.exe` even when the Visual Studio installer is not on `PATH`.
- WebAssembly isolation (Level 2) had been left on C ABI v1 and did not load; it now speaks v2.
- `[companion]` in project files (`examples/csharp-gain`) was rejected by the project file check.

### Left for a later version

Host context menus, full screen, resizing in formats other than VST3, AudioSuite,
a 64-bit float audio path, the web editor's preset menu (`ferritron.presets`) and
focus report, LV2 presets, `poly` parameters as VST3 custom note expressions, mute / solo / fader of the
track (no format offers them). Reasons are in the results table.

## 1.4.0 — 2026-11-09

**Ferritron 1.3.0 and older are deprecated.** They get no fixes; `cargo ferritron bundle`
warns when a plugin is built on one. New work starts on 1.4.0.

This release was planned as 1.3.1 (`release/plans/ferritron-1.3.1-plan.md`); the change of the
reserved parameter IDs and of the built-in bypass makes it a minor version. The plan's items
that are not done are listed at the end of this section and move to 1.4.x.

### Moving up from 1.3.0 and older

1. Set `version = "1.4.0"` of `ferritron` and install the matching `cargo-ferritron`
   (`cargo install --path crates/ferritron-cli`): the plugin and the tool
   should be the same version.
2. **Reserved parameter IDs moved** to `0x40000000` and up (Bypass `0x40000000`, Quality
   +1, AI Access +2, instance and editor-size state +3..+6). Saved state keeps working
   (values are stored by key); **host automation and MIDI mappings of the built-in
   Bypass / Quality / AI Access written by 1.3.0 no longer connect.** Your own parameters
   keep their IDs. Pin one with `id = <n>` if you need a fixed value.
3. `PluginInfo` and `Setup` (public structs) have new fields, and `Context` has new ones:
   code that builds them by hand needs `..` or the new fields; plugins that use
   `#[ferritron::plugin]` are not affected.
4. Everything else is added behind new project-file keys: a plugin that does not use them
   keeps its parameter IDs, class IDs, bus layout and LV2 ports.
5. The built-in bypass is **not** yet the delay-line / crossfade version the plan wanted;
   it behaves as in 1.3.0 (P8 is not done).

### Added (verified on Windows with unit tests; formats as noted)

- **P1 explicit parameter IDs** — `id = <n>` (0 to 0x3FFFFFFF); omitted
  keeps the 1.3.0 hash. Duplicates and clashes with Ferritron's own IDs are
  compile errors. **Reserved IDs moved** to fixed values from `0x40000000`
  (Bypass `0x40000000`, Quality +1, AI Access +2, instance and editor-size
  state +3..+6). *Effect on existing projects:* host automation and MIDI
  mappings of the built-in Bypass / Quality / AI Access written by 1.3.0 no
  longer connect (their values are restored from the saved state by key). No
  VST3 `IRemapParamID` remap yet.
- **P3 custom text** — `text = "custom"` plus `Process::format_param_text` /
  `parse_param_text` (`ParsedText::{Value, Reject, Default}`); every host path
  uses them. **P4 scales** — `scale = "log" | { skew_center = v } | "custom"`
  (`Process::param_normalize` / `param_denormalize`); stored values stay plain.
  Ranges stay finite: show `-INF` through custom text. (Differs from the plan:
  the hooks are methods of `Process`, not a separate trait.)
- **P5** `[vst3] class_id` (GUID). `controller_id` / `compatibility` not yet.
- **P6** `[plugin] categories`, `[vst3] subcategories`, `[clap] features`.
- **P7** `initial` (new instance value; the host default stays `default`).
- **P9** `ctx.request_latency(n)`; VST3 `restartComponent(kLatencyChanged)`,
  CLAP `request_restart` + `latency.changed`. `Setup::latency`.
- **P10** `InstanceHandle::load_values` / `load_values_by_key`: applied
  together at the start of a block, no automation; VST3
  `kParamValuesChanged` + `setDirty`, CLAP `rescan(VALUES)`.
- **B4** `ctx.transport` (tempo, time signature, play state, beats, bar start,
  samples, loop) from VST3 and CLAP. Not carried across `[isolation]` yet.
- **B1 sidechain** — `[audio] sidechain = { channels = "main" | n }`,
  `ctx.sidechain()` (mono reads as L = R; `None` when not connected). VST3
  `kAux` bus (inactive until the host enables it), CLAP second input port.
- **B2 channels** — `[audio] channels = { min, max }` (up to 32) and `layouts`
  (names restrict the range), `Setup::layout` (`Speaker` per channel; VST3
  arrangements, CLAP default layouts by channel count). `AudioIo` and the ABI
  carry 32 channels. `unsupported = "passthrough"` is parsed but shims still
  refuse out-of-range layouts. CLAP does not use the `surround` extension yet,
  so its speakers come from the channel count.
- **B3 MIDI input** — `[plugin] midi_input = true` for effects;
  `ctx.midi` (`MidiKind`: notes, CC, pitch bend, channel and poly pressure,
  program change; `ctx.notes` stays). VST3: `IMidiMapping` with hidden
  parameters (ids from `0x40001000`, 16 channels x 131), legacy CC and poly
  pressure events; CLAP: all `CLAP_EVENT_MIDI` messages and pressure
  expressions. Only effects with `midi_input` get the hidden parameters.
- **Isolation** — sidechain, MIDI, speaker layout, transport and main-thread
  requests (latency) cross `[isolation] mode = "process"` through the shared
  memory (32 channels; about 2 MB per instance). Checked with the test host:
  the isolated plugin gives the same output as the in-process one.
- **LV2** — `lv2_port_plan` (one list for the Turtle file and the adapter):
  one port per channel, sidechain inputs, a MIDI atom port, a transport port
  (`time:Position`) for plugins that use the 1.3.0-new audio features. Plugins
  that use none keep exactly the 1.3.0 ports. Checked with a small LV2 host in
  `examples/multiband-test`.
- **VST 2** (`ferritron-vst2`, feature `vst2`, off by default, Windows tested)
  — `VST2_SDK_DIR`; **never fetched or shipped** (Steinberg no longer licenses
  it). Parameters, text, chunks, MIDI, transport, sidechain (the inputs after the
  main ones), up to 32 channels (`effSetSpeakerArrangement`), `effSetBypass`,
  latency changes (`audioMasterNeedIdle` -> idle -> `ioChanged`), `[vst2] unique_id`.
  **No editor yet.** Checked with a small VST 2 host in `examples/multiband-test`
  (`--features vst2-test`, needs your SDK); not tried in a DAW.
- **AAX** (compiled and linked with the real AAX SDK in this release; the shim built
  without changes; the ACF entry points are exported) — all MIDI messages,
  the transport (tempo, meter, play state, ticks, samples, loop), one
  registration per stem format inside the channel range (the default 1..2
  range still registers only stereo), latency and bulk value changes from the
  host timer. **Not run in Pro Tools** (no validator or Pro Tools here; PACE
  signing is needed anyway). **Sidechain**: AAX has one mono sidechain input,
  read as L = R; registered by repeating `StaticDescribe`'s work in the shim
  (it has no sidechain field) on an unused slot of the render info. Needs
  `AAX_SDK_DIR`; `Extensions/Topology` is now compiled in. AudioSuite is not covered.
- `cargo ferritron bundle <package> --features <list>` turns on formats that are
  off by default (VST 2 and AAX), through a feature of the plugin.
- **AU** (written, type-checked with `cargo check --target aarch64-apple-darwin`,
  never run on a Mac) — all MIDI messages and the host transport. No more than
  two channels, no sidechain, no latency notification yet.
- `unsupported = "passthrough"` (VST3, CLAP), CLAP `surround` extension,
  `[midi] vst3_cc = "host"`.
- **Ferritron Editor**: parameters keep and edit `id`,
  `initial`, `scale`, `text`, `automatable`, `hidden` (an update no longer drops
  them); `SetOption` for `plugin.midi_input` / `categories`, `[audio]`, `[midi]`,
  `[vst3]`, `[vst2]`, `[clap]`; `NewGuid`; `Describe` returns the new fields and
  `options`. The CLI has `option` and `guid` and `param --param-id/--initial/--scale/--text`.
  GUI: an "Audio & Formats" view and an Advanced section in the parameter sheet.
  **New look** — the Editor's own: a dark rack sidebar with a lit copper bar, warm
  paper and graphite surfaces over a faint measurement grid, square-cornered
  hardware-style controls, a monospaced voice for labels and keys, new accent
  colours (Copper, Verdigris, Indigo, Magenta, Moss, Steel; older choices fall back
  to Copper). Behaviour stays as the Human Interface Guidelines describe it
  (keyboard use, focus rings, Reduce Motion, light and dark, contrast).
  Checked in a browser with a stand-in for the Tauri bridge, and the Tauri app builds;
  not run as a window here.
- **R1** `AudioIo::channels_mut()` and `split_mut::<N>()`.
- **Testing** `Harness`: `process_with_sidechain`, `midi`, `set_layout`,
  `reactivate`, `host_param`, `normalized`, `set_normalized`, `text`,
  `parse_text`, `set_transport`, `take_main_requests`.

Not covered by the above: AUv3 does not use sidechain, MIDI, layouts or transport yet;
AU has no sidechain, no more than two channels and no latency notification yet. 

**Not done yet (moved to 1.4.x):** P2, P8, B5, R2–R5, E1–E13 (including the VST 2
editor), FNG (E3), F2, T1, N1–N6, and the docs for the finished items.

## 1.3.0 — 2026-11-08

Every platform: LV2, AUv3, AAX, standalone apps, iPhone and iPad, Android,
and the web (WAM 2.0), from the same plugin. Plugins built with 1.2 build
unchanged; parameter IDs and saved state stay valid. New default features
(`lv2`, `standalone`, `auv3`) add formats; `default-features = false` keeps
a plugin to the ones it lists.

### Added
- **LV2** (`ferritron-lv2`, feature `lv2`, default; Windows, macOS, Linux):
  written in Rust, no SDK. A control port per parameter (plain values,
  toggles, enumerations with their choices, units), MIDI for instruments
  (sample-accurate), state (one `atom:Chunk`), latency, freewheel (export
  quality), blocks of any length. The editor embeds through `ui:parent`
  (Windows, macOS), with `instance-access` for `ferritron.instance`. The
  Turtle files are generated from the project file. Plugin URI:
  `urn:ferritron:<plugin id>`.
- **Standalone apps** (`ferritron-standalone`, feature `standalone`,
  default): the plugin on its own with the computer's audio and MIDI
  (Windows: WASAPI and midir; macOS: Core Audio and Core MIDI; Linux: ALSA,
  no editor yet), its editor in the app's window, its state kept between
  runs. The app's executable is a launcher `cargo ferritron` compiles.
- **Android** (`--target android` / `aarch64-linux-android` /
  `x86_64-linux-android`): an APK built with the Android SDK's tools and a
  JDK (no Gradle): AAudio, `android.media.midi`, the plugin's HTML/JS editor
  in a WebView with the same `window.ferritron`, or an editor made from the
  parameters (with a keyboard for instruments). Signed with the debug key,
  or a release key (`FERRITRON_ANDROID_KEYSTORE`). Needs the Android NDK
  (new SDK id `ndk`, `ANDROID_NDK_HOME`).
- **AUv3** (`ferritron-auv3`, feature `auv3`, default; macOS, iPhone, iPad):
  an app extension inside the standalone app. It registers the AU v2 code
  in the extension and hands hosts an `AUAudioUnitV2Bridge` of it; on macOS
  the view is the plugin's editor. **iPhone / iPad** (`--target ios`): the
  app (RemoteIO, Core MIDI) with the AUv3; needs a Mac with Xcode.
- **AAX** (`ferritron-aax`, feature `aax`, off by default): a C++ shim on
  `AAX_CMonolithicParameters`, compiled with the developer's AAX SDK
  (new SDK id `aax`, `AAX_SDK_DIR`): parameters with the plugin's own text,
  Master Bypass, state as one chunk, MIDI for instruments, latency, the
  plugin's editor. Without the SDK the crate builds empty with a warning.
- **WAM 2.0** (`ferritron-wam`, `--target web`): the plugin as WebAssembly
  in an AudioWorklet, as a Web Audio Module any WAM 2.0 host loads, with
  sample-accurate automation and MIDI, state, latency, parameter info with
  keys and localized names, the plugin's web editor (or one made from the
  parameters) and a page to try it (`index.html`).
- C ABI: `ferritron.describe.v1`, the plugin as JSON (parameter keys,
  kinds, ranges, localized names and choices, editor messages).
- `cargo ferritron bundle --target web | android | ios` (and the full
  triples); format metadata keys `files` (templates with lists and
  sections), `assets`, `ui`, `launcher` / `launcher-kind`, `package` and
  `symbol-values`; templates get `{file}`, `{binary.uri}`, `{id.package}`.
- `ferritron_manifest`: `Manifest::host_params`, `template_scope`,
  `render`, `param_id` (the same as the core's, pinned by a test),
  `java_package`; `Manifest::view`.
- `ferritron_au::factory` (and `editor_view` on macOS) for adapters built on
  the AU v2; `ferritron-au` also builds for iOS (without the Cocoa view).

### Fixed
- WebAssembly: creating an instance no longer panics (no process ids there),
  which also broke isolation Level 2 guests built with 1.2.
- Android builds of the core (no POSIX shared memory: process isolation is
  not offered there).
- Mach-O bundles: nested code (frameworks, app extensions with their
  entitlements, the helper) is signed before the bundle.

## 1.2.0 — 2026-11-07

Instances that know themselves, their track and each other. Plugins built
with 1.1.x build unchanged; parameter IDs stay valid. State saved by 1.2
carries the instance ID and the store after the parameter entries; 1.1
reads such state and ignores both. 1.2 reads state of every earlier version.

### Added
- **Instance handles** (`ferritron::InstanceHandle`, `Send + Sync`, cheap to
  clone): the plugin gets its own in `Process::init` (new, called once
  after creation) and `Context::instance`, editors through `Ui::instance`
  (GPU) and `window.ferritron.instance` (web), any code through
  `ferritron::instances::<P>()` (the live instances of a plugin in the
  process) and `instances_revision()`. A handle:
  - `id()`: an `InstanceId` saved with the project, new for a duplicated
    instance (same state loaded while the original lives);
  - `track()`: `TrackInfo { name, color, index }` from the host (VST3
    `IInfoListener`, CLAP `track-info`), now for every plugin, not only
    with `[mcp]`;
  - `value` / `normalized` and `begin` / `set` / `end` / `edit`: change a
    parameter from any thread (not the audio thread) and tell the host as a
    gesture, so DAWs record automation on the right track;
  - `wake()`: a sleeping instance processes its next block (CLAP:
    `request_process`); edits through a handle and loaded state wake too;
  - `store()`: a key-value store (text or bytes) saved with the project;
  - `on_message` / `post`: JSON messages with the web editor.
- Web editors: `ferritron.send(obj)`, `ferritron.onMessage(fn)`,
  `ferritron.instance` (`{ id, track }`) and `ferritron.onInstanceChange(fn)`.
- GPU editors: `Input::Leave`; `Ui::set_cursor(Cursor::…)`;
  `Ui::redraw_handle()` (`RedrawHandle::request()` from any thread) and
  `Ui::request_redraw()`; editors also redraw when their instance (track,
  store) or the list of instances changes; `Ui::track()`, `Ui::track_name()`,
  `Ui::instance_id()`; `Ui::for_tests::<P>(w, h)` for unit tests of editor
  logic without host or GPU.
- Parameters: `automatable = false` and `hidden = true` in the project file
  (`ParamOptions`, `ParamSet::options`). VST3: no `kCanAutomate` /
  `kIsHidden`; CLAP: no `CLAP_PARAM_IS_AUTOMATABLE` / `CLAP_PARAM_IS_HIDDEN`.
  The Ferritron Editor's CLI takes `--hidden` and `--not-automatable`.
- Tests: `Harness::params()` (typed), `Harness::instance()`,
  `Harness::set_track()`, `Harness::send_message()`.
- `ferritron-testhost`: screenshots as PNG (`--bmp` for BMP);
  `--instances N` also with `--gui` (each instance told its own track);
  mouse scripts `--drag X0 Y0 X1 Y1`, `--move X Y`, `--wheel X Y N`, `--leave`.
- `cargo ferritron bundle` warns when the tool and the plugin's Ferritron
  versions differ.
- C ABI: `ferritron.host.v2` (`ferritron_host_callbacks2`: edits as
  gestures, `request_process`), `ferritron.track.v1` (`ferritron_track_info`),
  `FERRITRON_PARAM_HIDDEN`. The callbacks' `ctx` is the same pointer as the
  editor's `ferritron_view_host::ctx`, which is how editors find their instance.
- Example `examples/instances`: every instance with its track, levels set
  from any instance's editor, a note per track in the store.
- **SDK management**: one rule finds every SDK (`ferritron_build::sdk`): a
  version pinned in the project file (`[sdk] vst3 = "3.8.1"`), else `source`
  in `sdk.toml` (`auto`, `env`, `managed`, `path`), else the build stops and
  lists where it looked. Ferritron's SDK folder holds several versions side
  by side (`C:\Ferritron\SDK` or `~/Ferritron/SDK`, `FERRITRON_SDK_ROOT`).
  `cargo ferritron sdk status | list | available | fetch | use | source |
  remove`: `fetch` shows the license and asks before downloading from the
  publisher, checks each part (SHA-256, or the git commit of a tag archive)
  and leaves nothing behind on failure. New crate `ferritron-sdk` (catalog
  and fetching). Without `sdk.toml`, builds behave as in 1.1.
- **macOS targets**: `cargo ferritron bundle --target aarch64-apple-darwin |
  x86_64-apple-darwin | universal-apple-darwin` (bundle layout chosen by
  the target, not the computer; universal joined with lipo). From Windows or
  Linux through xclang (`cargo ferritron sdk fetch xclang`, then `fetch
  macos` for Apple's SDK under Apple's terms). macOS 13.0 minimum
  (`MACOSX_DEPLOYMENT_TARGET`). `cargo ferritron notarize <bundle>` (Mac,
  `xcrun notarytool`). Off a Mac, bundles are signed with `rcodesign` if
  installed.
- CI: `.github/workflows/macos.yml` bundles the examples on macOS and runs
  the VST3 validator, clap-validator and auval; optionally validates bundles
  cross-built on Windows.
- Ferritron Editor (closed source): SDK settings (source, version, fetch
  after the license sheet, delete), checks for newer SDKs and for a newer
  Editor; the Windows starter kit is also an installer
  (`Ferritron-StarterKit-<v>-windows-x64-setup.exe`, Inno Setup, per user),
  and an Editor installed with it updates itself: the new setup is
  downloaded in the background, checked against the release's SHA-256 and
  run without a window when the Editor quits. The Editor's program is
  `Ferritron Editor.exe` in every package.

### Changed
- **Project files are `<name>.ferritroject`**. `.frtx` is still read
  everywhere (build, CLI, Editor); a package with both is an error. New
  projects, the examples and locked projects (`.ferritroject-locked`;
  `.frtx-locked` still opens) use the new name.
- `ParamSet` gained `options` (default provided); `Context` and the
  `ferritron-core` state format gained the fields above. `Input` (GPU) has a
  new variant, `Leave`: an exhaustive `match` on it needs a new arm.

### Not in this release
- Instance handles, track info and editor messages need the plugin and its
  editor in the host's process: with `[isolation]` or `[view] process =
  true`, and during hot reload, `Ui::instance` is `None` and handles see no host.
- Audio Unit: edits through handles use `ferritron.host.v1` (one-shot
  edits); no track info.
- macOS: still not built or run on a Mac by the maintainers; the CI
  workflow is written but has not run yet. Cross-built bundles are "builds",
  not "runs", until a Mac validates them.
- From the PanStudio requests, still open: a 2D drawing helper with Japanese
  font fallback for GPU editors, native tooltips and menus, multichannel
  buses, transport, sidechain, smoothing and meter helpers, presets, undo,
  DirectLink discovery, groups, floating editor windows; the CLAP
  validator's denormal warning was not investigated (no validator here).

## 1.1.0 — 2026-11-07

Dynamic performance and faster editors. Plugins built with 1.0.x build
unchanged; parameter IDs and saved state stay valid (state saved by 1.1.0
may carry the new Quality switch, which 1.0.x ignores).

### Added
- **Sleeping on silence**: once a plugin's input has been silent (below
  -120 dBFS) for as long as its output can go on, `process` is no longer
  called and the output is silence; input, notes and parameter changes wake
  it in the same block. `Process::tail() -> Tail` says how long the output
  goes on: `Tail::Auto` (default: input and output silent and no note held
  for two seconds), `Tail::Samples(n)` or `Tail::Infinite`.
  Hosts are told: VST3 silence flags and `getTailSamples` (it reported
  "no tail" before, which let some hosts cut reverb tails), CLAP
  `CLAP_PROCESS_SLEEP`, constant mask and the `clap.tail` extension.
  C ABI extension `ferritron.sleep.v1`.
- **Export quality**: `Quality` (`Normal`, `Best`) in `Context::quality`
  and `Setup::quality`. Best while the host renders offline (export, bounce),
  Normal otherwise; VST3 now passes the host's per-block process mode, so the
  quality follows within the block. `[quality]` in the project file adds a
  "Quality" switch (Auto / Normal / Best; 音質: 自動 / 標準 / 最高) the user
  sets by hand; saved with the project, not automatable.
- Web editors: `[view] background = "#rrggbb"` (painted until the page
  draws, no white flash) and `[view] preload` (default true).
  `ferritron.builtins` gives the page the bypass and Quality switches.
- `Harness::set_offline` and `Harness::sleeping` for tests.
- `ferritron-testhost`: `timing:` lines, `FERRITRON_TESTHOST_OPEN_AFTER`,
  `FERRITRON_TESTHOST_REOPEN`; `FERRITRON_TRACE=1` traces editor and GPU
  start-up in plugins.

### Changed
- **Open source**: Ferritron is dual-licensed under MIT or Apache-2.0
  (`LICENSE-MIT`, `LICENSE-APACHE`). The Ferritron Editor (with project
  locks) is closed source and distributed on the Releases page, alone or in
  a starter kit with Ferritron.
- New-project templates moved from the Editor to `ferritron-manifest`
  (`Template`, `new_project`), so `cargo ferritron new` no longer depends on
  the Editor. New projects find the framework through `FERRITRON_HOME`, or
  above the running program (a checkout, or a starter kit's `ferritron/`
  next to `bin/`), instead of a path fixed at build time.
- **Web editors open fast** (Windows): WebView2's browser process is started
  asynchronously 250 ms after the first instance is created (not for
  instances a host only creates to scan) and kept by a hidden
  web view while instances exist; all editors share one environment.
  Opening went from 300 ms or more (and seconds while a previous browser was
  still shutting down) to about 60–80 ms.
- WebView2 data is kept per host program (`%LOCALAPPDATA%\Ferritron\WebView2\<host>`):
  two programs with different WebView2 options sharing one folder made the
  second one fail to open any editor (`ERROR_INVALID_STATE`), for example
  two DAWs open at once.
- **Right click** in web editors no longer shows the browser's menu; pages
  still receive `contextmenu` for menus of their own
  (`ferritron.nativeContextMenu = true` restores it). Browser shortcut keys
  (reload, print, find) are off.
- **WebAssembly plugins** keep their compiled module on disk
  (`%LOCALAPPDATA%\Ferritron\wasm`, keyed by the module and wasmtime's
  settings): loading went from about 190 ms to about 2 ms.
  `FERRITRON_WASM_NO_CACHE` turns it off.
- **GPU processing** starts only Vulkan (Metal on Apple) first instead of
  every wgpu backend, falling back to the others without a hardware GPU;
  `WGPU_BACKEND` overrides. The first activation went from about 790 ms to
  about 400 ms.

## 1.0.1 — 2026-11-07

Refactoring only: no change to the plugin API, the project file format, the
C ABI, parameter IDs or saved state. Plugins built with 1.0.0 build unchanged.

### Added
- `ferritron::VERSION`: the Ferritron version a plugin is built with.
- `cargo ferritron --version`.
- New projects (`cargo ferritron new`, Ferritron Editor) record the Ferritron
  version they were made with in their `ferritron` dependency.
- `crates/ferritron-build`: helpers shared by the build scripts (finding the
  developer's SDKs, error messages, `FERRITRON_SKIP_NATIVE`).

### Changed
- GPU editors (`ferritron-gpu-view`): the drawing, input and resize logic
  that the Windows and macOS views had twice is now one `Canvas`.
- GPU processing (`ferritron-gpu`): the shared GPU threads of convolvers and
  real-time IIR banks use one generic batcher (`batch.rs`) instead of two copies.
- Isolation (`ferritron-core`): the Win32 declarations that `os.rs` and
  `shm.rs` each had are in one module (`isolation/win32.rs`), and starting a
  child through `rundll32.exe` is one function used by plugins and editors in
  their own process.
- VST3, CLAP, ARA and test host build scripts use `ferritron-build`. The test
  host now checks that `VST3_SDK_DIR` / `CLAP_SDK_DIR` contain the SDK.
- Smaller cleanups: one parameter-type mapping in the macro, one Slang
  harness prelude, a state helper in the ABI tests, `cargo_program()` in the CLI.

## 1.0.0

The first version: VST3 / CLAP / ARA 2 / Audio Unit (macOS, not yet run on a
Mac), web and GPU editors, isolation levels 1–3, hot reload, GPU processing,
node graphs, Slang kernels, C++ / C# plugins, MCP, Ferritron Editor and
project locks. See `docs/architecture.md` (design doc up to v1.36).

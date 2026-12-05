//! Format-independent plugin API of Ferritron.
//!
//! Plugin code only ever talks to the types in this crate. Format adapters
//! (VST3, CLAP, AU, ...) translate between these types and the host.

pub mod abi;
pub mod abi_layout;
#[cfg(any(windows, unix))]
pub mod companion;
mod audio;
mod describe;
pub mod display;
#[cfg(all(feature = "directlink", any(windows, unix)))]
pub mod directlink;
pub mod i18n;
pub mod log;
#[cfg(all(feature = "megalink", any(windows, unix)))]
pub mod megalink;
#[cfg(all(feature = "share", any(windows, unix)))]
pub mod share;
#[cfg(any(windows, unix))]
// Used by `directlink`, `megalink` and `share`, and by the Runtime lookup on Unix.
#[cfg_attr(not(any(feature = "directlink", feature = "megalink", feature = "share", unix)), allow(dead_code))]
mod shmem;
#[cfg(any(windows, unix))]
pub mod mcp;
pub mod instance;
pub mod notify;
#[doc(hidden)]
pub mod param_watch;
pub mod watch;
pub mod isolation;
#[cfg(any(windows, unix))]
#[path = "module.rs"]
mod os_module;
pub mod extend;
pub use extend::{AdmitInfo, BlockHook, BlockInfo, background, halt, halted, module, set_block_hook};
mod parallel;
mod params;
pub(crate) mod pump;
mod plugin;
pub mod presets;
pub mod settings;
pub mod reload;
mod bypass;
mod smooth;
mod state;

/// Fuzz entry points (security hardening §9.5); only in `cargo fuzz` builds (`--cfg fuzzing`).
#[cfg(fuzzing)]
#[doc(hidden)]
pub mod __fuzz {
    /// The state blob a host hands back: the entry count and the key-value store block.
    pub fn state_store(data: &[u8]) {
        let _ = crate::state::store_of(data);
        let _ = crate::instance::read_store(data);
    }
}
pub mod stream;
pub mod testing;
#[cfg(feature = "alloc-check")]
pub mod alloc_check;
mod ui;
pub mod util;
pub mod voice;
pub mod worker;

#[doc(hidden)]
pub mod __private;

pub mod midi;
pub use midi::{MidiEvent, MidiKind, Sidechain, Speaker, SpeakerLayout};
pub mod transport;
pub use transport::Transport;
pub use audio::{AudioIo, ChannelsMut, MAX_CHANNELS};
pub use instance::{InstanceHandle, InstanceId, PluginLocation, Store, TrackInfo, TrackKind, instances, instances_of, instances_revision};
pub use watch::{InstanceEvent, SingletonView, Watch, editors, editors_of, instances_watch};
pub use presets::Preset;
pub use settings::{Settings, settings, settings_for};
#[doc(hidden)]
pub use param_watch::ParamWatch;
pub use smooth::Smoothing;
pub use voice::{Expression, VoiceId, VoiceMods};
pub use stream::{HasStreams, NoStreams, StreamEntry, StreamHub, StreamKind, StreamReader, StreamWriter, TapReader, TapWriter};
pub use worker::{ChangedParams, Handoff, Worker, WorkerContext};
pub use params::{ParamChanges, ParamReader, SmoothedFloatParam, Param, BoolParam, EnumParam, FloatParam, IntParam, ParamCell, ParamInfo, ParamKind, ParamOptions, ParamRef, ParamScale, ParamSet, ParamText, ParsedText};
pub use plugin::{ExpressionKind, VoiceEvent, VoiceEventKind, ScratchItem, ScratchSpec, AudioConfig, Context, NoteEvent, ParamEvent, ParamRamp, NoteKind, PluginInfo, PluginKind, Process, Quality, Setup, Tail};

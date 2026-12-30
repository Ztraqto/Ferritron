//! Format-independent plugin API of Ferritron.
//!
//! Plugin code only ever talks to the types in this crate. Format adapters
//! (VST3, CLAP, AU, ...) translate between these types and the host.

pub mod abi;
pub mod abi_layout;
mod audio;
#[cfg(any(windows, unix))]
pub mod companion;
mod describe;
#[cfg(all(feature = "directlink", any(windows, unix)))]
pub mod directlink;
pub mod display;
pub mod ear_safety;
#[doc(hidden)]
pub mod event_queue;
pub mod extend;
pub mod i18n;
pub mod instance;
pub mod isolation;
pub mod log;
#[cfg(any(windows, unix))]
pub mod mcp;
#[cfg(all(feature = "megalink", any(windows, unix)))]
pub mod megalink;
pub mod notify;
#[cfg(any(windows, unix))]
#[path = "module.rs"]
mod os_module;
#[doc(hidden)]
pub mod param_watch;
#[cfg(all(feature = "share", any(windows, unix)))]
pub mod share;
#[cfg(any(windows, unix))]
// Used by `directlink`, `megalink` and `share`, and by the Runtime lookup on Unix.
#[cfg_attr(
    not(any(feature = "directlink", feature = "megalink", feature = "share", unix)),
    allow(dead_code)
)]
mod shmem;
pub mod watch;
pub use extend::{
    AdmitInfo, BlockHook, BlockInfo, background, halt, halted, module, set_block_hook,
};
mod bypass;
mod parallel;
mod params;
mod plugin;
pub mod presets;
pub(crate) mod pump;
pub mod reload;
pub mod settings;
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
#[cfg(feature = "alloc-check")]
pub mod alloc_check;
pub mod stream;
pub mod testing;
mod ui;
pub mod util;
pub mod voice;
pub mod worker;

#[doc(hidden)]
pub mod __private;

pub mod midi;
pub use midi::{MidiEvent, MidiKind, Sidechain, Speaker, SpeakerLayout};
pub mod transport;
pub use audio::{AudioIo, ChannelsMut, MAX_CHANNELS};
pub use instance::{
    InstanceHandle, InstanceId, PluginLocation, Store, TrackInfo, TrackKind, instances,
    instances_of, instances_revision,
};
#[doc(hidden)]
pub use param_watch::ParamWatch;
pub use params::{
    BoolParam, EnumParam, FloatParam, IntParam, Param, ParamCell, ParamChanges, ParamInfo,
    ParamKind, ParamOptions, ParamReader, ParamRef, ParamScale, ParamSet, ParamText, ParsedText,
    SmoothedFloatParam,
};
pub use plugin::{
    AudioConfig, Context, ExpressionKind, NoteEvent, NoteKind, ParamEvent, ParamRamp, PluginInfo,
    PluginKind, Process, Quality, ScratchItem, ScratchSpec, Setup, Tail, VoiceEvent,
    VoiceEventKind,
};
pub use presets::Preset;
pub use settings::{Settings, settings, settings_for};
pub use smooth::Smoothing;
pub use stream::{
    HasStreams, NoStreams, StreamEntry, StreamHub, StreamKind, StreamReader, StreamWriter,
    TapReader, TapWriter,
};
pub use transport::Transport;
pub use voice::{Expression, VoiceId, VoiceMods};
pub use watch::{InstanceEvent, SingletonView, Watch, editors, editors_of, instances_watch};
pub use worker::{ChangedParams, Handoff, Worker, WorkerContext};

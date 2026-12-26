//! A Ferritron plugin written in Blood (`blood/plugin.blood`, with `bindings/blood`), built into
//! a native library that implements the C ABI itself. This crate is the plugin binary: the format
//! adapters, and an entry point that loads the Blood library from the plugin's folder.
//! `crates/ferritron-blood/tests` drives the library through the C ABI.

use ferritron_clap as _;
use ferritron_vst3 as _;

#[cfg(windows)]
const FILE: &str = "BloodGain.dll";
#[cfg(target_os = "linux")]
const FILE: &str = "BloodGain.so";
#[cfg(target_os = "macos")]
const FILE: &str = "BloodGain.dylib";

ferritron_macros::companion_web!(FILE, &[("gain", Float), ("invert", Bool)]);

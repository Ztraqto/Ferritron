use std::sync::atomic::{AtomicU64, Ordering};

/// The value range and type of a parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParamKind {
    Float { min: f64, max: f64 },
    Int { min: i32, max: i32 },
    Bool,
    Enum { choices: &'static [&'static str] },
}

/// How a float parameter's plain value maps to the normalized `0..=1` hosts
/// automate (`scale = ...` in the project file). Stored values are always plain.
#[derive(Debug, Clone, Copy)]
pub enum ParamScale {
    /// `min + n * (max - min)` (the default, and what 1.3.0 did).
    Linear,
    /// `min * (max / min)^n`: equal steps are equal ratios (frequencies). `min` must be above 0.
    Log,
    /// Linear, bent so that `center` sits at `n = 0.5` (`scale = { skew_center = 0 }`).
    Skew { center: f64 },
    /// The plugin's own: `Process::param_normalize` / `param_denormalize`, asked about `param`
    /// (the same two functions for every parameter: data, not code per parameter, PM-6).
    /// Called on any thread, so they must not allocate or lock.
    Custom {
        normalize: fn(ParamRef, f64) -> f64,
        denormalize: fn(ParamRef, f64) -> f64,
        param: ParamRef,
    },
}

/// Which parameter a hook of the plugin is asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParamRef {
    /// Position among the plugin's own parameters.
    pub index: usize,
    /// The parameter ID hosts know it by.
    pub id: u32,
    pub key: &'static str,
}

/// What a plugin's `parse_param_text` makes of the text a user typed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParsedText {
    /// The plain value.
    Value(f64),
    /// Not accepted: the value stays as it was.
    Reject,
    /// Let Ferritron's own parser try (number, unit suffix, choice names).
    Default,
}

/// How a parameter shows its value and reads typed text, as data (PM-6: no code per parameter).
#[derive(Debug, Clone, Copy)]
pub enum ParamText {
    /// A built-in format (`display = "db"` and friends in the project file).
    Display(crate::display::Display),
    /// The plugin's own (`text = "custom"`): `Process::format_param_text` / `parse_param_text`,
    /// asked about `param`. `format` returning `false` falls back to the default display.
    Custom {
        format: fn(ParamRef, f64, &mut dyn std::fmt::Write) -> bool,
        parse: fn(ParamRef, &str) -> ParsedText,
        param: ParamRef,
    },
}

impl ParamText {
    fn format(&self, plain: f64, out: &mut dyn std::fmt::Write) -> bool {
        match self {
            Self::Display(d) => d.format(plain, out),
            Self::Custom { format, param, .. } => format(*param, plain, out),
        }
    }

    fn parse(&self, text: &str) -> ParsedText {
        match self {
            Self::Display(d) => d.parse(text),
            Self::Custom { parse, param, .. } => parse(*param, text),
        }
    }
}

/// Static description of a parameter, generated from the project file (`.ferritroject`).
#[derive(Debug)]
pub struct ParamInfo {
    /// Stable ID derived from `key`; this is what hosts store in automation.
    pub id: u32,
    pub key: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub kind: ParamKind,
    /// Default value in plain units.
    pub default: f64,
    /// Plain <-> normalized mapping (floats only; others are linear).
    pub scale: ParamScale,
    /// The display and text input, if the project file asks for one.
    pub text: Option<ParamText>,
}

impl ParamInfo {
    /// Number of discrete steps: 0 for continuous parameters.
    pub fn step_count(&self) -> u32 {
        match self.kind {
            ParamKind::Float { .. } => 0,
            ParamKind::Int { min, max } => (max - min).max(0) as u32,
            ParamKind::Bool => 1,
            ParamKind::Enum { choices } => choices.len().saturating_sub(1) as u32,
        }
    }

    fn plain_range(&self) -> (f64, f64) {
        match self.kind {
            ParamKind::Float { min, max } => (min, max),
            ParamKind::Int { min, max } => (min as f64, max as f64),
            ParamKind::Bool => (0.0, 1.0),
            ParamKind::Enum { choices } => (0.0, choices.len().saturating_sub(1) as f64),
        }
    }

    /// Clamps a plain value into range and rounds it for discrete parameters.
    pub fn sanitize(&self, plain: f64) -> f64 {
        let (min, max) = self.plain_range();
        let clamped = if plain.is_nan() {
            self.default
        } else {
            plain.clamp(min, max)
        };
        if self.step_count() > 0 {
            clamped.round()
        } else {
            clamped
        }
    }

    /// Converts a plain value to the normalized `0.0..=1.0` range.
    pub fn normalize(&self, plain: f64) -> f64 {
        let (min, max) = self.plain_range();
        if max <= min {
            return 0.0;
        }
        let plain = self.sanitize(plain);
        let n = match self.scale {
            ParamScale::Linear => (plain - min) / (max - min),
            ParamScale::Log if min > 0.0 => (plain / min).ln() / (max / min).ln(),
            ParamScale::Log => (plain - min) / (max - min),
            ParamScale::Skew { center } => match skew(min, max, center) {
                Some(k) => ((plain - min) / (max - min)).powf(k),
                None => (plain - min) / (max - min),
            },
            ParamScale::Custom {
                normalize, param, ..
            } => normalize(param, plain),
        };
        if n.is_nan() { 0.0 } else { n.clamp(0.0, 1.0) }
    }

    /// Converts a normalized `0.0..=1.0` value to a plain value.
    pub fn denormalize(&self, normalized: f64) -> f64 {
        let (min, max) = self.plain_range();
        let n = if normalized.is_nan() {
            0.0
        } else {
            normalized.clamp(0.0, 1.0)
        };
        let plain = match self.scale {
            ParamScale::Linear => min + n * (max - min),
            ParamScale::Log if min > 0.0 && max > min => min * (max / min).powf(n),
            ParamScale::Log => min + n * (max - min),
            ParamScale::Skew { center } => match skew(min, max, center) {
                Some(k) => min + (max - min) * n.powf(1.0 / k),
                None => min + n * (max - min),
            },
            ParamScale::Custom {
                denormalize, param, ..
            } => denormalize(param, n),
        };
        self.sanitize(plain)
    }

    /// Formats a plain value for display, without the unit.
    pub fn format(&self, plain: f64) -> String {
        let plain = self.sanitize(plain);
        if let Some(text) = &self.text {
            let mut out = String::new();
            if text.format(plain, &mut out) {
                return out;
            }
        }
        match self.kind {
            ParamKind::Float { .. } => format!("{plain:.2}"),
            ParamKind::Int { .. } => format!("{}", plain as i64),
            ParamKind::Bool => if plain >= 0.5 { "On" } else { "Off" }.to_string(),
            ParamKind::Enum { choices } => choices[plain as usize].to_string(),
        }
    }

    /// Parses display text back to a plain value.
    pub fn parse(&self, text: &str) -> Option<f64> {
        if let Some(own) = &self.text {
            match own.parse(text) {
                ParsedText::Value(v) => return Some(self.sanitize(v)),
                ParsedText::Reject => return None,
                ParsedText::Default => {}
            }
        }
        let text = text.trim();
        let text = text.strip_suffix(self.unit).unwrap_or(text).trim();
        let value = match self.kind {
            ParamKind::Float { .. } | ParamKind::Int { .. } => text.parse().ok()?,
            ParamKind::Bool => match text.to_ascii_lowercase().as_str() {
                "on" | "true" | "1" => 1.0,
                "off" | "false" | "0" => 0.0,
                _ => return None,
            },
            ParamKind::Enum { choices } => {
                match choices.iter().position(|c| c.eq_ignore_ascii_case(text)) {
                    Some(index) => index as f64,
                    None => text.parse().ok()?,
                }
            }
        };
        Some(self.sanitize(value))
    }
}

/// The exponent that puts `center` at the middle of `min..max`, if it can.
fn skew(min: f64, max: f64, center: f64) -> Option<f64> {
    let mid = (center - min) / (max - min);
    (mid > 0.0 && mid < 1.0 && (mid - 0.5).abs() > 1e-12).then(|| 0.5f64.ln() / mid.ln())
}

/// One parameter's plain value: 8 bytes, lock-free, shared by the audio thread, the host's
/// threads and the editors (performance plan PM-1).
///
/// A cell knows nothing of its parameter set: [`store`](Self::store) only writes the value. A
/// write that readers must notice ([`Context::changed`](crate::Context::changed), the worker,
/// editors) goes through the set: [`ParamSet::set_value`] or [`ParamSet::write`], which also
/// mark the change.
#[derive(Debug)]
#[repr(transparent)]
pub struct ParamCell(AtomicU64);

impl ParamCell {
    pub const fn new(plain: f64) -> Self {
        Self(AtomicU64::new(plain.to_bits()))
    }

    pub fn get(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }

    /// Writes the value without telling anyone; true when it changed (the same value changes
    /// nothing). Use [`ParamSet::write`] unless the change is marked otherwise (Ferritron marks
    /// every parameter after `Process::migrate_state`, for one).
    pub fn store(&self, plain: f64) -> bool {
        let bits = plain.to_bits();
        self.0.swap(bits, Ordering::Relaxed) != bits
    }
}

/// Who reads the change bits of a parameter set (each has its own, PM-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum ParamReader {
    /// The plugin on the audio thread (`Context::changed`, `changed_indices`).
    Audio = 0,
    /// The plugin's worker (`Worker::params_changed`).
    Worker = 1,
}

const READERS: usize = 2;

/// Which parameters changed, one bit per parameter and reader, and one count of all value
/// changes (the epoch: unchanged means no value moved). Every parameter set has one (PM-2, PM-5).
///
/// A write sets the parameter's bit for every reader, then adds one to the epoch. A reader that
/// sees the epoch it saw last skips the bits; otherwise it takes its words (each swapped to 0).
#[derive(Debug)]
pub struct ParamChanges {
    epoch: AtomicU64,
    /// `READERS` runs of `words` words.
    bits: Box<[AtomicU64]>,
    words: usize,
}

impl ParamChanges {
    /// For a set of `n` parameters; every parameter starts as changed for every reader.
    pub fn new(n: usize) -> Self {
        let words = n.div_ceil(64).max(1);
        let bits: Box<[AtomicU64]> = (0..READERS * words).map(|_| AtomicU64::new(0)).collect();
        let me = Self {
            epoch: AtomicU64::new(1),
            bits,
            words,
        };
        me.mark_all(n);
        me
    }

    /// Words of bits per reader.
    pub fn words(&self) -> usize {
        self.words
    }

    /// The count of value changes (wraps).
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// Parameter `index` changed: its bit for every reader, then the epoch.
    pub fn mark(&self, index: usize) {
        self.mark_quiet(index);
        self.bump();
    }

    /// The bits only; call [`bump`](Self::bump) once after several (dense automation).
    pub fn mark_quiet(&self, index: usize) {
        let (w, b) = (index / 64, 1u64 << (index % 64));
        if w < self.words {
            for r in 0..READERS {
                self.bits[r * self.words + w].fetch_or(b, Ordering::Release);
            }
        }
    }

    /// Every one of `n` parameters changed (a state or preset load).
    pub fn mark_all(&self, n: usize) {
        for w in 0..self.words {
            let left = n.saturating_sub(w * 64);
            let mask = if left >= 64 {
                u64::MAX
            } else {
                (1u64 << left) - 1
            };
            for r in 0..READERS {
                self.bits[r * self.words + w].fetch_or(mask, Ordering::Release);
            }
        }
        self.bump();
    }

    /// Adds one to the epoch: something readers look at moved (a value, or one waiting to be applied).
    pub fn bump(&self) {
        self.epoch.fetch_add(1, Ordering::Release);
    }

    /// Takes `reader`'s bits into `out` (one word each; replaced, not added) and clears them.
    /// Returns whether any bit was set.
    pub fn take(&self, reader: ParamReader, out: &mut [u64]) -> bool {
        let base = reader as usize * self.words;
        let mut any = 0;
        for (w, o) in out.iter_mut().enumerate().take(self.words) {
            // A load first: most words are zero, and a swap would write the line.
            let cell = &self.bits[base + w];
            *o = if cell.load(Ordering::Relaxed) == 0 {
                0
            } else {
                cell.swap(0, Ordering::Acquire)
            };
            any |= *o;
        }
        any != 0
    }

    /// Heap bytes held.
    pub fn heap_bytes(&self) -> usize {
        self.bits.len() * size_of::<AtomicU64>()
    }
}

impl Default for ParamChanges {
    /// For a set without parameters.
    fn default() -> Self {
        Self::new(0)
    }
}

/// A typed parameter (`FloatParam`, `IntParam`, ...).
pub trait Param {
    fn param_cell(&self) -> &ParamCell;
}

macro_rules! typed_param {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        // Transparent: the generated `ParamSet::cell` finds the cell at the field's offset.
        #[derive(Debug)]
        #[repr(transparent)]
        pub struct $name(ParamCell);

        impl $name {
            pub const fn new(default: f64) -> Self {
                Self(ParamCell::new(default))
            }

            pub fn cell(&self) -> &ParamCell {
                &self.0
            }
        }

        impl Param for $name {
            fn param_cell(&self) -> &ParamCell {
                &self.0
            }
        }
    };
}

typed_param!(
    /// A continuous parameter (without `smooth`; see [`SmoothedFloatParam`]).
    FloatParam
);
typed_param!(
    /// An integer parameter.
    IntParam
);
typed_param!(
    /// An on/off parameter.
    BoolParam
);
typed_param!(
    /// A parameter that selects one of several named choices.
    EnumParam
);

impl FloatParam {
    /// The host's value (one read).
    pub fn value(&self) -> f32 {
        self.0.get() as f32
    }

    /// The value the host set: the same as [`value`](Self::value) without `smooth`.
    pub fn target(&self) -> f32 {
        self.0.get() as f32
    }
}

/// A float parameter with `smooth` in the project file (PM-4): the host's value and the
/// smoothed value the plugin reads, side by side (16 bytes).
#[derive(Debug)]
#[repr(C)]
pub struct SmoothedFloatParam {
    // First: the generated `ParamSet::cell` finds the cell at the field's offset.
    cell: ParamCell,
    shown: AtomicU64,
}

impl SmoothedFloatParam {
    pub const fn new(default: f64) -> Self {
        Self {
            cell: ParamCell::new(default),
            shown: AtomicU64::new(default.to_bits()),
        }
    }

    pub fn cell(&self) -> &ParamCell {
        &self.cell
    }

    /// The smoothed value at the start of the piece being processed (one read).
    pub fn value(&self) -> f32 {
        f64::from_bits(self.shown.load(Ordering::Relaxed)) as f32
    }

    /// The value the host set (no smoothing).
    pub fn target(&self) -> f32 {
        self.cell.get() as f32
    }

    /// Where the smoothing publishes the value [`value`](Self::value) reads.
    pub fn shown(&self) -> &AtomicU64 {
        &self.shown
    }
}

impl Param for SmoothedFloatParam {
    fn param_cell(&self) -> &ParamCell {
        &self.cell
    }
}

impl IntParam {
    pub fn value(&self) -> i32 {
        self.0.get() as i32
    }
}

impl BoolParam {
    pub fn value(&self) -> bool {
        self.0.get() >= 0.5
    }
}

impl EnumParam {
    /// Index of the selected choice.
    pub fn index(&self) -> usize {
        self.0.get() as usize
    }
}

/// How hosts may use a parameter: `automatable` and `hidden` in the
/// project file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParamOptions {
    /// Hosts offer it for automation (default true).
    pub automatable: bool,
    /// Hosts do not show it in their parameter lists (default false); it is
    /// still saved and the plugin's own editor may still show it.
    pub hidden: bool,
    /// Hosts may modulate it per note (`poly = true`, floats only): CLAP polyphonic modulation.
    /// The plugin reads per-voice values with `ctx.value_for`.
    pub poly: bool,
}

impl ParamOptions {
    pub const DEFAULT: Self = Self {
        automatable: true,
        hidden: false,
        poly: false,
    };
}

impl Default for ParamOptions {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The full parameter set of a plugin. Implemented by generated code; a hand-written set
/// holds its cells and a [`ParamChanges`] for them.
pub trait ParamSet: Default + Send + Sync + 'static {
    fn infos() -> &'static [ParamInfo];
    fn cell(&self, index: usize) -> &ParamCell;
    /// Maps a parameter ID to its index. Must not allocate or lock.
    fn index_of(id: u32) -> Option<usize>;
    /// Which parameters changed (see [`ParamChanges`]).
    fn changes(&self) -> &ParamChanges;
    /// How the parameter at `index` is smoothed (`smooth` in the project file).
    fn smoothing(index: usize) -> Option<crate::smooth::Smoothing> {
        let _ = index;
        None
    }
    /// Where the smoothed value of the parameter at `index` is published (its
    /// [`SmoothedFloatParam::shown`]); `None` for the others.
    fn shown(&self, index: usize) -> Option<&AtomicU64> {
        let _ = index;
        None
    }
    /// Options of the parameter at `index` (see [`ParamOptions`]).
    fn options(index: usize) -> ParamOptions {
        let _ = index;
        ParamOptions::DEFAULT
    }
    /// The streams declared under `[streams]` (generated code overrides this).
    fn stream_hub(&self) -> Option<&crate::stream::StreamHub> {
        None
    }
    /// Index of the parameter with key `key` (generated code: a sorted table and a binary search).
    fn index_of_key(key: &str) -> Option<usize> {
        Self::infos().iter().position(|i| i.key == key)
    }
    /// Index of the parameter whose cell this is (generated code: one table read, PM-3).
    fn index_of_cell(&self, cell: &ParamCell) -> Option<usize> {
        (0..Self::infos().len()).find(|&i| std::ptr::eq(self.cell(i), cell))
    }
    /// Sets the parameter at `index` to a plain value (kept as given: sanitize first) and marks
    /// it changed. True when the value changed.
    fn set_value(&self, index: usize, plain: f64) -> bool {
        let changed = self.cell(index).store(plain);
        if changed {
            self.changes().mark(index);
        }
        changed
    }
    /// Sets parameter `p` of this set to a plain value, kept in its range, and marks it changed
    /// (`Process::migrate_state`, an editor's own code: `params.write(&params.gain, -6.0)`).
    fn write(&self, p: &impl Param, plain: f64) -> bool {
        match self.index_of_cell(p.param_cell()) {
            Some(i) => self.set_value(i, Self::infos()[i].sanitize(plain)),
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(kind: ParamKind, default: f64) -> ParamInfo {
        ParamInfo {
            id: 1,
            key: "p",
            name: "P",
            unit: "dB",
            kind,
            default,
            scale: ParamScale::Linear,
            text: None,
        }
    }

    #[test]
    fn float_normalization_roundtrip() {
        let p = info(
            ParamKind::Float {
                min: -60.0,
                max: 12.0,
            },
            0.0,
        );
        assert_eq!(p.normalize(-60.0), 0.0);
        assert_eq!(p.normalize(12.0), 1.0);
        assert!((p.denormalize(p.normalize(-6.0)) + 6.0).abs() < 1e-9);
        assert_eq!(p.denormalize(2.0), 12.0);
    }

    #[test]
    fn discrete_values_are_rounded() {
        let p = info(ParamKind::Int { min: 0, max: 4 }, 0.0);
        assert_eq!(p.step_count(), 4);
        assert_eq!(p.denormalize(0.6), 2.0);
        let e = info(
            ParamKind::Enum {
                choices: &["A", "B", "C"],
            },
            0.0,
        );
        assert_eq!(e.denormalize(1.0), 2.0);
        assert_eq!(e.format(1.0), "B");
    }

    #[test]
    fn parse_accepts_display_text() {
        let p = info(
            ParamKind::Float {
                min: -60.0,
                max: 12.0,
            },
            0.0,
        );
        assert_eq!(p.parse("-6.5 dB"), Some(-6.5));
        assert_eq!(p.parse("100"), Some(12.0));
        assert_eq!(p.parse("abc"), None);
        let b = info(ParamKind::Bool, 0.0);
        assert_eq!(b.parse("On"), Some(1.0));
        let e = info(
            ParamKind::Enum {
                choices: &["Low", "High"],
            },
            0.0,
        );
        assert_eq!(e.parse("high"), Some(1.0));
    }

    /// PM-2: each reader takes its own bits once; the epoch moves with every change.
    #[test]
    fn change_bits_are_per_reader_and_taken_once() {
        let c = ParamChanges::new(130);
        assert_eq!(c.words(), 3);
        let mut out = [0u64; 3];
        assert!(
            c.take(ParamReader::Audio, &mut out),
            "a new set reports every parameter"
        );
        assert_eq!(out, [u64::MAX, u64::MAX, 0b11]);
        assert!(!c.take(ParamReader::Audio, &mut out));
        assert_eq!(out, [0; 3]);
        let e = c.epoch();
        c.mark(1);
        c.mark(129);
        assert_eq!(c.epoch(), e + 2);
        assert!(c.take(ParamReader::Audio, &mut out));
        assert_eq!(out, [0b10, 0, 0b10]);
        // The worker still has everything from the start, and the new marks.
        assert!(c.take(ParamReader::Worker, &mut out));
        assert_eq!(out, [u64::MAX, u64::MAX, 0b11]);
        c.mark_quiet(64);
        assert_eq!(c.epoch(), e + 2, "quiet marks leave the epoch to one bump");
        c.bump();
        assert!(c.take(ParamReader::Worker, &mut out));
        assert_eq!(out, [0, 1, 0]);
    }

    #[test]
    fn a_cell_is_eight_bytes_and_a_smoothed_float_sixteen() {
        assert_eq!(size_of::<ParamCell>(), 8);
        assert_eq!(size_of::<FloatParam>(), 8);
        assert_eq!(size_of::<SmoothedFloatParam>(), 16);
        let c = ParamCell::new(1.0);
        assert!(!c.store(1.0), "the same value is no change");
        assert!(c.store(2.0));
        assert_eq!(c.get(), 2.0);
    }

    #[test]
    fn degenerate_ranges_do_not_divide_by_zero() {
        let p = info(ParamKind::Int { min: 3, max: 3 }, 3.0);
        assert_eq!(p.normalize(3.0), 0.0);
        let e = info(ParamKind::Enum { choices: &["Only"] }, 0.0);
        assert_eq!(e.step_count(), 0);
        assert_eq!(e.denormalize(1.0), 0.0);
    }
}

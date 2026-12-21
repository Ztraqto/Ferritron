//! Code generation from the project file (parsed by `ferritron-manifest`).

use std::fmt::Write;

pub use ferritron_manifest::{Kind, Manifest, parse};

fn f64_lit(v: f64) -> String {
    format!("{v:?}_f64")
}

/// The `ferritron` type of a parameter of `kind`.
fn param_type(p: &ferritron_manifest::Param) -> &'static str {
    match &p.kind {
        // A smoothed float holds its smoothed value beside the host's (PM-4).
        Kind::Float { .. } if p.smooth.is_some() => "SmoothedFloatParam",
        Kind::Float { .. } => "FloatParam",
        Kind::Int { .. } => "IntParam",
        Kind::Bool => "BoolParam",
        Kind::Enum { .. } => "EnumParam",
    }
}

/// A parameter key or group name as a Rust field name: Rust keywords (`type`, `mod`, ...) become raw identifiers.
fn ident(name: &str) -> String {
    const KEYWORDS: [&str; 45] = [
        "as", "async", "await", "break", "const", "continue", "dyn", "else", "enum", "extern",
        "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut",
        "pub", "ref", "return", "static", "struct", "trait", "true", "type", "unsafe", "use",
        "where", "while", "abstract", "become", "box", "do", "final", "macro", "override", "priv",
        "typeof", "unsized", "virtual",
    ];
    if KEYWORDS.contains(&name) {
        format!("r#{name}")
    } else {
        name.to_string()
    }
}

/// The `ferritron::display::Display` expression of a parameter's `display` / `format`.
fn display_expr(d: &ferritron_manifest::DisplaySpec, kind: &Kind) -> String {
    use ferritron_manifest::DisplayKind as K;
    let base = match &d.kind {
        K::Db => {
            // A range that reaches -60 dB or lower ends in "-INF dB" (a fader's bottom is off).
            let inf = match kind {
                Kind::Float { min, .. } if *min <= -60.0 => {
                    format!(".with_inf_at({})", f64_lit(*min))
                }
                _ => String::new(),
            };
            format!("::ferritron::display::Display::db(){inf}")
        }
        K::Hz => "::ferritron::display::Display::hz()".to_string(),
        K::Percent => "::ferritron::display::Display::percent()".to_string(),
        K::Ms => "::ferritron::display::Display::ms()".to_string(),
        K::Note => "::ferritron::display::Display::note()".to_string(),
        K::Ratio => "::ferritron::display::Display::ratio()".to_string(),
        K::Template(t) => format!("::ferritron::display::Display::template({t:?})"),
    };
    if d.digits > 0 {
        format!("{base}.with_digits({})", d.digits)
    } else {
        base
    }
}

/// `band` gives `BandParams`, `xy_pad` gives `XyPadParams`.
fn group_type(name: &str) -> String {
    let camel: String = name
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                .unwrap_or_default()
        })
        .collect();
    format!("{camel}Params")
}

/// What the VST3 shim needs beyond `PluginInfo`, as bytes (`ferritron_vst3_options`):
/// `version = 1`, flags (1 controller class, 2 compatibility class), controller ID, compatibility
/// class ID, the number of replaced class IDs and those (16 bytes each, in the order written),
/// then the number of parameter ID pairs and each pair `(old, new)` as little endian `u32`
/// (Ferritron 1.3.0 IDs of the built-in parameters and the IDs they have now: `IRemapParamID`).
pub fn vst3_options(m: &Manifest, windows: bool) -> Vec<u8> {
    // Explicit GUIDs are stored in COM order on Windows so hosts show them as written.
    let tuid = |b: [u8; 16]| {
        if windows {
            ferritron_manifest::windows_tuid(&b)
        } else {
            b
        }
    };
    let mut out = vec![1u8, 0];
    let controller = m.vst3_controller_id;
    let compat = m.vst3_compat.as_ref();
    out[1] = u8::from(controller.is_some()) | u8::from(compat.is_some()) << 1;
    out.extend_from_slice(&controller.map_or([0; 16], tuid));
    out.extend_from_slice(&compat.map_or([0; 16], |c| tuid(c.id)));
    let replaces = compat.map_or(&[][..], |c| &c.replaces[..]);
    out.push(replaces.len().min(255) as u8);
    for old in replaces.iter().take(255) {
        out.extend_from_slice(old);
    }
    let keys = ["ferritron.bypass", "ferritron.quality", "ferritron.mcp"];
    out.push(keys.len() as u8);
    for key in keys {
        out.extend_from_slice(&ferritron_manifest::legacy_reserved_id(key).to_le_bytes());
        out.extend_from_slice(&ferritron_manifest::reserved_id(key).to_le_bytes());
    }
    out
}

#[cfg(test)]
pub fn generate(m: &Manifest, self_ty: &str, manifest_path: &str) -> String {
    generate_with(m, self_ty, manifest_path, None)
}

/// A build seed (any text) as a number (FNV-1a).
pub fn seed_of(seed: &str) -> u64 {
    seed.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Puts `items` in an order that follows `seed` (Fisher-Yates with xorshift); `None` keeps it.
fn shuffled<T>(mut items: Vec<T>, seed: Option<u64>) -> Vec<T> {
    let Some(seed) = seed else { return items };
    let mut x = seed | 1;
    for i in (1..items.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        items.swap(i, (x % (i as u64 + 1)) as usize);
    }
    items
}

/// The generated code. `shuffle`: the build seed when `[build] shuffle_layout` asks for the
/// parameters' memory order to follow it (PX-5); their indices and IDs do not change.
pub fn generate_with(
    m: &Manifest,
    self_ty: &str,
    manifest_path: &str,
    shuffle: Option<u64>,
) -> String {
    let n = m.params.len();
    let mut s = String::new();
    let w = &mut s;

    // Rebuild the plugin whenever the project file changes.
    writeln!(
        w,
        "const _: &[u8] = ::core::include_bytes!({manifest_path:?});"
    )
    .unwrap();
    // A shuffled layout: rebuild when the seed changes (cargo tracks variables read with `option_env!`).
    let repr = if shuffle.is_some() {
        writeln!(w, "const _: ::core::option::Option<&str> = ::core::option::Option::Some(::core::env!(\"FERRITRON_BUILD_SEED\"));").unwrap();
        "#[repr(C)]\n"
    } else {
        ""
    };

    // One struct per repeated group (`[params.band] repeat = 6` gives `BandParams`, used as `band: [BandParams; 6]`).
    for g in &m.groups {
        writeln!(w, "/// One copy of the `{}` parameter group.", g.name).unwrap();
        writeln!(w, "{repr}pub struct {} {{", group_type(&g.name)).unwrap();
        let fields: Vec<String> = g
            .fields
            .iter()
            .enumerate()
            .map(|(f, field)| {
                format!(
                    "    pub {}: ::ferritron::{},",
                    ident(field),
                    param_type(&m.params[g.first + f])
                )
            })
            .collect();
        for line in shuffled(fields, shuffle.map(|s| s ^ seed_of(&g.name))) {
            writeln!(w, "{line}").unwrap();
        }
        writeln!(w, "}}").unwrap();
    }

    // `[streams]`: one writer per entry (`ctx.streams().<key>`), and the hub the instance and editors read through.
    if !m.streams.is_empty() {
        writeln!(
            w,
            "/// The streams of the project file's `[streams]`: `ctx.streams().<key>`."
        )
        .unwrap();
        writeln!(w, "pub struct Streams {{").unwrap();
        for st in &m.streams {
            writeln!(
                w,
                "    pub {}: ::ferritron::{},",
                ident(&st.key),
                if st.tap { "TapWriter" } else { "StreamWriter" }
            )
            .unwrap();
        }
        writeln!(w, "    __hub: ::ferritron::StreamHub,").unwrap();
        writeln!(w, "}}").unwrap();
        writeln!(
            w,
            "impl ::core::default::Default for Streams {{ fn default() -> Self {{"
        )
        .unwrap();
        for st in &m.streams {
            let ctor = if st.tap { "TapWriter" } else { "StreamWriter" };
            writeln!(
                w,
                "    let {} = ::ferritron::{ctor}::new({:?}, {});",
                ident(&st.key),
                st.key,
                st.len
            )
            .unwrap();
        }
        let entries: Vec<String> = m
            .streams
            .iter()
            .map(|st| format!("{}.entry()", ident(&st.key)))
            .collect();
        writeln!(
            w,
            "    let __hub = ::ferritron::StreamHub::new(::std::vec![{}]);",
            entries.join(", ")
        )
        .unwrap();
        let fields: Vec<String> = m.streams.iter().map(|st| ident(&st.key)).collect();
        writeln!(w, "    Self {{ {}, __hub }}", fields.join(", ")).unwrap();
        writeln!(w, "}} }}").unwrap();
    }

    writeln!(
        w,
        "/// Parameters generated from the project file (`.ferritroject`)."
    )
    .unwrap();
    writeln!(w, "{repr}pub struct Params {{").unwrap();
    let mut fields = Vec::new();
    for p in &m.params {
        match p.group {
            None => fields.push(format!(
                "    pub {}: ::ferritron::{},",
                ident(&p.key),
                param_type(p)
            )),
            Some(r) if r.instance == 0 && r.field == 0 => {
                let g = &m.groups[r.group];
                fields.push(format!(
                    "    pub {}: [{}; {}],",
                    ident(&g.name),
                    group_type(&g.name),
                    g.repeat
                ));
            }
            Some(_) => {}
        }
    }
    for line in shuffled(fields, shuffle) {
        writeln!(w, "{line}").unwrap();
    }
    if !m.streams.is_empty() {
        writeln!(w, "    __streams: Streams,").unwrap();
    }
    writeln!(
        w,
        "    #[doc(hidden)]\n    pub __changes: ::ferritron::ParamChanges,"
    )
    .unwrap();
    writeln!(w, "}}").unwrap();

    writeln!(
        w,
        "impl ::core::default::Default for Params {{ fn default() -> Self {{ Self {{"
    )
    .unwrap();
    writeln!(w, "    __changes: ::ferritron::ParamChanges::new({n}),").unwrap();
    if !m.streams.is_empty() {
        writeln!(w, "    __streams: ::core::default::Default::default(),").unwrap();
    }
    // A new instance starts at `initial` when the project file has one; hosts are still told `default`.
    let start_value = |i: usize, p: &ferritron_manifest::Param| match p.initial {
        Some(v) => f64_lit(v),
        None => format!("__FERRITRON_PARAMS[{i}].default"),
    };
    for (i, p) in m.params.iter().enumerate() {
        let ty = param_type(p);
        match p.group {
            None => writeln!(
                w,
                "    {}: ::ferritron::{ty}::new({}),",
                ident(&p.key),
                start_value(i, p)
            )
            .unwrap(),
            Some(r) if r.instance == 0 && r.field == 0 => {
                let g = &m.groups[r.group];
                let nf = g.fields.len();
                writeln!(
                    w,
                    "    {}: ::core::array::from_fn(|__i| {} {{",
                    ident(&g.name),
                    group_type(&g.name)
                )
                .unwrap();
                for (f, field) in g.fields.iter().enumerate() {
                    let q = &m.params[g.first + f];
                    let value = match q.initial {
                        Some(v) => f64_lit(v),
                        None => {
                            format!("__FERRITRON_PARAMS[{} + __i * {nf} + {f}].default", g.first)
                        }
                    };
                    writeln!(
                        w,
                        "        {}: ::ferritron::{}::new({value}),",
                        ident(field),
                        param_type(q)
                    )
                    .unwrap();
                }
                writeln!(w, "    }}),").unwrap();
            }
            Some(_) => {}
        }
    }
    writeln!(w, "}} }} }}").unwrap();

    for (i, p) in m.params.iter().enumerate() {
        writeln!(w, "const __FERRITRON_ID_{i}: u32 = {};", p.id).unwrap();
    }
    // Each parameter's byte offset inside `Params` (its cell): `cell(i)` and `index_of_cell` (B-3, PM-3).
    // The typed parameters are `#[repr(transparent)]` over `ParamCell`, or start with it.
    let offsets: Vec<String> = m
        .params
        .iter()
        .map(|p| match p.group {
            None => format!("::core::mem::offset_of!(Params, {})", ident(&p.key)),
            Some(r) => {
                let g = &m.groups[r.group];
                let gt = group_type(&g.name);
                format!(
                    "::core::mem::offset_of!(Params, {}) + {} * ::core::mem::size_of::<{gt}>() + ::core::mem::offset_of!({gt}, {})",
                    ident(&g.name),
                    r.instance,
                    ident(&g.fields[r.field])
                )
            }
        })
        .collect();
    writeln!(
        w,
        "const __FERRITRON_OFFSETS: [usize; {n}] = [{}];",
        offsets.join(", ")
    )
    .unwrap();
    let mut ids: Vec<String> = (0..n).map(|i| format!("__FERRITRON_ID_{i}")).collect();
    ids.push("::ferritron::__private::BYPASS_ID".into());
    writeln!(
        w,
        "const _: () = ::ferritron::__private::assert_unique_ids([{}]);",
        ids.join(", ")
    )
    .unwrap();

    // Per-parameter hooks into the plugin's own display and mapping (`text = "custom"`, `scale = "custom"`).
    let plugin = format!("<{self_ty} as ::ferritron::Process>");
    let pref = |i: usize, p: &ferritron_manifest::Param| {
        format!(
            "::ferritron::ParamRef {{ index: {i}, id: __FERRITRON_ID_{i}, key: {:?} }}",
            p.key
        )
    };
    writeln!(
        w,
        "static __FERRITRON_PARAMS: [::ferritron::ParamInfo; {n}] = ["
    )
    .unwrap();
    for (i, p) in m.params.iter().enumerate() {
        let kind = match &p.kind {
            Kind::Float { min, max } => {
                format!("Float {{ min: {}, max: {} }}", f64_lit(*min), f64_lit(*max))
            }
            Kind::Int { min, max } => format!("Int {{ min: {min}, max: {max} }}"),
            Kind::Bool => "Bool".to_string(),
            Kind::Enum { choices } => format!("Enum {{ choices: &{choices:?} }}"),
        };
        let scale = match p.scale {
            ferritron_manifest::Scale::Linear => "::ferritron::ParamScale::Linear".to_string(),
            ferritron_manifest::Scale::Log => "::ferritron::ParamScale::Log".to_string(),
            ferritron_manifest::Scale::Skew { center } => format!(
                "::ferritron::ParamScale::Skew {{ center: {} }}",
                f64_lit(center)
            ),
            ferritron_manifest::Scale::Custom => format!(
                "::ferritron::ParamScale::Custom {{ normalize: {plugin}::param_normalize, denormalize: {plugin}::param_denormalize, param: {r} }}",
                r = pref(i, p)
            ),
        };
        // A built-in display writes the unit itself, so hosts are told an empty one.
        let display_const = p.display.as_ref().map(|d| display_expr(d, &p.kind));
        let text = if let Some(d) = &display_const {
            format!("::core::option::Option::Some(::ferritron::ParamText::Display({d}))")
        } else if p.custom_text {
            format!(
                "::core::option::Option::Some(::ferritron::ParamText::Custom {{ format: {plugin}::format_param_text, parse: {plugin}::parse_param_text, param: {r} }})",
                r = pref(i, p)
            )
        } else {
            "::core::option::Option::None".to_string()
        };
        writeln!(
            w,
            "    ::ferritron::ParamInfo {{ id: __FERRITRON_ID_{i}, key: {:?}, name: {:?}, unit: {:?}, kind: ::ferritron::ParamKind::{kind}, default: {}, scale: {scale}, text: {text} }},",
            p.key,
            p.name,
            if p.display.is_some() { "" } else { p.unit.as_str() },
            f64_lit(p.default)
        )
        .unwrap();
    }
    writeln!(w, "];").unwrap();

    // `[presets.<id>]`: factory presets, as (parameter index, plain value) lists.
    if !m.presets.is_empty() {
        writeln!(
            w,
            "static __FERRITRON_PRESETS: [::ferritron::Preset; {}] = [",
            m.presets.len()
        )
        .unwrap();
        for pr in &m.presets {
            let values: Vec<String> = pr
                .values
                .iter()
                .map(|(i, v)| format!("({i}, {})", f64_lit(*v)))
                .collect();
            writeln!(
                w,
                "    ::ferritron::Preset {{ id: {:?}, name: {:?}, values: &[{}] }},",
                pr.id,
                pr.name,
                values.join(", ")
            )
            .unwrap();
        }
        writeln!(w, "];").unwrap();
        // The built-in "Program" parameter: which factory preset is loaded (hosts' program lists).
        let names: Vec<String> = m
            .presets
            .iter()
            .map(|pr| format!("{:?}", pr.name))
            .collect();
        writeln!(
            w,
            "static __FERRITRON_PROGRAM: ::ferritron::ParamInfo = ::ferritron::ParamInfo {{ id: ::ferritron::__private::PROGRAM_ID, key: \"ferritron.program\", name: \"Program\", unit: \"\", kind: ::ferritron::ParamKind::Enum {{ choices: &[{}] }}, default: 0.0, scale: ::ferritron::ParamScale::Linear, text: ::core::option::Option::None }};",
            names.join(", ")
        )
        .unwrap();
    }

    writeln!(w, "impl ::ferritron::ParamSet for Params {{").unwrap();
    writeln!(
        w,
        "    fn infos() -> &'static [::ferritron::ParamInfo] {{ &__FERRITRON_PARAMS }}"
    )
    .unwrap();
    writeln!(
        w,
        "    fn changes(&self) -> &::ferritron::ParamChanges {{ &self.__changes }}"
    )
    .unwrap();
    // Keys sorted at build time: a binary search instead of comparing every key (B-4).
    // Sorted by the first eight bytes as a number, then the key: the search compares numbers.
    let prefix = |k: &str| {
        k.bytes()
            .chain(std::iter::repeat(0))
            .take(8)
            .fold(0u64, |p, b| (p << 8) | u64::from(b))
    };
    let mut keys: Vec<(u64, &str, usize)> = m
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| (prefix(&p.key), p.key.as_str(), i))
        .collect();
    keys.sort();
    let table: Vec<String> = keys
        .iter()
        .map(|(_, k, i)| format!("(::ferritron::__private::key_prefix({k:?}), {k:?}, {i})"))
        .collect();
    writeln!(
        w,
        "    fn index_of_key(key: &str) -> ::core::option::Option<usize> {{"
    )
    .unwrap();
    writeln!(
        w,
        "        static KEYS: [(u64, &str, u32); {n}] = [{}];",
        table.join(", ")
    )
    .unwrap();
    writeln!(w, "        ::ferritron::__private::find_key(&KEYS, key)").unwrap();
    writeln!(w, "    }}").unwrap();
    if !m.streams.is_empty() {
        writeln!(w, "    fn stream_hub(&self) -> ::core::option::Option<&::ferritron::StreamHub> {{ ::core::option::Option::Some(&self.__streams.__hub) }}").unwrap();
    }
    // `cell(i)`: one table read (performance guide B-3).
    writeln!(
        w,
        "    fn cell(&self, index: usize) -> &::ferritron::ParamCell {{"
    )
    .unwrap();
    writeln!(w, "        let offset = __FERRITRON_OFFSETS[index];").unwrap();
    writeln!(w, "        // SAFETY: `offset` is the offset of a typed parameter field of `Params`, which is a `ParamCell`.").unwrap();
    writeln!(w, "        unsafe {{ &*(self as *const Self).cast::<u8>().add(offset).cast::<::ferritron::ParamCell>() }}").unwrap();
    writeln!(w, "    }}").unwrap();
    // PM-3: the index of a cell from its offset inside `Params`, one table read (no search).
    assert!(n < usize::from(u16::MAX), "more than 65534 parameters");
    writeln!(w, "    fn index_of_cell(&self, cell: &::ferritron::ParamCell) -> ::core::option::Option<usize> {{").unwrap();
    writeln!(w, "        static AT: [u16; ::core::mem::size_of::<Params>() / 8 + 1] = ::ferritron::__private::cell_table(&__FERRITRON_OFFSETS);").unwrap();
    writeln!(
        w,
        "        ::ferritron::__private::cell_at(&AT, self as *const Self as *const u8, cell)"
    )
    .unwrap();
    writeln!(w, "    }}").unwrap();
    // PM-4: where a smoothed float publishes its smoothed value (right after its cell).
    let smoothed_bits: Vec<String> = (0..n.div_ceil(64).max(1))
        .map(|wd| {
            let mut bits = 0u64;
            for (i, p) in m.params.iter().enumerate().skip(wd * 64).take(64) {
                if p.smooth.is_some() && matches!(p.kind, Kind::Float { .. }) {
                    bits |= 1 << (i - wd * 64);
                }
            }
            format!("{bits:#x}")
        })
        .collect();
    if m.params.iter().any(|p| p.smooth.is_some()) {
        writeln!(w, "    fn shown(&self, index: usize) -> ::core::option::Option<&::core::sync::atomic::AtomicU64> {{").unwrap();
        writeln!(
            w,
            "        static SMOOTHED: [u64; {}] = [{}];",
            smoothed_bits.len(),
            smoothed_bits.join(", ")
        )
        .unwrap();
        writeln!(
            w,
            "        if SMOOTHED.get(index / 64).is_some_and(|b| b >> (index % 64) & 1 == 1) {{"
        )
        .unwrap();
        writeln!(w, "            // SAFETY: the cell of a smoothed float is the first field of its `SmoothedFloatParam`.").unwrap();
        writeln!(w, "            ::core::option::Option::Some(unsafe {{ ::ferritron::__private::shown_of(self.cell(index)) }})").unwrap();
        writeln!(w, "        }} else {{ ::core::option::Option::None }}").unwrap();
        writeln!(w, "    }}").unwrap();
    }
    if n <= 32 {
        writeln!(
            w,
            "    fn index_of(id: u32) -> ::core::option::Option<usize> {{ match id {{"
        )
        .unwrap();
        for i in 0..n {
            writeln!(
                w,
                "        __FERRITRON_ID_{i} => ::core::option::Option::Some({i}),"
            )
            .unwrap();
        }
        writeln!(w, "        _ => ::core::option::Option::None,").unwrap();
        writeln!(w, "    }} }}").unwrap();
    } else {
        // Many parameters: a sorted table and a binary search, O(log n) in every build profile.
        let mut sorted: Vec<(u32, usize)> = m
            .params
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id, i))
            .collect();
        sorted.sort();
        let table: Vec<String> = sorted
            .iter()
            .map(|(id, i)| format!("({id}, {i})"))
            .collect();
        writeln!(
            w,
            "    fn index_of(id: u32) -> ::core::option::Option<usize> {{"
        )
        .unwrap();
        writeln!(
            w,
            "        static SORTED: [(u32, u32); {n}] = [{}];",
            table.join(", ")
        )
        .unwrap();
        writeln!(w, "        match SORTED.binary_search_by_key(&id, |e| e.0) {{ ::core::result::Result::Ok(p) => ::core::option::Option::Some(SORTED[p].1 as usize), ::core::result::Result::Err(_) => ::core::option::Option::None }}").unwrap();
        writeln!(w, "    }}").unwrap();
    }
    // Only parameters with options other than the default need a case.
    let special: Vec<(usize, &ferritron_manifest::Param)> = m
        .params
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.automatable || p.hidden || p.poly)
        .collect();
    if !special.is_empty() {
        writeln!(
            w,
            "    fn options(index: usize) -> ::ferritron::ParamOptions {{ match index {{"
        )
        .unwrap();
        for (i, p) in special {
            writeln!(w, "        {i} => ::ferritron::ParamOptions {{ automatable: {}, hidden: {}, poly: {} }},", p.automatable, p.hidden, p.poly).unwrap();
        }
        writeln!(w, "        _ => ::ferritron::ParamOptions::DEFAULT,").unwrap();
        writeln!(w, "    }} }}").unwrap();
    }
    let smoothed: Vec<(usize, ferritron_manifest::Smooth)> = m
        .params
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.smooth.map(|s| (i, s)))
        .collect();
    if !smoothed.is_empty() {
        writeln!(w, "    fn smoothing(index: usize) -> ::core::option::Option<::ferritron::Smoothing> {{ match index {{").unwrap();
        for (i, s) in smoothed {
            writeln!(w, "        {i} => ::core::option::Option::Some(::ferritron::Smoothing {{ seconds: {:?}, kind: {} }}),", s.seconds, s.kind).unwrap();
        }
        writeln!(w, "        _ => ::core::option::Option::None,").unwrap();
        writeln!(w, "    }} }}").unwrap();
    }
    writeln!(w, "}}").unwrap();

    if m.streams.is_empty() {
        writeln!(w, "impl ::ferritron::HasStreams for Params {{ type Streams = ::ferritron::NoStreams; fn streams(&self) -> &::ferritron::NoStreams {{ &::ferritron::NoStreams }} }}").unwrap();
    } else {
        writeln!(w, "impl ::ferritron::HasStreams for Params {{ type Streams = Streams; fn streams(&self) -> &Streams {{ &self.__streams }} }}").unwrap();
    }
    writeln!(w, "/// Processing context of this plugin.").unwrap();
    writeln!(
        w,
        "pub type Context<'a> = ::ferritron::Context<'a, Params>;"
    )
    .unwrap();

    writeln!(
        w,
        "const __FERRITRON_INFO: ::ferritron::PluginInfo = ::ferritron::PluginInfo {{ \
         id: {id:?}, name: {name:?}, vendor: {vendor:?}, version: {version:?}, url: {url:?}, email: {email:?}, \
         kind: ::ferritron::PluginKind::{kind}, class_id: {class_id}, vst3_subcategories: {vst3_sub:?}, clap_features: {clap_features:?}, vst2_id: {vst2_id}, audio: ::ferritron::AudioConfig {{ min_channels: {min_ch}, max_channels: {max_ch}, sidechain: {sidechain}, midi_input: {midi_input}, passthrough: {passthrough}, host_cc: {host_cc} }}, \
         isolation: ::ferritron::isolation::Isolation::{isolation}, \
         process: ::ferritron::isolation::ProcessOptions {{ per_instance: {per_instance}, pipeline: {pipeline} }} }};",
        id = m.id,
        vst2_id = m.vst2_id.unwrap_or(0),
        min_ch = m.audio.min_channels,
        max_ch = m.audio.max_channels,
        sidechain = match m.audio.sidechain {
            Some(n) => format!("::core::option::Option::Some({n})"),
            None => "::core::option::Option::None".to_string(),
        },
        midi_input = m.midi_input,
        passthrough = m.audio.passthrough,
        host_cc = m.audio.host_cc,
        class_id = match m.vst3_class_id {
            // An explicit GUID: as written, but in COM order on Windows so hosts show it as written.
            Some(b) => format!("{{ #[cfg(windows)] {{ {:?} }} #[cfg(not(windows))] {{ {b:?} }} }}", ferritron_manifest::windows_tuid(&b)),
            None => format!("::ferritron::__private::class_id({:?})", m.id),
        },
        vst3_sub = if m.vst3_subcategories.is_some() || !m.categories.is_empty() { m.vst3_sub_categories() } else { String::new() },
        clap_features = if m.clap_features.is_some() || !m.categories.is_empty() { m.clap_feature_list().join(",") } else { String::new() },
        name = m.name,
        vendor = m.vendor,
        version = m.version,
        url = m.url,
        email = m.email,
        kind = if m.instrument { "Instrument" } else { "Effect" },
        isolation = if m.isolate { "Process" } else { "Guarded" },
        per_instance = m.isolate_per_instance,
        pipeline = m.isolate_pipeline,
    )
    .unwrap();
    writeln!(w, "::ferritron::__export_formats!({self_ty});").unwrap();
    // The VST3 shim reads these (controller class, compatibility, parameter remapping) by name.
    for (cfg, windows) in [("windows", true), ("not(windows)", false)] {
        let blob = vst3_options(m, windows);
        let bytes: Vec<String> = blob.iter().map(u8::to_string).collect();
        writeln!(w, "#[cfg({cfg})]").unwrap();
        writeln!(w, "#[allow(non_upper_case_globals)]").unwrap();
        writeln!(w, "#[unsafe(no_mangle)]").unwrap();
        writeln!(
            w,
            "pub static ferritron_vst3_options: [u8; {}] = [{}];",
            blob.len(),
            bytes.join(", ")
        )
        .unwrap();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_code_is_valid_rust_tokens() {
        let src = "[plugin]
id = \"com.example.gain\"
name = \"Gain\"
[params]
gain = { type = \"float\", range = [-60, 12], default = 0, unit = \"dB\" }";
        let code = generate(&parse(src).unwrap(), "Gain", "C:/x/gain.ferritroject");
        assert!(code.contains("pub gain: ::ferritron::FloatParam"));
        assert!(code.contains("__export_formats!(Gain)"));
    }

    #[test]
    fn streams_become_writers_in_a_streams_struct() {
        let src = "[plugin]
id = \"com.example.an\"
name = \"An\"
[streams]
spectrum = { len = 2048 }
wave = { len = 4096, kind = \"tap\" }";
        let code = generate(&parse(src).unwrap(), "An", "C:/x/an.ferritroject");
        assert!(code.contains("pub spectrum: ::ferritron::StreamWriter,"));
        assert!(code.contains("pub wave: ::ferritron::TapWriter,"));
        assert!(code.contains("::ferritron::StreamWriter::new(\"spectrum\", 2048)"));
        assert!(code.contains("type Streams = Streams;"));
        let plain = generate(
            &parse(
                "[plugin]
id = \"a.b\"
name = \"X\"",
            )
            .unwrap(),
            "X",
            "C:/x/x.ferritroject",
        );
        assert!(plain.contains("type Streams = ::ferritron::NoStreams;"));
        assert!(!plain.contains("pub struct Streams"));
    }

    /// PX-5: a seed reorders the fields in memory (`#[repr(C)]`), never the indices or IDs.
    #[test]
    fn a_seed_shuffles_the_layout_only() {
        let mut src = String::from("[plugin]\nid = \"com.example.s\"\nname = \"S\"\n[params]\n");
        for i in 0..12 {
            src.push_str(&format!("p{i} = {{ type = \"float\", range = [0, 1] }}\n"));
        }
        let m = parse(&src).unwrap();
        let fields = |code: &str| -> Vec<String> {
            let body = &code[code.find("pub struct Params {").unwrap()..];
            body.lines()
                .skip(1)
                .take(12)
                .map(|l| l.trim().to_string())
                .collect()
        };
        let plain = generate(&m, "S", "C:/x/s.ferritroject");
        let a = generate_with(&m, "S", "C:/x/s.ferritroject", Some(seed_of("a1")));
        let b = generate_with(&m, "S", "C:/x/s.ferritroject", Some(seed_of("b2")));
        assert!(!plain.contains("#[repr(C)]") && a.contains("#[repr(C)]\npub struct Params"));
        assert!(
            a.contains("env!(\"FERRITRON_BUILD_SEED\")"),
            "a new seed rebuilds the plugin"
        );
        assert_eq!(fields(&plain)[0], "pub p0: ::ferritron::FloatParam,");
        assert_ne!(fields(&a), fields(&plain));
        assert_ne!(fields(&a), fields(&b));
        let mut sorted = fields(&a);
        sorted.sort();
        let mut want = fields(&plain);
        want.sort();
        assert_eq!(sorted, want, "the same fields");
        // The table of infos (indices, IDs) is the same.
        let infos = |code: &str| {
            code[code.find("static __FERRITRON_PARAMS").unwrap()..]
                .split("];")
                .next()
                .unwrap()
                .to_string()
        };
        assert_eq!(infos(&a), infos(&plain));
    }

    #[test]
    fn displays_and_presets_are_generated() {
        let src = "[plugin]
id = \"com.example.d\"
name = \"D\"
[params]
cut = { type = \"float\", range = [20, 20000], unit = \"Hz\", display = \"hz\" }
lvl = { type = \"float\", range = [-90, 6], display = \"db\", digits = 2 }
plain = { type = \"float\", range = [0, 1], unit = \"x\" }
[presets.warm]
name = \"Warm\"
cut = 800";
        let code = generate(&parse(src).unwrap(), "D", "C:/x/d.ferritroject");
        // PM-6: the display is data, not a closure per parameter.
        assert!(
            code.contains("::ferritron::ParamText::Display(::ferritron::display::Display::hz())"),
            "{code}"
        );
        assert!(!code.contains("|v, out|"), "no closures per parameter");
        assert!(
            code.contains("Display::db().with_inf_at(-90.0_f64).with_digits(2)"),
            "{code}"
        );
        assert!(
            code.contains("unit: \"\", kind: ::ferritron::ParamKind::Float { min: 20.0_f64"),
            "a display embeds the unit: hosts get none"
        );
        assert!(
            code.contains("unit: \"x\""),
            "parameters without a display keep their unit"
        );
        assert!(code.contains(
            "::ferritron::Preset { id: \"warm\", name: \"Warm\", values: &[(0, 800.0_f64)] }"
        ));
    }

    #[test]
    fn repeated_groups_become_arrays_of_structs() {
        let src = "[plugin]
id = \"com.example.eq\"
name = \"Eq\"
[params]
master = { type = \"float\", range = [-12, 12] }
[params.band]
repeat = 4
[params.band.fields]
freq = { type = \"float\", range = [20, 20000], initial = 500 }
on = { type = \"bool\" }";
        let code = generate(&parse(src).unwrap(), "Eq", "C:/x/eq.ferritroject");
        assert!(code.contains("pub struct BandParams {"));
        assert!(code.contains("pub freq: ::ferritron::FloatParam,"));
        assert!(code.contains("pub band: [BandParams; 4],"));
        assert!(code.contains("::core::mem::offset_of!(Params, band) + 1 * ::core::mem::size_of::<BandParams>() + ::core::mem::offset_of!(BandParams, on)"));
        assert!(code.contains("__FERRITRON_PARAMS[1 + __i * 2 + 1].default"));
        assert_eq!(code.matches("pub master:").count(), 1);
    }
    #[test]
    fn vst3_options_carry_the_controller_compatibility_and_remap_pairs() {
        let plain = vst3_options(
            &parse("[plugin]\nid = \"a.b\"\nname = \"X\"").unwrap(),
            false,
        );
        assert_eq!(plain[..2], [1, 0]);
        assert_eq!(
            plain.len(),
            2 + 16 + 16 + 1 + 1 + 3 * 8,
            "no replaced classes, three parameter pairs"
        );
        let src = "[plugin]\nid = \"a.b\"\nname = \"X\"\n[vst3]\ncontroller_id = \"A1C4F7E2-6B38-4C90-8F2D-5E7B3A91C640\"\ncompatibility = { id = \"0D9E5B70-2A46-4F83-B1C7-8E4A6F2D9035\", replaces = [\"11111111-2222-3333-4444-555555555555\"] }";
        let blob = vst3_options(&parse(src).unwrap(), false);
        assert_eq!(blob[..2], [1, 3]);
        assert_eq!(blob[2..6], [0xA1, 0xC4, 0xF7, 0xE2]);
        assert_eq!(blob[18..22], [0x0D, 0x9E, 0x5B, 0x70]);
        assert_eq!(blob[34], 1);
        assert_eq!(blob[35..39], [0x11, 0x11, 0x11, 0x11]);
        let pairs = &blob[51..];
        assert_eq!(pairs[0], 3);
        let old = u32::from_le_bytes(pairs[1..5].try_into().unwrap());
        let new = u32::from_le_bytes(pairs[5..9].try_into().unwrap());
        assert_eq!(
            (old, new),
            (
                ferritron_manifest::param_id("ferritron.bypass"),
                0x4000_0000
            )
        );
        // On Windows an explicit GUID is stored in COM order so that hosts show it as written.
        let win = vst3_options(&parse(src).unwrap(), true);
        assert_eq!(
            win[2..6],
            [0xE2, 0xF7, 0xC4, 0xA1],
            "controller: first field reversed"
        );
        assert_eq!(win[6..8], [0x38, 0x6B], "second field reversed");
        assert_eq!(win[8..10], [0x90, 0x4C], "third field reversed");
        assert_eq!(win[10..18], blob[10..18], "the rest as written");
        assert_eq!(
            win[35..39],
            blob[35..39],
            "replaced classes stay as written (they are old moduleinfo strings)"
        );
        let code = generate(&parse(src).unwrap(), "Gain", "C:/x/gain.ferritroject");
        assert!(code.contains("pub static ferritron_vst3_options: [u8; "));
        assert!(code.contains("#[cfg(windows)]"), "both layouts are emitted");
    }
}

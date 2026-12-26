//! The layout of every C ABI struct (`include/ferritron_abi.h`), written once.
//!
//! The Rust structs in [`crate::abi`] are the source of the ABI. This table names each of their
//! fields as C calls it, with its C type, and a test checks the table against the Rust structs
//! (`size_of`, `align_of` and `offset_of!` for every field). Everything that other languages
//! need is generated from the table, for 64-bit targets and for wasm32:
//!
//! - `include/ferritron_abi_layout.h`: `static_assert`s on the size of every struct and the
//!   offset of every field, included by `ferritron_abi.h` (C and C++ shims and plugins);
//! - `bindings/csharp/FerritronAbi.g.cs`: the sizes and offsets as constants (C# plugins);
//! - `bindings/blood/abi.g.blood`: the structs themselves, with their sizes (Blood plugins);
//! - `crates/ferritron-wam/web/abi.js`: the wasm32 layout (the WAM guest loader).
//!
//! After changing an ABI struct, run
//! `FERRITRON_UPDATE_ABI=1 cargo test -p ferritron-core --lib abi_layout` to rewrite the files;
//! without the variable the same test fails while a file is out of date. `ferritron-wasm` checks
//! its own wasm32 constants against [`layout`] in its tests.

use std::fmt::Write as _;

/// A field's C type.
#[derive(Clone, Copy, Debug)]
pub enum Ty {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    U64,
    I64,
    F32,
    F64,
    Bool,
    /// Any data or function pointer.
    Ptr,
    /// `uint8_t name[n]`.
    Bytes(usize),
    /// Another struct of the table, by its C name.
    Struct(&'static str),
    /// A union of structs of the table: (member name, struct C name).
    Union(&'static [(&'static str, &'static str)]),
}

/// One struct of the ABI.
#[derive(Debug)]
pub struct StructDef {
    /// The C name (`ferritron_process_data`); for structs inside a union, a name of the table only.
    pub c: &'static str,
    /// Whether C has a type of this name (false for the anonymous structs of a union).
    pub typedef: bool,
    pub fields: &'static [FieldDef],
}

#[derive(Debug)]
pub struct FieldDef {
    pub c: &'static str,
    pub ty: Ty,
}

/// The target a layout is computed for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// 64-bit targets (x86_64, aarch64): 8-byte pointers.
    Bits64,
    /// wasm32: 4-byte pointers; 64-bit numbers keep their 8-byte alignment.
    Wasm32,
}

impl Target {
    /// The target this crate is built for, when it is one of the two.
    pub const NATIVE: Option<Target> = if cfg!(target_pointer_width = "64") {
        Some(Target::Bits64)
    } else if cfg!(target_arch = "wasm32") {
        Some(Target::Wasm32)
    } else {
        None
    };
}

/// A field of a computed layout. Fields of a union are listed with a dotted path
/// (`data.param.normalized`); fields of a named struct inside a struct are not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldLayout {
    pub path: String,
    pub offset: usize,
    pub size: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub size: usize,
    pub align: usize,
    pub fields: Vec<FieldLayout>,
}

impl Layout {
    /// The offset of a field by its path; panics if there is none (a mistake in the caller).
    pub fn offset(&self, path: &str) -> usize {
        match self.fields.iter().find(|f| f.path == path) {
            Some(f) => f.offset,
            None => panic!("no field {path}"),
        }
    }
}

/// The struct of the table with this C name.
pub fn find(c: &str) -> Option<&'static StructDef> {
    STRUCTS.iter().find(|s| s.c == c)
}

fn size_align(ty: Ty, target: Target) -> (usize, usize) {
    let ptr = match target {
        Target::Bits64 => 8,
        Target::Wasm32 => 4,
    };
    match ty {
        Ty::U8 | Ty::I8 | Ty::Bool => (1, 1),
        Ty::U16 | Ty::I16 => (2, 2),
        Ty::U32 | Ty::I32 | Ty::F32 => (4, 4),
        Ty::U64 | Ty::I64 | Ty::F64 => (8, 8),
        Ty::Ptr => (ptr, ptr),
        Ty::Bytes(n) => (n, 1),
        Ty::Struct(name) => {
            let l = layout(name, target).unwrap_or_else(|| panic!("no struct {name} in the table"));
            (l.size, l.align)
        }
        Ty::Union(members) => {
            let (mut size, mut align) = (0, 1);
            for (_, name) in members {
                let (s, a) = size_align(Ty::Struct(name), target);
                size = size.max(s);
                align = align.max(a);
            }
            (size.next_multiple_of(align), align)
        }
    }
}

/// The C layout (`repr(C)` rules) of a struct of the table, or `None` if there is no such struct.
pub fn layout(c: &str, target: Target) -> Option<Layout> {
    let def = find(c)?;
    let (mut offset, mut align) = (0usize, 1usize);
    let mut fields = Vec::new();
    for f in def.fields {
        let (size, a) = size_align(f.ty, target);
        offset = offset.next_multiple_of(a);
        align = align.max(a);
        fields.push(FieldLayout {
            path: f.c.to_string(),
            offset,
            size,
        });
        if let Ty::Union(members) = f.ty {
            for (member, name) in members {
                for inner in layout(name, target).unwrap().fields {
                    fields.push(FieldLayout {
                        path: format!("{}.{member}.{}", f.c, inner.path),
                        offset: offset + inner.offset,
                        size: inner.size,
                    });
                }
            }
        }
        offset += size;
    }
    Some(Layout {
        size: offset.next_multiple_of(align),
        align,
        fields,
    })
}

macro_rules! abi_structs {
    ($( $(#[$inner:ident])? $c:literal : $rust:path { $( $cf:literal : $ty:expr => $rf:ident ),* $(,)? } )*) => {
        /// Every struct of the C ABI, in the order of `ferritron_abi.h`.
        pub static STRUCTS: &[StructDef] = &[ $(
            StructDef {
                c: $c,
                typedef: abi_structs!(@typedef $($inner)?),
                fields: &[ $( FieldDef { c: $cf, ty: $ty } ),* ],
            }
        ),* ];

        /// Checks the table against the Rust structs on this target.
        #[cfg(test)]
        fn check_against_rust(target: Target) {
            $( {
                let l = layout($c, target).unwrap();
                assert_eq!(l.size, std::mem::size_of::<$rust>(), "size of {}", $c);
                assert_eq!(l.align, std::mem::align_of::<$rust>(), "alignment of {}", $c);
                $( assert_eq!(l.offset($cf), std::mem::offset_of!($rust, $rf), "offset of {}.{}", $c, $cf); )*
                assert_eq!(l.fields.iter().filter(|f| !f.path.contains('.')).count(), [$($cf),*].len());
            } )*
        }
    };
    (@typedef inner) => { false };
    (@typedef) => { true };
}

#[cfg(test)]
use crate::abi as a;
#[cfg(test)]
use crate::instance as i;
use Ty::*;

abi_structs! {
    "ferritron_str": a::FerritronStr { "ptr": Ptr => ptr, "len": U32 => len }
    "ferritron_plugin_info": a::PluginInfoC {
        "id": Struct("ferritron_str") => id,
        "name": Struct("ferritron_str") => name,
        "vendor": Struct("ferritron_str") => vendor,
        "version": Struct("ferritron_str") => version,
        "url": Struct("ferritron_str") => url,
        "email": Struct("ferritron_str") => email,
        "kind": U32 => kind,
        "class_id": Bytes(16) => class_id,
        "isolation": U32 => isolation,
        "vst3_subcategories": Struct("ferritron_str") => vst3_subcategories,
        "clap_features": Struct("ferritron_str") => clap_features,
        "audio_flags": U32 => audio_flags,
        "min_channels": U32 => min_channels,
        "max_channels": U32 => max_channels,
        "sidechain_channels": U32 => sidechain_channels,
        "vst2_id": U32 => vst2_id,
    }
    "ferritron_param_info": a::ParamInfoC {
        "id": U32 => id,
        "name": Struct("ferritron_str") => name,
        "unit": Struct("ferritron_str") => unit,
        "step_count": U32 => step_count,
        "default_normalized": F64 => default_normalized,
        "flags": U32 => flags,
    }
    #[inner] "ferritron_event_param": a::ParamData { "id": U32 => id, "normalized": F64 => normalized }
    #[inner] "ferritron_event_note": a::NoteData {
        "note_id": I32 => note_id,
        "channel": I16 => channel,
        "key": I16 => key,
        "velocity": F32 => velocity,
    }
    #[inner] "ferritron_event_midi": a::MidiData { "status": U8 => status, "channel": U8 => channel, "data1": U8 => data1, "data2": U8 => data2 }
    #[inner] "ferritron_event_voice": a::VoiceData {
        "note_id": I32 => note_id,
        "target": U32 => target,
        "value": F32 => value,
        "key": I8 => key,
        "channel": I8 => channel,
        "reserved": U16 => reserved,
    }
    "ferritron_event": a::Event {
        "offset": U32 => offset,
        "type": U32 => kind,
        "data": Union(&[
            ("param", "ferritron_event_param"),
            ("note", "ferritron_event_note"),
            ("midi", "ferritron_event_midi"),
            ("voice", "ferritron_event_voice"),
        ]) => data,
    }
    "ferritron_voices_api": a::VoicesApi { "capacity": Ptr => capacity }
    "ferritron_role_api": a::RoleApi { "struct_size": U32 => struct_size, "set_role": Ptr => set_role }
    "ferritron_param_labels_api": a::ParamLabelsApi { "struct_size": U32 => struct_size, "name": Ptr => name, "flags": Ptr => flags, "format": Ptr => format }
    "ferritron_param_point": a::ParamPoint { "offset": U32 => offset, "reserved": U32 => reserved, "normalized": F64 => normalized }
    "ferritron_param_queue": a::ParamQueue { "id": U32 => id, "count": U32 => count, "points": Ptr => points }
    "ferritron_describe_api": a::DescribeApi { "describe": Ptr => describe }
    "ferritron_sleep_api": a::SleepApi { "tail": Ptr => tail }
    "ferritron_ara_api": a::AraApi {
        "get_factory": Ptr => get_factory,
        "bind": Ptr => bind,
        "set_rendering": Ptr => set_rendering,
        "render": Ptr => render,
        "release": Ptr => release,
    }
    "ferritron_editor_size_api": a::EditorSizeApi { "get": Ptr => get, "set": Ptr => set }
    "ferritron_host_callbacks": i::HostCallbacks { "ctx": Ptr => ctx, "edited": Ptr => edited }
    "ferritron_host_api": a::HostApi { "attach": Ptr => attach, "set_track_name": Ptr => set_track_name }
    "ferritron_host_callbacks2": i::HostCallbacks2 { "ctx": Ptr => ctx, "edit": Ptr => edit, "request_process": Ptr => request_process }
    "ferritron_host_api2": a::HostApi2 { "attach": Ptr => attach }
    "ferritron_track_info": i::TrackInfoC {
        "flags": U32 => flags,
        "name": Struct("ferritron_str") => name,
        "color": Bytes(3) => color,
        "index": U32 => index,
        "kind": U32 => kind,
        "location": U32 => location,
        "channels": U32 => channels,
    }
    "ferritron_track_api": a::TrackApi { "set_track_info": Ptr => set_track_info }
    "ferritron_transport": crate::transport::TransportC {
        "flags": U32 => flags,
        "numerator": U16 => numerator,
        "denominator": U16 => denominator,
        "tempo": F64 => tempo,
        "position_beats": F64 => position_beats,
        "bar_start_beats": F64 => bar_start_beats,
        "position_samples": I64 => position_samples,
        "loop_start": F64 => loop_start,
        "loop_end": F64 => loop_end,
    }
    "ferritron_main_api": a::MainApi { "take_requests": Ptr => take_requests, "pending": Ptr => pending }
    "ferritron_layout_api": a::LayoutApi { "set": Ptr => set }
    "ferritron_render_api": a::RenderApi { "set_offline": Ptr => set_offline }
    "ferritron_latency_api": a::LatencyApi { "get": Ptr => get }
    "ferritron_view_host": a::ViewHost {
        "ctx": Ptr => ctx,
        "get_param": Ptr => get_param,
        "begin_edit": Ptr => begin_edit,
        "perform_edit": Ptr => perform_edit,
        "end_edit": Ptr => end_edit,
        "request_resize": Ptr => request_resize,
    }
    "ferritron_view_api": a::ViewApi {
        "width": U32 => width,
        "height": U32 => height,
        "min_width": U32 => min_width,
        "min_height": U32 => min_height,
        "max_width": U32 => max_width,
        "max_height": U32 => max_height,
        "open": Ptr => open,
        "close": Ptr => close,
        "set_size": Ptr => set_size,
    }
    "ferritron_view_limits": a::ViewLimits {
        "min_width": U32 => min_width,
        "min_height": U32 => min_height,
        "max_width": U32 => max_width,
        "max_height": U32 => max_height,
        "aspect_width": U32 => aspect_width,
        "aspect_height": U32 => aspect_height,
    }
    "ferritron_view_limits_api": a::ViewLimitsApi { "get": Ptr => get }
    "ferritron_executor": a::Executor { "ctx": Ptr => ctx, "run": Ptr => run }
    "ferritron_process_data": a::ProcessData {
        "size": U32 => size,
        "frames": U32 => frames,
        "num_channels": U32 => num_channels,
        "num_events": U32 => num_events,
        "channels": Ptr => channels,
        "events": Ptr => events,
        "executor": Ptr => executor,
        "out_events": Ptr => out_events,
        "out_capacity": U32 => out_capacity,
        "num_queues": U32 => num_queues,
        "queues": Ptr => queues,
        "sidechain": Ptr => sidechain,
        "transport": Ptr => transport,
        "silent_inputs": U64 => silent_inputs,
        "num_sidechain": U32 => num_sidechain,
        "flags": U32 => flags,
    }
    "ferritron_process_result": a::ProcessResult { "status": U32 => status, "out_count": U32 => out_count }
    "ferritron_plugin_api": a::PluginApi {
        "struct_size": U32 => struct_size,
        "abi_version": U32 => abi_version,
        "info": Ptr => info,
        "create": Ptr => create,
        "destroy": Ptr => destroy,
        "param_count": Ptr => param_count,
        "param_info": Ptr => param_info,
        "get_param": Ptr => get_param,
        "set_param": Ptr => set_param,
        "to_plain": Ptr => to_plain,
        "to_normalized": Ptr => to_normalized,
        "format_param": Ptr => format_param,
        "parse_param": Ptr => parse_param,
        "activate": Ptr => activate,
        "process": Ptr => process,
        "save_state": Ptr => save_state,
        "load_state": Ptr => load_state,
        "get_extension": Ptr => get_extension,
        "reset": Ptr => reset,
    }
}

// --- Generated files ----------------------------------------------------------------------------

const NOTE: &str = "Generated from crates/ferritron-core/src/abi_layout.rs by\n   `FERRITRON_UPDATE_ABI=1 cargo test -p ferritron-core --lib abi_layout`. Do not edit.";

/// `ferritron_` taken off, the rest in PascalCase: `ferritron_process_data` -> `ProcessData`.
fn pascal(c: &str) -> String {
    c.trim_start_matches("ferritron_")
        .split(['_', '.'])
        .map(|w| {
            let mut ch = w.chars();
            ch.next()
                .map(|f| f.to_ascii_uppercase().to_string() + ch.as_str())
                .unwrap_or_default()
        })
        .collect()
}

/// `include/ferritron_abi_layout.h`.
pub fn c_header() -> String {
    let mut s = format!(
        "/* {NOTE} */\n/* Included by ferritron_abi.h: the layout of every struct, as Rust has it. */\n"
    );
    s +=
        "#ifndef FERRITRON_ABI_LAYOUT_H\n#define FERRITRON_ABI_LAYOUT_H\n\n#include <stddef.h>\n\n";
    s += "#if defined(__cplusplus)\n#define FERRITRON_ABI_ASSERT(cond, msg) static_assert(cond, msg)\n#else\n#define FERRITRON_ABI_ASSERT(cond, msg) _Static_assert(cond, msg)\n#endif\n\n";
    for (target, cond) in [
        (Target::Bits64, "#if UINTPTR_MAX == 0xffffffffffffffffu"),
        (Target::Wasm32, "#elif defined(__wasm32__)"),
    ] {
        s += cond;
        s += "\n";
        for def in STRUCTS.iter().filter(|d| d.typedef) {
            let l = layout(def.c, target).unwrap();
            let _ = writeln!(
                s,
                "FERRITRON_ABI_ASSERT(sizeof({0}) == {1}, \"{0}\");",
                def.c, l.size
            );
            for f in &l.fields {
                let _ = writeln!(
                    s,
                    "FERRITRON_ABI_ASSERT(offsetof({0}, {1}) == {2}, \"{0}.{1}\");",
                    def.c, f.path, f.offset
                );
            }
        }
    }
    s += "#endif\n#undef FERRITRON_ABI_ASSERT\n\n#endif /* FERRITRON_ABI_LAYOUT_H */\n";
    s
}

/// `bindings/csharp/FerritronAbi.g.cs`: 64-bit sizes and offsets.
pub fn csharp() -> String {
    let mut s = format!(
        "// {}\n// The C ABI's layout on 64-bit targets (x64, arm64): use these in FieldOffset and size checks.\n\n",
        NOTE.replace("\n   ", "\n// ")
    );
    s += "namespace Ferritron;\n\n/// Sizes and field offsets of ferritron_abi.h (64-bit).\npublic static class AbiLayout\n{\n";
    let _ = writeln!(
        s,
        "    public const uint AbiVersion = {};\n",
        crate::abi::ABI_VERSION
    );
    for def in STRUCTS.iter().filter(|d| d.typedef) {
        let l = layout(def.c, Target::Bits64).unwrap();
        let _ = writeln!(s, "    public static class {}\n    {{", pascal(def.c));
        let _ = writeln!(s, "        public const int SizeOf = {};", l.size);
        for f in &l.fields {
            let _ = writeln!(
                s,
                "        public const int {} = {};",
                pascal(&f.path),
                f.offset
            );
        }
        s += "    }\n";
    }
    s += "}\n";
    s
}

/// The structs the Blood binding uses, in an order where each comes after its parts.
const BLOOD_STRUCTS: &[&str] = &[
    "ferritron_str",
    "ferritron_plugin_info",
    "ferritron_param_info",
    "ferritron_event_note",
    "ferritron_event_midi",
    "ferritron_event",
    "ferritron_param_point",
    "ferritron_param_queue",
    "ferritron_transport",
    "ferritron_latency_api",
    "ferritron_sleep_api",
    "ferritron_process_data",
    "ferritron_process_result",
    "ferritron_plugin_api",
];

/// `bindings/blood/abi.g.blood`: the structs as `@repr(C)` structs of 64-bit targets. Pointers are
/// addresses (`u64`), a union is its bytes in `u64`s; `sizes_match` compares Blood's sizes with ours.
pub fn blood() -> String {
    let mut s = format!(
        "// {}\n// The structs of ferritron_abi.h on 64-bit targets. Pointers are addresses.\n\nnamespace ferritron.abi\n\n",
        NOTE.replace("\n   ", "\n// ")
    );
    let _ = writeln!(
        s,
        "pub const VERSION: u32 = {}\npub const MAX_PARAM_QUEUES: u64 = {}\n",
        crate::abi::ABI_VERSION,
        crate::abi::MAX_PARAM_QUEUES
    );
    let mut checks = Vec::new();
    for name in BLOOD_STRUCTS {
        let def = find(name).unwrap();
        let _ = writeln!(s, "@repr(C)\n@derive(Copy)\npub struct {} {{", pascal(name));
        for f in def.fields {
            let ty = match f.ty {
                Ty::U8 => "u8".to_string(),
                Ty::I8 => "i8".to_string(),
                Ty::U16 => "u16".to_string(),
                Ty::I16 => "i16".to_string(),
                Ty::U32 => "u32".to_string(),
                Ty::I32 => "i32".to_string(),
                Ty::U64 | Ty::Ptr => "u64".to_string(),
                Ty::I64 => "i64".to_string(),
                Ty::F32 => "f32".to_string(),
                Ty::F64 => "f64".to_string(),
                Ty::Bool => "bool".to_string(),
                Ty::Bytes(n) => format!("[u8; {n}]"),
                Ty::Struct(inner) => pascal(inner),
                Ty::Union(_) => {
                    let (size, align) = size_align(f.ty, Target::Bits64);
                    assert_eq!(align, 8, "{name}.{}", f.c);
                    format!("[u64; {}]", size / 8)
                }
            };
            // `type` is a word of Blood.
            let field = if f.c == "type" { "kind" } else { f.c };
            let _ = writeln!(s, "    pub {field}: {ty}");
        }
        s += "}\n\n";
        checks.push(format!(
            "    std.mem.size_of<{}>() == {}",
            pascal(name),
            layout(name, Target::Bits64).unwrap().size
        ));
    }
    let data = layout("ferritron_event", Target::Bits64)
        .unwrap()
        .offset("data");
    let _ = writeln!(
        s,
        "/// Where the part of an event that depends on its kind starts (`EventNote`), in bytes.\npub const EVENT_DATA: u64 = {data}\n"
    );
    s += "/// Whether Blood lays the structs out as the C ABI does.\npub fn sizes_match() -> bool {\n";
    s += &checks.join(" &&\n");
    s += "\n}\n";
    s
}

/// `crates/ferritron-wam/web/abi.js`: the wasm32 layout for the WAM guest loader.
pub fn javascript() -> String {
    let mut s = format!(
        "// {}\n// The C ABI's wasm32 layout: byte sizes and field offsets.\n\n",
        NOTE.replace("\n   ", "\n// ")
    );
    let _ = writeln!(s, "export const ABI_VERSION = {};", crate::abi::ABI_VERSION);
    let _ = writeln!(
        s,
        "export const MAX_PARAM_QUEUES = {};\n",
        crate::abi::MAX_PARAM_QUEUES
    );
    s += "export const LAYOUT = {\n";
    for def in STRUCTS.iter().filter(|d| d.typedef) {
        let l = layout(def.c, Target::Wasm32).unwrap();
        let _ = write!(
            s,
            "  {}: {{ sizeof: {}",
            def.c.trim_start_matches("ferritron_"),
            l.size
        );
        for f in &l.fields {
            let _ = write!(s, ", \"{}\": {}", f.path, f.offset);
        }
        s += " },\n";
    }
    s += "};\n";
    s
}

/// The generated files: (path from the repository root, contents).
pub fn generated_files() -> [(&'static str, String); 4] {
    [
        (
            "crates/ferritron-core/include/ferritron_abi_layout.h",
            c_header(),
        ),
        ("bindings/csharp/FerritronAbi.g.cs", csharp()),
        ("bindings/blood/abi.g.blood", blood()),
        ("crates/ferritron-wam/web/abi.js", javascript()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi_layout_table_matches_the_rust_structs() {
        check_against_rust(Target::NATIVE.expect("tests run on a 64-bit target"));
    }

    #[test]
    fn abi_layout_known_sizes() {
        // The numbers the 2.0.0 header asserted by hand (64-bit).
        for (c, size) in [
            ("ferritron_event", 24),
            ("ferritron_process_data", 96),
            ("ferritron_process_result", 8),
            ("ferritron_param_point", 16),
            ("ferritron_param_queue", 16),
            ("ferritron_param_info", 64),
            ("ferritron_plugin_info", 176),
            ("ferritron_plugin_api", 144),
            ("ferritron_transport", 56),
        ] {
            assert_eq!(layout(c, Target::Bits64).unwrap().size, size, "{c}");
        }
        // wasm32: what ferritron-wasm writes into a guest's memory.
        let pd = layout("ferritron_process_data", Target::Wasm32).unwrap();
        assert_eq!(
            (pd.size, pd.offset("silent_inputs"), pd.offset("flags")),
            (72, 56, 68)
        );
        assert_eq!(
            layout("ferritron_param_queue", Target::Wasm32)
                .unwrap()
                .size,
            12
        );
        assert_eq!(
            layout("ferritron_plugin_api", Target::Wasm32)
                .unwrap()
                .offset("get_extension"),
            68
        );
        let ev = layout("ferritron_event", Target::Wasm32).unwrap();
        assert_eq!(
            (
                ev.size,
                ev.offset("data.param.normalized"),
                ev.offset("data.note.key")
            ),
            (24, 16, 14)
        );
    }

    #[test]
    fn abi_layout_generated_files_are_current() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let update = std::env::var_os("FERRITRON_UPDATE_ABI").is_some();
        let mut stale = Vec::new();
        for (path, text) in generated_files() {
            let file = root.join(path);
            // Files are compared without regard to line endings (git may check them out with CRLF).
            let current = std::fs::read_to_string(&file)
                .unwrap_or_default()
                .replace("\r\n", "\n");
            if current != text {
                if update {
                    std::fs::write(&file, &text).unwrap();
                } else {
                    stale.push(path);
                }
            }
        }
        assert!(
            stale.is_empty(),
            "out of date: {stale:?}; run FERRITRON_UPDATE_ABI=1 cargo test -p ferritron-core --lib abi_layout"
        );
    }
}

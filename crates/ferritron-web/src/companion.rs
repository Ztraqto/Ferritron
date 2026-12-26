use super::{WebAssets, json_str};
use ferritron_core::abi::{self, PluginApi, ViewApi};
use ferritron_core::companion::parameters;
use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

pub use ferritron_core::companion::Kind;

/// Implemented by ferritron_macros::companion_web!.
pub trait Companion: WebAssets + Sized + 'static {
    const CONFIG: (&'static str, &'static [(&'static str, Kind)]);
    const VIEW: ViewApi;
    const KEEP_ASPECT: bool;
}

// One exported entry point per shell binary, just like companion::load.
static SHELL: OnceLock<PluginApi> = OnceLock::new();

fn library<C: Companion>() -> Option<&'static PluginApi> {
    ferritron_core::companion::load(C::CONFIG.0)
}

#[doc(hidden)]
pub fn companion_entry<C: Companion>() -> *const PluginApi {
    let Some(api) = library::<C>() else {
        return std::ptr::null();
    };
    SHELL.get_or_init(|| PluginApi {
        create: create::<C>,
        destroy: destroy::<C>,
        get_extension: extension::<C>,
        ..*api
    })
}

// Keep the shared browser alive between editor opens while an instance exists.
// These callbacks are only installed after the loader has cached a successful load.
unsafe extern "C" fn create<C: Companion>() -> *mut c_void {
    let instance = unsafe { (library::<C>().unwrap().create)() };
    if !instance.is_null() {
        super::preload::<C>(true);
    }
    instance
}

unsafe extern "C" fn destroy<C: Companion>(instance: *mut c_void) {
    unsafe { (library::<C>().unwrap().destroy)(instance) };
    if !instance.is_null() {
        super::preload::<C>(false);
    }
}

unsafe extern "C" fn extension<C: Companion>(id: *const c_char) -> *const c_void {
    if id.is_null() {
        return std::ptr::null();
    }
    let name = unsafe { CStr::from_ptr(id) };
    if name == abi::EXT_VIEW || (C::KEEP_ASPECT && name == abi::EXT_VIEW_ASPECT) {
        return std::ptr::from_ref(&C::VIEW).cast();
    }
    unsafe { (library::<C>().unwrap().get_extension)(id) }
}

#[doc(hidden)]
pub const fn companion_view<C: Companion>(
    size: (u32, u32),
    min: (u32, u32),
    max: (u32, u32),
) -> ViewApi {
    super::make_view::<C, CompanionSource<C>>(size, min, max)
}

pub(super) struct CompanionSource<C>(std::marker::PhantomData<C>);

pub(super) struct Parameter {
    pub id: u32,
    pub key: &'static str,
    pub builtin: bool,
    pub data: Data,
}

pub(super) enum Data {
    Rust(
        usize,
        &'static ferritron_core::ParamInfo,
        fn(usize, &ferritron_core::ParamInfo, f64) -> String,
    ),
    Library(&'static PluginApi, serde_json::Value),
}

impl Parameter {
    pub fn normalize(&self, value: f64) -> f64 {
        match &self.data {
            Data::Rust(_, info, _) => info.normalize(value),
            Data::Library(api, _) => unsafe { (api.to_normalized)(self.id, value) },
        }
    }
    pub fn describe(&self, normalized: f64) -> String {
        match &self.data {
            Data::Rust(index, info, describe) => describe(*index, info, normalized),
            Data::Library(api, meta) => {
                let plain = unsafe { (api.to_plain)(self.id, normalized) };
                let mut state = meta.clone();
                state["value"] = plain.into();
                state["normalized"] = normalized.into();
                state["text"] = ferritron_core::companion::format_value(self.id, normalized)
                    .unwrap_or_else(|| plain.to_string())
                    .into();
                state.to_string()
            }
        }
    }
}

fn parameter(api: &'static PluginApi, info: &ferritron_core::ParamInfo) -> Parameter {
    use ferritron_core::ParamKind;
    let id = info.id;
    let mut meta = serde_json::json!({
        "id": id, "name": info.name, "unit": info.unit,
        "min": info.denormalize(0.0), "max": info.denormalize(1.0)
    });
    let label = match info.kind {
        ParamKind::Float { .. } => "float",
        ParamKind::Bool => "bool",
        ParamKind::Int { .. } => "int",
        ParamKind::Enum { choices } => {
            meta["choices"] = choices.into();
            "enum"
        }
    };
    meta["kind"] = label.into();
    Parameter {
        id,
        key: info.key,
        builtin: info.key == "ferritron.bypass",
        data: Data::Library(api, meta),
    }
}

pub(super) struct Editor {
    pub params: Vec<Parameter>,
    pub id_index: fn(u32) -> Option<usize>,
    pub instance: Option<ferritron_core::InstanceHandle>,
    pub settings: ferritron_core::Settings,
    pub plugin: String,
    pub messages: String,
    pub language: String,
}

pub(super) trait Source {
    fn editor(ctx: *mut c_void) -> Option<Editor>;
}

impl<C: Companion> Source for CompanionSource<C> {
    fn editor(_: *mut c_void) -> Option<Editor> {
        let api = library::<C>()?;
        let info = unsafe { api.info.as_ref()? };
        let id = unsafe { info.id.to_str()? };
        let params = parameters(C::CONFIG.0, C::CONFIG.1)?
            .iter()
            .map(|p| parameter(api, p))
            .collect();
        Some(Editor {
            params, id_index: |_| None, instance: None,
            settings: ferritron_core::settings_for(id),
            plugin: serde_json::json!({"id": id, "name": unsafe { info.name.to_str()? }, "vendor": unsafe { info.vendor.to_str()? }}).to_string(),
            messages: "{}".into(), language: "en".into(),
        })
    }
}

pub(super) struct RustSource<P>(std::marker::PhantomData<P>);

impl<P: ferritron_core::Process + ferritron_core::__private::PluginMeta> Source for RustSource<P> {
    fn editor(ctx: *mut c_void) -> Option<Editor> {
        use ferritron_core::ParamSet;
        let own = P::Params::infos().len();
        let params = abi::all_params::<P>()
            .filter(|(_, info)| info.key != "ferritron.mcp")
            .map(|(index, info)| Parameter {
                id: info.id,
                key: info.key,
                builtin: index >= own,
                data: Data::Rust(index, info, super::param_json::<P>),
            })
            .collect();
        let localized = P::localized();
        let messages: Vec<String> = localized
            .ui_messages()
            .iter()
            .map(|(k, v)| format!("{}:{}", json_str(k), json_str(v)))
            .collect();
        Some(Editor {
            params,
            id_index: P::Params::index_of,
            instance: ferritron_core::InstanceHandle::for_shim_ctx(ctx),
            settings: ferritron_core::settings::<P>(),
            plugin: format!(
                "{{\"id\":{},\"name\":{},\"vendor\":{}}}",
                json_str(P::INFO.id),
                json_str(P::INFO.name),
                json_str(P::INFO.vendor)
            ),
            messages: format!("{{{}}}", messages.join(",")),
            language: localized.language.to_string(),
        })
    }
}

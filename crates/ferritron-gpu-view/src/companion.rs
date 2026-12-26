//! In-process GPU and CPU editors for a library implementing the Ferritron C ABI.
use super::{GpuEditor, Ui};
use ferritron_core::abi::{self, PluginApi, ViewApi, ViewHost};
use ferritron_core::{__private::PluginMeta, Process, companion};
use std::ffi::{CStr, c_char, c_void};
use std::marker::PhantomData;
use std::sync::OnceLock;

pub(crate) trait Source {
    fn ui(host: ViewHost, size: (f64, f64)) -> Option<Ui>;
}

pub(crate) struct RustSource<P>(PhantomData<P>);
impl<P: Process + PluginMeta> Source for RustSource<P> {
    fn ui(host: ViewHost, size: (f64, f64)) -> Option<Ui> {
        Some(Ui::new::<P>(host, size))
    }
}

/// The shell declares its library and the parameters it expects, excluding bypass.
pub trait Companion: Sized + 'static {
    const FILE: &'static str;
    const KEYS: &'static [(&'static str, companion::Kind)];
    const VIEW: ViewApi;
    const KEEP_ASPECT: bool;
    const PRELOAD: bool;
}

struct Library<C>(PhantomData<C>);

impl<C: Companion> Source for Library<C> {
    fn ui(host: ViewHost, size: (f64, f64)) -> Option<Ui> {
        let infos = companion::parameters(C::FILE, C::KEYS)?;
        let mut ui = Ui::base(host, size, infos, |key| {
            companion::parameters(C::FILE, C::KEYS)?
                .iter()
                .position(|i| i.key == key)
        });
        ui.language = "en".into();
        Some(ui)
    }
}

/// Build the view using the same platform window and frame driver as a Rust plugin.
pub const fn view<C: Companion, E: GpuEditor>(
    size: (u32, u32),
    min: (u32, u32),
    max: (u32, u32),
) -> ViewApi {
    super::make_view::<Library<C>, E>(size, min, max)
}

/// Export one table per shell binary. Audio, state and non-view extensions stay in the library.
pub fn entry<C: Companion>() -> *const PluginApi {
    static SHELL: OnceLock<PluginApi> = OnceLock::new();
    let Some(api) = companion::load(C::FILE) else {
        return std::ptr::null();
    };
    SHELL.get_or_init(|| PluginApi {
        create: if C::PRELOAD { create::<C> } else { api.create },
        destroy: if C::PRELOAD {
            destroy::<C>
        } else {
            api.destroy
        },
        get_extension: extension::<C>,
        ..*api
    })
}

unsafe extern "C" fn create<C: Companion>() -> *mut c_void {
    let instance = unsafe { (companion::load(C::FILE).unwrap().create)() };
    if !instance.is_null() {
        super::preload(true);
    }
    instance
}
unsafe extern "C" fn destroy<C: Companion>(instance: *mut c_void) {
    unsafe { (companion::load(C::FILE).unwrap().destroy)(instance) };
    if !instance.is_null() {
        super::preload(false);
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
    if name == abi::EXT_VIEW_LIMITS {
        return std::ptr::from_ref(&super::VIEW_LIMITS).cast();
    }
    unsafe { (companion::load(C::FILE).unwrap().get_extension)(id) }
}

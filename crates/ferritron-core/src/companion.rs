//! Companion libraries: plugins whose code lives in a second library next to
//! the plugin binary (design doc 7, language hosts).
//!
//! Some languages build their own shared library, with their own runtime
//! inside: C# with NativeAOT today, and later Python (a library that embeds
//! the interpreter) and others. Such a library exports
//! `ferritron_plugin_entry` like any Ferritron plugin. The plugin binary is
//! then a small Rust crate with the format adapters whose entry point loads
//! the companion from its own folder and hands its table on:
//!
//! ```ignore
//! ferritron_core::companion_plugin!("Gain.managed.dll");
//! ```
//!
//! `cargo ferritron bundle` copies companions listed in the project file
//! (`[companion] files`) next to the binary. The companion is loaded once,
//! by full path, and stays loaded: runtimes such as .NET's cannot unload.
//! Its `process` runs with denormals flushed, as Rust plugins do (some
//! languages, C# among them, cannot set the FPU flags themselves).

use crate::abi::{ABI_VERSION, PluginApi};
use crate::{ParamInfo, ParamKind, ParamRef, ParamScale, ParamText, ParsedText};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::OnceLock;

static LOADED: OnceLock<Option<PluginApi>> = OnceLock::new();

/// Loads `file_name` from the folder of the plugin binary (once) and returns
/// its plugin table, or None (and a line in `%TEMP%/ferritron-companion.log`).
pub fn load(file_name: &str) -> Option<&'static PluginApi> {
    LOADED
        .get_or_init(|| match try_load(file_name) {
            Ok(api) => {
                let _ = ORIGINAL.set(api as *const PluginApi as usize);
                // The companion's table, with `process` behind a denormal guard.
                let mut wrapped = *api;
                wrapped.process = guarded_process;
                Some(wrapped)
            }
            Err(message) => {
                log(&message);
                None
            }
        })
        .as_ref()
}

/// The companion's own table (for `guarded_process`).
static ORIGINAL: OnceLock<usize> = OnceLock::new();

unsafe extern "C" fn guarded_process(
    instance: *mut c_void,
    data: *const crate::abi::ProcessData,
) -> crate::abi::ProcessResult {
    let Some(&api) = ORIGINAL.get() else {
        return crate::abi::ProcessResult::default();
    };
    // SAFETY: the companion is never unloaded.
    let api = unsafe { &*(api as *const PluginApi) };
    let _denormals = crate::abi::DenormalGuard::new();
    unsafe { (api.process)(instance, data) }
}

fn try_load(file_name: &str) -> Result<&'static PluginApi, String> {
    let path = sys::module_dir()
        .ok_or("cannot find the plugin binary's folder")?
        .join(file_name);
    let handle = sys::open(&path)?;
    let entry = sys::symbol(handle, c"ferritron_plugin_entry");
    if entry.is_null() {
        return Err(format!(
            "{} does not export ferritron_plugin_entry",
            path.display()
        ));
    }
    let entry: unsafe extern "C" fn() -> *const PluginApi = unsafe { std::mem::transmute(entry) };
    let api = unsafe { entry().as_ref() }
        .ok_or_else(|| format!("{}: ferritron_plugin_entry returned null", path.display()))?;
    if api.abi_version != ABI_VERSION || (api.struct_size as usize) < size_of::<PluginApi>() {
        return Err(format!(
            "{} was built for another Ferritron ABI version",
            path.display()
        ));
    }
    Ok(api)
}

/// Report a companion load or editor error in the shared diagnostic log.
pub fn log(message: &str) {
    crate::util::append_temp_log("ferritron-companion.log", message);
}

/// Interpretation of an ABI parameter. Names, bounds and labels come from the library.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Float,
    Int,
    Bool,
    Enum,
}

/// One parameter table per shell, just like the loaded library. No editor owns its strings.
static PARAMETERS: OnceLock<Option<Vec<ParamInfo>>> = OnceLock::new();

/// Resolve the shell's keys against the library, including a bypass identified by its flag.
pub fn parameters(file: &str, keys: &[(&'static str, Kind)]) -> Option<&'static [ParamInfo]> {
    let api = load(file)?;
    PARAMETERS.get_or_init(|| {
        let result = read_parameters(api, keys);
        if let Err(reason) = &result {
            let message = format!("{file}: companion editor parameter keys or kinds disagree with library: {reason}");
            log(&message);
            eprintln!("Ferritron: {message}");
        }
        result.ok()
    }).as_deref()
}

/// Return the cached library descriptors only when these are the shell's parameters.
pub fn editor_parameters(infos: &[ParamInfo]) -> Option<&'static [ParamInfo]> {
    PARAMETERS
        .get()?
        .as_deref()
        .filter(|p| std::ptr::eq(*p, infos))
}

fn read_parameters(
    api: &'static PluginApi,
    keys: &[(&'static str, Kind)],
) -> Result<Vec<ParamInfo>, String> {
    let mut result = Vec::new();
    let mut remaining = keys.to_vec();
    for index in 0..unsafe { (api.param_count)() } {
        let mut raw = std::mem::MaybeUninit::uninit();
        if !unsafe { (api.param_info)(index, raw.as_mut_ptr()) } {
            return Err(format!("param_info({index}) failed"));
        }
        let info = unsafe { raw.assume_init() };
        let id = info.id;
        // Bindings may hash the bypass key instead of using Rust's reserved ID.
        const PARAM_BYPASS: u32 = 1 << 1;
        let (key, kind) = if info.flags & PARAM_BYPASS != 0 {
            ("ferritron.bypass", Kind::Bool)
        } else {
            let pos = remaining
                .iter()
                .position(|(k, _)| *k != "ferritron.bypass" && crate::__private::param_id(k) == id)
                .ok_or_else(|| format!("unexpected ID {id}, remaining keys {remaining:?}"))?;
            remaining.swap_remove(pos)
        };
        if result
            .iter()
            .any(|p: &ParamInfo| p.id == id || p.key == key)
        {
            return Err(format!("duplicate {key} or ID {id}"));
        }
        let param = ParamRef {
            index: index as usize,
            id,
            key,
        };
        let min = unsafe { (api.to_plain)(id, 0.0) };
        let max = unsafe { (api.to_plain)(id, 1.0) };
        let steps = info.step_count;
        let kind = match kind {
            Kind::Float if steps == 0 && min.is_finite() && max.is_finite() && max > min => {
                ParamKind::Float { min, max }
            }
            Kind::Bool if steps == 1 && min == 0.0 && max == 1.0 => ParamKind::Bool,
            Kind::Int
                if steps > 0
                    && min.fract() == 0.0
                    && max - min == f64::from(steps)
                    && min >= i32::MIN as f64
                    && max <= i32::MAX as f64
                    && steps <= i32::MAX as u32 =>
            {
                ParamKind::Int {
                    min: min as i32,
                    max: max as i32,
                }
            }
            Kind::Enum if steps > 0 && min == 0.0 && max == f64::from(steps) => {
                let choices = (0..=steps)
                    .map(|i| {
                        let n = unsafe { (api.to_normalized)(id, f64::from(i)) };
                        formatted(api, id, n)
                            .map(|s| &*s.leak())
                            .ok_or_else(|| format!("{key}: cannot format choice {i}"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                ParamKind::Enum {
                    choices: choices.leak(),
                }
            }
            _ => {
                return Err(format!(
                    "{key}: expected {kind:?}, got {min}..{max}, {steps} steps"
                ));
            }
        };
        let default = unsafe { (api.to_plain)(id, info.default_normalized) };
        if !(min..=max).contains(&default) {
            return Err(format!("{key}: invalid default {default}"));
        }
        // Copy even when the binding only keeps its descriptor strings until the next query.
        let name = unsafe { info.name.to_str() }
            .ok_or("invalid name")?
            .to_owned()
            .leak();
        let unit = unsafe { info.unit.to_str() }
            .ok_or("invalid unit")?
            .to_owned()
            .leak();
        result.push(ParamInfo {
            id,
            key,
            name,
            unit,
            kind,
            default,
            scale: ParamScale::Custom {
                normalize,
                denormalize,
                param,
            },
            text: Some(ParamText::Custom {
                format: display,
                parse: |_, _| ParsedText::Default,
                param,
            }),
        });
    }
    if !remaining.is_empty() {
        return Err(format!("missing {remaining:?}"));
    }
    Ok(result)
}

// Installed only after load() has cached this shell's library.
fn loaded() -> &'static PluginApi {
    LOADED
        .get()
        .and_then(Option::as_ref)
        .expect("companion loaded")
}
fn normalize(p: ParamRef, v: f64) -> f64 {
    unsafe { (loaded().to_normalized)(p.id, v) }
}
fn denormalize(p: ParamRef, n: f64) -> f64 {
    unsafe { (loaded().to_plain)(p.id, n) }
}
fn display(p: ParamRef, v: f64, out: &mut dyn std::fmt::Write) -> bool {
    formatted(loaded(), p.id, normalize(p, v)).is_some_and(|s| out.write_str(&s).is_ok())
}

/// Format a normalized value with the loaded companion.
pub fn format_value(id: u32, normalized: f64) -> Option<String> {
    formatted(LOADED.get()?.as_ref()?, id, normalized)
}

fn formatted(api: &PluginApi, id: u32, normalized: f64) -> Option<String> {
    let mut buf = [0; 1024];
    let len = unsafe { (api.format_param)(id, normalized, buf.as_mut_ptr(), buf.len() as u32) };
    Some(String::from_utf8_lossy(buf.get(..usize::try_from(len).ok()?)?).into_owned())
}

/// Defines `ferritron_plugin_entry` as the plugin in companion `file_name`
/// (a file next to the plugin binary).
#[macro_export]
macro_rules! companion_plugin {
    ($file_name:expr) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn ferritron_plugin_entry() -> *const $crate::abi::PluginApi {
            $crate::companion::load($file_name).map_or(::core::ptr::null(), |api| api as *const _)
        }
    };
}

#[cfg(windows)]
mod sys {
    use super::*;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(path: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn GetModuleHandleExW(flags: u32, address: *const u16, module: *mut *mut c_void) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, buffer: *mut u16, size: u32) -> u32;
    }

    pub fn module_dir() -> Option<PathBuf> {
        let mut module = std::ptr::null_mut();
        // FROM_ADDRESS | UNCHANGED_REFCOUNT: the module containing this function.
        if unsafe { GetModuleHandleExW(0x4 | 0x2, module_dir as *const u16, &mut module) } == 0 {
            return None;
        }
        let mut buf = vec![0u16; 32_768];
        let len =
            unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
        let path = PathBuf::from(std::ffi::OsString::from_wide(buf.get(..len)?));
        path.parent().map(PathBuf::from)
    }

    pub fn open(path: &std::path::Path) -> Result<*mut c_void, String> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let handle = unsafe { LoadLibraryW(wide.as_ptr()) };
        if handle.is_null() {
            return Err(format!(
                "cannot load {}: {}",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }
        Ok(handle)
    }

    pub fn symbol(handle: *mut c_void, name: &std::ffi::CStr) -> *mut c_void {
        unsafe { GetProcAddress(handle, name.as_ptr().cast()) }
    }
}

#[cfg(unix)]
mod sys {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_int};
    use std::os::unix::ffi::OsStrExt;

    #[repr(C)]
    struct DlInfo {
        fname: *const c_char,
        fbase: *mut c_void,
        sname: *const c_char,
        saddr: *mut c_void,
    }

    unsafe extern "C" {
        fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
        fn dladdr(address: *const c_void, info: *mut DlInfo) -> c_int;
    }

    const RTLD_NOW: c_int = 2;

    pub fn module_dir() -> Option<PathBuf> {
        let mut info = DlInfo {
            fname: std::ptr::null(),
            fbase: std::ptr::null_mut(),
            sname: std::ptr::null(),
            saddr: std::ptr::null_mut(),
        };
        if unsafe { dladdr(module_dir as *const c_void, &mut info) } == 0 || info.fname.is_null() {
            return None;
        }
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(
            unsafe { CStr::from_ptr(info.fname) }.to_bytes(),
        ));
        path.parent().map(PathBuf::from)
    }

    pub fn open(path: &std::path::Path) -> Result<*mut c_void, String> {
        let c = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| "path contains NUL".to_string())?;
        let handle = unsafe { dlopen(c.as_ptr(), RTLD_NOW) };
        if handle.is_null() {
            let error = unsafe { dlerror() };
            let error = if error.is_null() {
                "unknown error".into()
            } else {
                unsafe { CStr::from_ptr(error) }.to_string_lossy()
            };
            return Err(format!("cannot load {}: {error}", path.display()));
        }
        Ok(handle)
    }

    pub fn symbol(handle: *mut c_void, name: &CStr) -> *mut c_void {
        unsafe { dlsym(handle, name.as_ptr()) }
    }
}

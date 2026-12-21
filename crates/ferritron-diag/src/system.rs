//! What the diagnostic report says about the computer and the host: OS, CPU, memory, the host application and the
//! plugin format. Nothing personal: no computer or user name, and no folder paths (only file names are kept).

/// The computer and the host, as far as this process can tell.
#[derive(Clone, Debug, Default)]
pub struct System {
    /// "Windows 11 23H2 (build 22631.4460)", "macOS 15.1", "Ubuntu 24.04 LTS".
    pub os: String,
    pub arch: &'static str,
    /// "AMD Ryzen 7 5800X 8-Core Processor".
    pub cpu: String,
    /// Logical processors the process may use.
    pub threads: usize,
    /// The SIMD extensions the DSP can use ("SSE4.2 AVX AVX2 FMA").
    pub simd: String,
    /// Installed memory (bytes).
    pub memory: Option<u64>,
    /// The host's executable ("Ableton Live 12 Suite.exe"), its product name and version where the file says.
    pub host_file: String,
    pub host_name: Option<String>,
    pub host_version: Option<String>,
    /// The plugin format this copy was loaded as ("VST3", "CLAP", "AU", "LV2", "Standalone"), from
    /// the plugin's own file.
    pub format: String,
}

impl System {
    /// The host as one line: "Ableton Live 12 Suite 12.1.5", else its file name.
    pub fn host_line(&self) -> String {
        match (&self.host_name, &self.host_version) {
            (Some(n), Some(v)) => format!("{n} {v}"),
            (Some(n), None) => n.clone(),
            (None, Some(v)) => format!("{} {v}", self.host_file),
            (None, None) => self.host_file.clone(),
        }
    }
}

pub fn collect() -> System {
    let mut s = System {
        arch: std::env::consts::ARCH,
        threads: std::thread::available_parallelism().map_or(1, |n| n.get()),
        cpu: cpu_brand(),
        simd: simd(),
        ..Default::default()
    };
    s.os = imp::os();
    s.memory = imp::memory();
    let (file, name, version) = imp::host();
    s.host_file = file;
    s.host_name = name.filter(|n| !n.trim().is_empty());
    s.host_version = version.filter(|v| !v.trim().is_empty());
    s.format = imp::own_module().map_or_else(
        || "Unknown".to_string(),
        |p| {
            let f = format_of(&p);
            // the code is in the executable itself: a standalone app
            if f == "Unknown" && std::env::current_exe().is_ok_and(|e| e.to_string_lossy() == p) {
                "Standalone".to_string()
            } else {
                f.to_string()
            }
        },
    );
    s
}

/// The plugin format of a module path (the bundle or file extension); "Unknown" when none.
pub fn format_of(path: &str) -> &'static str {
    let p = path.to_ascii_lowercase().replace('\\', "/");
    if p.contains(".vst3/") || p.ends_with(".vst3") {
        "VST3"
    } else if p.contains(".clap/") || p.ends_with(".clap") {
        "CLAP"
    } else if p.contains(".component/") || p.ends_with(".component") {
        "AU"
    } else if p.contains(".lv2/") {
        "LV2"
    } else {
        "Unknown"
    }
}

/// The last part of a path (no folders: they may name the user).
#[cfg_attr(not(windows), allow(dead_code))]
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
#[allow(unused_unsafe)]
fn cpu_brand() -> String {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::__cpuid;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::__cpuid;
    // SAFETY: CPUID exists on every x86-64 CPU and on every x86 CPU Rust targets.
    let max = unsafe { __cpuid(0x8000_0000) }.eax;
    if max < 0x8000_0004 {
        return "Unknown x86 CPU".into();
    }
    let mut bytes = Vec::with_capacity(48);
    for leaf in 0x8000_0002u32..=0x8000_0004 {
        let r = unsafe { __cpuid(leaf) };
        for v in [r.eax, r.ebx, r.ecx, r.edx] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    let s = String::from_utf8_lossy(&bytes)
        .trim_matches(char::from(0))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if s.is_empty() {
        "Unknown x86 CPU".into()
    } else {
        s
    }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
fn cpu_brand() -> String {
    imp::cpu_brand().unwrap_or_else(|| format!("Unknown {} CPU", std::env::consts::ARCH))
}

fn simd() -> String {
    let mut v: Vec<&str> = Vec::new();
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    {
        if std::arch::is_x86_feature_detected!("sse4.2") {
            v.push("SSE4.2");
        }
        if std::arch::is_x86_feature_detected!("avx") {
            v.push("AVX");
        }
        if std::arch::is_x86_feature_detected!("avx2") {
            v.push("AVX2");
        }
        if std::arch::is_x86_feature_detected!("fma") {
            v.push("FMA");
        }
        if std::arch::is_x86_feature_detected!("avx512f") {
            v.push("AVX-512F");
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        if std::arch::is_aarch64_feature_detected!("neon") {
            v.push("NEON");
        }
    }
    if v.is_empty() {
        "none detected".into()
    } else {
        v.join(" ")
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::ptr::null_mut;

    #[repr(C)]
    struct OsVersionInfoW {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        csd: [u16; 128],
    }

    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page: u64,
        avail_page: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended: u64,
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoW) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatusEx) -> i32;
        fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
        fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut *mut c_void) -> i32;
    }

    #[link(name = "version")]
    unsafe extern "system" {
        fn GetFileVersionInfoSizeW(file: *const u16, handle: *mut u32) -> u32;
        fn GetFileVersionInfoW(file: *const u16, handle: u32, len: u32, data: *mut c_void) -> i32;
        fn VerQueryValueW(
            block: *const c_void,
            sub_block: *const u16,
            buffer: *mut *mut c_void,
            len: *mut u32,
        ) -> i32;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            key: *mut c_void,
            sub_key: *const u16,
            value: *const u16,
            flags: u32,
            ty: *mut u32,
            data: *mut c_void,
            len: *mut u32,
        ) -> i32;
    }

    const HKEY_LOCAL_MACHINE: isize = 0x8000_0002u32 as i32 as isize;
    const RRF_RT_REG_SZ: u32 = 0x2;
    const RRF_RT_REG_DWORD: u32 = 0x10;
    const GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT: u32 = 0x2;
    const GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS: u32 = 0x4;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn from_wide(w: &[u16]) -> String {
        let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
        String::from_utf16_lossy(&w[..end])
    }

    const CURRENT_VERSION: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";

    fn reg_string(value: &str) -> Option<String> {
        let (sub, name) = (wide(CURRENT_VERSION), wide(value));
        let mut buf = [0u16; 256];
        let mut len = (buf.len() * 2) as u32;
        // SAFETY: the buffer and its length in bytes are passed together.
        let r = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE as *mut c_void,
                sub.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        (r == 0).then(|| from_wide(&buf)).filter(|s| !s.is_empty())
    }

    fn reg_dword(value: &str) -> Option<u32> {
        let (sub, name) = (wide(CURRENT_VERSION), wide(value));
        let mut v = 0u32;
        let mut len = 4u32;
        // SAFETY: a DWORD and its size.
        let r = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE as *mut c_void,
                sub.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&mut v as *mut u32).cast(),
                &mut len,
            )
        };
        (r == 0).then_some(v)
    }

    pub fn os() -> String {
        let mut info = OsVersionInfoW {
            size: std::mem::size_of::<OsVersionInfoW>() as u32,
            major: 0,
            minor: 0,
            build: 0,
            platform: 0,
            csd: [0; 128],
        };
        // SAFETY: the structure's size is set as the call requires.
        if unsafe { RtlGetVersion(&mut info) } != 0 {
            return "Windows (version unknown)".into();
        }
        let name = match (info.major, info.minor, info.build) {
            (10, 0, b) if b >= 22000 => "Windows 11".to_string(),
            (10, 0, _) => "Windows 10".to_string(),
            (6, 3, _) => "Windows 8.1".to_string(),
            (6, 2, _) => "Windows 8".to_string(),
            (6, 1, _) => "Windows 7".to_string(),
            (a, b, _) => format!("Windows {a}.{b}"),
        };
        let edition = reg_string("EditionID")
            .map(|e| format!(" {e}"))
            .unwrap_or_default();
        let display = reg_string("DisplayVersion")
            .map(|d| format!(" {d}"))
            .unwrap_or_default();
        let ubr = reg_dword("UBR")
            .map(|u| format!(".{u}"))
            .unwrap_or_default();
        format!("{name}{edition}{display} (build {}{ubr})", info.build)
    }

    pub fn memory() -> Option<u64> {
        let mut m = MemoryStatusEx {
            length: std::mem::size_of::<MemoryStatusEx>() as u32,
            load: 0,
            total_phys: 0,
            avail_phys: 0,
            total_page: 0,
            avail_page: 0,
            total_virtual: 0,
            avail_virtual: 0,
            avail_extended: 0,
        };
        // SAFETY: the length is set as the call requires.
        (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m.total_phys)
    }

    fn module_path(module: *mut c_void) -> Option<String> {
        let mut buf = vec![0u16; 32768];
        // SAFETY: the buffer's length in characters is passed.
        let n = unsafe { GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) } as usize;
        (n > 0 && n < buf.len()).then(|| String::from_utf16_lossy(&buf[..n]))
    }

    /// The file this code was loaded from (the plugin's DLL inside its bundle).
    pub fn own_module() -> Option<String> {
        let mut module: *mut c_void = null_mut();
        let addr = own_module as fn() -> Option<String> as *const u16;
        // SAFETY: FROM_ADDRESS takes any address inside the module; UNCHANGED_REFCOUNT needs no release.
        let ok = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                addr,
                &mut module,
            )
        };
        if ok == 0 {
            return None;
        }
        module_path(module)
    }

    /// The host's executable (file name only), its product name and version.
    pub fn host() -> (String, Option<String>, Option<String>) {
        let Some(path) = module_path(null_mut()) else {
            return ("Unknown".into(), None, None);
        };
        let (name, version) = version_strings(&path);
        (super::file_name(&path), name, version)
    }

    fn version_strings(path: &str) -> (Option<String>, Option<String>) {
        let file = wide(path);
        let mut handle = 0u32;
        // SAFETY: a NUL-terminated path.
        let size = unsafe { GetFileVersionInfoSizeW(file.as_ptr(), &mut handle) };
        if size == 0 {
            return (None, None);
        }
        let mut block = vec![0u8; size as usize];
        // SAFETY: the buffer has the size asked for.
        if unsafe { GetFileVersionInfoW(file.as_ptr(), 0, size, block.as_mut_ptr().cast()) } == 0 {
            return (None, None);
        }
        let query = |sub: &str| -> Option<(*const u8, u32)> {
            let sub = wide(sub);
            let mut p: *mut c_void = null_mut();
            let mut len = 0u32;
            // SAFETY: `block` holds the version resource read above; the answer points into it.
            let ok =
                unsafe { VerQueryValueW(block.as_ptr().cast(), sub.as_ptr(), &mut p, &mut len) };
            (ok != 0 && !p.is_null() && len > 0).then_some((p as *const u8, len))
        };
        let mut langs = Vec::new();
        if let Some((p, len)) = query("\\VarFileInfo\\Translation") {
            // SAFETY: pairs of u16 (language, code page), `len` bytes.
            let words = unsafe { std::slice::from_raw_parts(p as *const u16, (len / 2) as usize) };
            for pair in words.chunks_exact(2) {
                langs.push(format!("{:04x}{:04x}", pair[0], pair[1]));
            }
        }
        langs.extend([
            "040904b0".to_string(),
            "040904e4".to_string(),
            "000004b0".to_string(),
        ]);
        let get = |name: &str| -> Option<String> {
            langs.iter().find_map(|l| {
                let (p, len) = query(&format!("\\StringFileInfo\\{l}\\{name}"))?;
                // SAFETY: a string of `len` UTF-16 characters (with its NUL).
                let w = unsafe { std::slice::from_raw_parts(p as *const u16, len as usize) };
                Some(from_wide(w).trim().to_string()).filter(|s| !s.is_empty())
            })
        };
        (
            get("ProductName"),
            get("ProductVersion").or_else(|| get("FileVersion")),
        )
    }
}

#[cfg(unix)]
mod unix_common {
    use std::ffi::{CStr, c_char, c_int, c_void};

    #[repr(C)]
    struct DlInfo {
        fname: *const c_char,
        fbase: *mut c_void,
        sname: *const c_char,
        saddr: *mut c_void,
    }

    #[cfg_attr(target_os = "linux", link(name = "dl"))]
    unsafe extern "C" {
        fn dladdr(addr: *const c_void, info: *mut DlInfo) -> c_int;
    }

    /// The file this code was loaded from.
    pub fn own_module() -> Option<String> {
        let mut info = DlInfo {
            fname: std::ptr::null(),
            fbase: std::ptr::null_mut(),
            sname: std::ptr::null(),
            saddr: std::ptr::null_mut(),
        };
        let addr = own_module as fn() -> Option<String> as *const c_void;
        // SAFETY: any address inside a loaded image; `fname` stays valid while the image is loaded.
        if unsafe { dladdr(addr, &mut info) } == 0 || info.fname.is_null() {
            return None;
        }
        Some(
            unsafe { CStr::from_ptr(info.fname) }
                .to_string_lossy()
                .into_owned(),
        )
    }
}

#[cfg(target_os = "macos")]
mod imp {
    pub use super::unix_common::own_module;
    use std::ffi::{CString, c_char, c_int, c_void};

    unsafe extern "C" {
        fn sysctlbyname(
            name: *const c_char,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *mut c_void,
            newlen: usize,
        ) -> c_int;
    }

    fn sysctl_string(name: &str) -> Option<String> {
        let n = CString::new(name).ok()?;
        let mut len = 0usize;
        // SAFETY: asks for the size first.
        if unsafe {
            sysctlbyname(
                n.as_ptr(),
                std::ptr::null_mut(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } != 0
            || len == 0
        {
            return None;
        }
        let mut buf = vec![0u8; len];
        // SAFETY: the buffer has the size given.
        if unsafe {
            sysctlbyname(
                n.as_ptr(),
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } != 0
        {
            return None;
        }
        let end = buf
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(len.min(buf.len()));
        Some(String::from_utf8_lossy(&buf[..end]).trim().to_string()).filter(|s| !s.is_empty())
    }

    fn sysctl_u64(name: &str) -> Option<u64> {
        let n = CString::new(name).ok()?;
        let mut v = 0u64;
        let mut len = 8usize;
        // SAFETY: an 8-byte value.
        (unsafe {
            sysctlbyname(
                n.as_ptr(),
                (&mut v as *mut u64).cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        } == 0)
            .then_some(v)
    }

    pub fn os() -> String {
        let v = sysctl_string("kern.osproductversion").unwrap_or_else(|| "?".into());
        let build = sysctl_string("kern.osversion")
            .map(|b| format!(" (build {b})"))
            .unwrap_or_default();
        let model = sysctl_string("hw.model")
            .map(|m| format!(", {m}"))
            .unwrap_or_default();
        format!("macOS {v}{build}{model}")
    }

    pub fn memory() -> Option<u64> {
        sysctl_u64("hw.memsize")
    }

    #[allow(dead_code)]
    pub fn cpu_brand() -> Option<String> {
        sysctl_string("machdep.cpu.brand_string")
    }

    /// The app bundle's name and version (from its Info.plist, when it is XML), or the executable's name.
    pub fn host() -> (String, Option<String>, Option<String>) {
        let Ok(exe) = std::env::current_exe() else {
            return ("Unknown".into(), None, None);
        };
        let file = exe
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let bundle = exe
            .ancestors()
            .find(|a| a.extension().is_some_and(|e| e == "app"));
        let Some(bundle) = bundle else {
            return (file, None, None);
        };
        let plist = std::fs::read_to_string(bundle.join("Contents/Info.plist")).unwrap_or_default();
        let value = |key: &str| -> Option<String> {
            let at = plist.find(&format!("<key>{key}</key>"))?;
            let rest = &plist[at..];
            let s = rest.find("<string>")? + "<string>".len();
            let e = rest[s..].find("</string>")?;
            Some(rest[s..s + e].trim().to_string())
        };
        let name = value("CFBundleName")
            .or_else(|| bundle.file_stem().map(|s| s.to_string_lossy().into_owned()));
        (
            format!(
                "{}.app",
                bundle
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or(file)
            ),
            name,
            value("CFBundleShortVersionString"),
        )
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    pub use super::unix_common::own_module;

    pub fn os() -> String {
        let pretty = std::fs::read_to_string("/etc/os-release")
            .ok()
            .and_then(|t| {
                t.lines()
                    .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                    .map(|v| v.trim_matches('"').to_string())
            });
        let kernel = std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|k| format!(" (kernel {})", k.trim()))
            .unwrap_or_default();
        format!("{}{kernel}", pretty.unwrap_or_else(|| "Linux".into()))
    }

    pub fn memory() -> Option<u64> {
        let t = std::fs::read_to_string("/proc/meminfo").ok()?;
        let kb: u64 = t
            .lines()
            .find_map(|l| l.strip_prefix("MemTotal:"))?
            .trim()
            .trim_end_matches("kB")
            .trim()
            .parse()
            .ok()?;
        Some(kb * 1024)
    }

    #[allow(dead_code)]
    pub fn cpu_brand() -> Option<String> {
        let t = std::fs::read_to_string("/proc/cpuinfo").ok()?;
        t.lines().find_map(|l| {
            l.split_once(':')
                .filter(|(k, _)| k.trim() == "model name" || k.trim() == "Model")
                .map(|(_, v)| v.trim().to_string())
        })
    }

    pub fn host() -> (String, Option<String>, Option<String>) {
        let file = std::env::current_exe()
            .ok()
            .and_then(|e| e.file_name().map(|f| f.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "Unknown".into());
        (file, None, None)
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    pub fn os() -> String {
        std::env::consts::OS.to_string()
    }

    pub fn memory() -> Option<u64> {
        None
    }

    #[allow(dead_code)]
    pub fn cpu_brand() -> Option<String> {
        None
    }

    pub fn own_module() -> Option<String> {
        None
    }

    pub fn host() -> (String, Option<String>, Option<String>) {
        ("Unknown".into(), None, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_from_paths() {
        assert_eq!(
            format_of(
                r"C:\Program Files\Common Files\VST3\Plug.vst3\Contents\x86_64-win\Plug.vst3"
            ),
            "VST3"
        );
        assert_eq!(
            format_of("/Library/Audio/Plug-Ins/CLAP/Plug.clap/Contents/MacOS/Plug"),
            "CLAP"
        );
        assert_eq!(
            format_of("/Library/Audio/Plug-Ins/Components/Plug.component/Contents/MacOS/Plug"),
            "AU"
        );
        assert_eq!(format_of("/usr/lib/lv2/plug.lv2/plug.so"), "LV2");
        assert_eq!(format_of("/tmp/deps/plug-1234.exe"), "Unknown");
    }

    #[test]
    fn collects_something_without_paths() {
        let s = collect();
        assert!(!s.os.is_empty() && !s.cpu.is_empty() && s.threads >= 1);
        assert!(
            !s.host_file.contains('/') && !s.host_file.contains('\\'),
            "only the file name: {}",
            s.host_file
        );
    }
}

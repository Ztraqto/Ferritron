//! What Ferritron's build scripts share: finding the plugin-format SDKs the
//! developer provides (Ferritron never ships them), reporting what is missing
//! in words the developer can act on, and skipping native code for
//! cross-OS `cargo check` (`FERRITRON_SKIP_NATIVE`).

use std::path::{Path, PathBuf};

pub mod sdk;

/// Stops the build with `message`, one `cargo::error` per line.
pub fn fail(message: &str) -> ! {
    for line in message.lines() {
        println!("cargo::error={line}");
    }
    std::process::exit(1);
}

/// The folder of SDK `id` (`vst3`, `clap`, `ara`, `xclang`) by Ferritron's
/// rule ([`sdk`] module: pinned version, `sdk.toml`, environment variable,
/// managed folder); stops the build, listing where it looked, if missing.
pub fn sdk(id: &str) -> PathBuf {
    sdk_with_hint(id, "")
}

/// [`sdk`], adding `hint` (e.g. how to build without this format) to the
/// message when the SDK is missing.
pub fn sdk_with_hint(id: &str, hint: &str) -> PathBuf {
    let Some(spec) = sdk::find(id) else {
        fail(&format!("unknown SDK `{id}`"))
    };
    sdk::require(spec, hint)
}

/// The folder of SDK `id` if Ferritron's rule finds it.
pub fn optional_sdk(id: &str) -> Option<PathBuf> {
    sdk::optional(sdk::find(id)?)
}

/// The SDK folder in environment variable `var`; fails the build with `help`
/// when it is not set or does not contain every file of `probe` (relative
/// to the folder). Kept for build scripts written for 1.1; [`sdk`] also
/// finds SDKs in Ferritron's managed folder and `sdk.toml`.
pub fn sdk_dir(var: &str, probe: &[&str], help: &str) -> PathBuf {
    println!("cargo::rerun-if-env-changed={var}");
    let Some(dir) = std::env::var_os(var).map(PathBuf::from) else {
        fail(&format!("{var} is not set.\n{help}"));
    };
    if let Some(missing) = probe.iter().find(|p| !dir.join(p).is_file()) {
        fail(&format!(
            "{var} ({}) does not contain {missing}.\n{help}",
            dir.display()
        ));
    }
    dir
}

/// The SDK folder in `var` if it is set and contains `probe`; `None` otherwise.
pub fn optional_sdk_dir(var: &str, probe: &str) -> Option<PathBuf> {
    println!("cargo::rerun-if-env-changed={var}");
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|d| d.join(probe).is_file())
}

/// The developer's ARA SDK, when configured (`ARA_SDK_DIR`): the format
/// adapters then offer ARA to hosts.
pub fn ara_sdk_dir() -> Option<PathBuf> {
    optional_sdk("ara")
}

/// Whether to skip C, C++ and Objective-C code: `cargo check` for another OS
/// (e.g. macOS from Windows) has no toolchain for it, and the Rust code is
/// still checked.
pub fn skip_native() -> bool {
    println!("cargo::rerun-if-env-changed=FERRITRON_SKIP_NATIVE");
    std::env::var_os("FERRITRON_SKIP_NATIVE").is_some()
}

/// The directory of `ferritron_abi.h` and `ferritron.hpp`, published by
/// ferritron-core to crates that depend on it.
pub fn abi_include() -> PathBuf {
    std::env::var_os("DEP_FERRITRON_ABI_INCLUDE")
        .map(PathBuf::from)
        .expect("ferritron-core publishes its include directory")
}

/// Whether the target is Windows.
pub fn target_windows() -> bool {
    std::env::var_os("CARGO_CFG_WINDOWS").is_some()
}

/// `cargo::rerun-if-changed` for each of `paths`.
pub fn rerun_if_changed<P: AsRef<Path>>(paths: impl IntoIterator<Item = P>) {
    for path in paths {
        println!("cargo::rerun-if-changed={}", path.as_ref().display());
    }
}

/// Compiler flags for the C/C++ format shims of a shipping build (security plan SC-2), to pass
/// with `flag_if_supported`: Control Flow Guard and buffer security checks on
/// MSVC; the stack protector elsewhere. Empty unless the shim crate's `shipping` feature is on
/// (`ferritron/shipping`, which `cargo ferritron bundle --shipping` turns on).
pub fn shipping_shim_flags() -> &'static [&'static str] {
    println!("cargo::rerun-if-env-changed=CARGO_FEATURE_SHIPPING");
    if std::env::var_os("CARGO_FEATURE_SHIPPING").is_none() {
        return &[];
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
        // Not /sdl: it turns warnings of the SDK headers (strncpy in the VST 2 SDK, ...) into errors.
        &["/guard:cf", "/GS"]
    } else {
        &["-fstack-protector-strong", "-D_FORTIFY_SOURCE=2"]
    }
}

/// A compiled shim kept between builds and projects (performance plan BL-7): the VST3 and CLAP
/// shims took 3.9 s and 2.7 s on every clean build of every plugin. The key covers the shim's
/// source, every header it can include, the compiler, the target, the profile and the features;
/// the library lives in `<Ferritron data folder>/cache/shim/<key>/`. `FERRITRON_NO_SHIM_CACHE`
/// turns it off.
pub struct ShimCache {
    name: String,
    dir: Option<PathBuf>,
    cpp: bool,
}

impl ShimCache {
    /// `inputs`: the shim's source files and the folders of headers it includes (every `.h`,
    /// `.hpp`, `.c`, `.cpp` below them counts). `compiler`: the compiler cc chose.
    pub fn new(name: &str, inputs: &[PathBuf], compiler: &Path, cpp: bool) -> Self {
        println!("cargo::rerun-if-env-changed=FERRITRON_NO_SHIM_CACHE");
        let off = std::env::var_os("FERRITRON_NO_SHIM_CACHE").is_some();
        let dir = (!off).then(|| sdk::data_dir()).flatten().map(|data| {
            let mut hash = Fnv128::default();
            hash.write(name.as_bytes());
            for var in [
                "TARGET",
                "OPT_LEVEL",
                "DEBUG",
                "PROFILE",
                "CARGO_CFG_TARGET_FEATURE",
                "CARGO_FEATURE_SHIPPING",
                "CFLAGS",
                "CXXFLAGS",
                "FERRITRON_SDK_STAMP",
            ] {
                hash.write(var.as_bytes());
                hash.write(std::env::var(var).unwrap_or_default().as_bytes());
            }
            hash.write(compiler.to_string_lossy().as_bytes());
            if let Ok(meta) = std::fs::metadata(compiler) {
                hash.write(&meta.len().to_le_bytes());
            }
            for input in inputs {
                hash_tree(&mut hash, input);
            }
            data.join("cache")
                .join("shim")
                .join(format!("{:032x}", hash.0))
        });
        Self {
            name: name.to_string(),
            dir,
            cpp,
        }
    }

    fn file_name(&self) -> String {
        if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "msvc") {
            format!("{}.lib", self.name)
        } else {
            format!("lib{}.a", self.name)
        }
    }

    /// Takes the cached library when there is one: copies it into OUT_DIR and links it, as
    /// `cc::Build::compile` would. Returns false when the shim must be compiled.
    pub fn restore(&self) -> bool {
        let (Some(dir), Some(out)) = (&self.dir, std::env::var_os("OUT_DIR").map(PathBuf::from))
        else {
            return false;
        };
        let file = self.file_name();
        if std::fs::copy(dir.join(&file), out.join(&file)).is_err() {
            return false;
        }
        println!("cargo::rustc-link-search=native={}", out.display());
        println!("cargo::rustc-link-lib=static={}", self.name);
        if self.cpp && std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e != "msvc") {
            let apple = std::env::var("CARGO_CFG_TARGET_VENDOR").is_ok_and(|v| v == "apple");
            println!(
                "cargo::rustc-link-lib={}",
                if apple { "c++" } else { "stdc++" }
            );
        }
        true
    }

    /// Keeps the library just compiled into OUT_DIR for the next build (best effort).
    pub fn store(&self) {
        let (Some(dir), Some(out)) = (&self.dir, std::env::var_os("OUT_DIR").map(PathBuf::from))
        else {
            return;
        };
        let file = self.file_name();
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        // Written beside, then renamed: a parallel build never reads half a file.
        let partial = dir.join(format!("{file}.{}.partial", std::process::id()));
        if std::fs::copy(out.join(&file), &partial).is_ok()
            && std::fs::rename(&partial, dir.join(&file)).is_err()
        {
            let _ = std::fs::remove_file(&partial);
        }
    }
}

#[derive(Clone, Copy)]
struct Fnv128(u128);

impl Default for Fnv128 {
    fn default() -> Self {
        Self(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d)
    }
}

impl Fnv128 {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 ^= u128::from(*b);
            self.0 = self
                .0
                .wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013B);
        }
        // Separates fields: ("ab", "c") is not ("a", "bc").
        self.0 ^= 0xff;
        self.0 = self
            .0
            .wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013B);
    }
}

/// Hashes a file, or every C/C++ source and header below a folder (in a fixed order).
fn hash_tree(hash: &mut Fnv128, path: &Path) {
    if path.is_file() {
        hash.write(path.to_string_lossy().as_bytes());
        hash.write(&std::fs::read(path).unwrap_or_default());
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for entry in entries {
        if entry.is_dir() {
            hash_tree(hash, &entry);
        } else if entry.extension().is_some_and(|x| {
            ["h", "hpp", "c", "cpp"]
                .iter()
                .any(|e| x.eq_ignore_ascii_case(e))
        }) {
            hash_tree(hash, &entry);
        }
    }
}

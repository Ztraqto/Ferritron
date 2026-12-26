//! Builds Ferritron plugins written in Blood into the library that implements the C ABI
//! (`bindings/blood/ferritron.blood`). The plugin's `build.rs`:
//!
//! ```ignore
//! fn main() {
//!     ferritron_blood::build("blood", "MyPlugin");
//! }
//! ```
//!
//! `blood` is the folder with `package.blood` and `plugin.blood`. The binding is written into it
//! (`ferritron.g.blood`, `ferritron.g.c`), so that `blood check`, `blood test` and editors work
//! there too. The library goes to `OUT_DIR/blood/MyPlugin.dll` (`.so`, `.dylib`): list it in
//! `[companion] files`, and name it in `ferritron_core::companion_plugin!`.
//!
//! Like the plugin SDKs, the Blood compiler is the developer's: the environment variable
//! `BLOOD`, `PATH`, or the folders its installers use.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The Blood release the binding is tested with. Blood has no compatibility before its 1.0.
pub const TESTED_BLOOD: &str = "0.0.23";

/// The binding, as written into a plugin's folder.
const BINDING: [(&str, &[&str]); 2] = [
    (
        "ferritron.g.blood",
        &[
            "// Written by ferritron-blood from bindings/blood. Do not edit.\n\n",
            include_str!("../../../bindings/blood/ferritron.blood"),
            "\n",
            include_str!("../../../bindings/blood/abi.g.blood"),
        ],
    ),
    (
        "ferritron.g.c",
        &[include_str!("../../../bindings/blood/ferritron.c")],
    ),
];

/// Builds the Blood package in `dir` (relative to the crate) into the library `name`. Without a
/// Blood compiler the crate still builds, with a warning, but the plugin finds no companion and
/// stays empty; an error in the Blood code stops the build.
pub fn build(dir: &str, name: &str) {
    println!("cargo::rerun-if-env-changed=BLOOD");
    println!("cargo::rerun-if-env-changed=BLOOD_CPU");
    println!("cargo::rerun-if-env-changed=FERRITRON_SKIP_NATIVE");
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    let dir = Path::new(&var("CARGO_MANIFEST_DIR")).join(dir);
    let out = Path::new(&var("OUT_DIR")).join("blood");
    let suffix = match var("CARGO_CFG_TARGET_OS").as_str() {
        "windows" => ".dll",
        "macos" => ".dylib",
        _ => ".so",
    };
    let built = write_binding(&dir)
        .and_then(|()| blood_files(&dir))
        .and_then(|files| {
            // The files, not the folder: Blood may write into it.
            for file in files {
                println!("cargo::rerun-if-changed={}", file.display());
            }
            if std::env::var_os("FERRITRON_SKIP_NATIVE").is_some() {
                return Ok(());
            }
            let Some(blood) = compiler() else {
                println!(
                    "cargo::warning={name}: no Blood compiler found (set BLOOD, or install it: https://blood-lang.org); the plugin will be empty"
                );
                return Ok(());
            };
            std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
            compile(
                &blood,
                &dir,
                &out.join(format!("{name}{suffix}")),
                Some(&var("TARGET")),
            )
        });
    if let Err(message) = built {
        for line in message.lines() {
            println!("cargo::error={line}");
        }
        std::process::exit(1);
    }
}

/// Runs `blood build` on the package in `dir`, which must have the binding ([`write_binding`]).
/// `target`: a Rust target triple; `None` for this computer.
pub fn compile(
    blood: &Path,
    dir: &Path,
    library: &Path,
    target: Option<&str>,
) -> Result<(), String> {
    let manifest = dir.join("package.blood");
    let text = std::fs::read_to_string(&manifest)
        .map_err(|e| format!("cannot read {}: {e}", manifest.display()))?;
    let package =
        package_name(&text).ok_or_else(|| format!("{} has no name", manifest.display()))?;
    let mut command = Command::new(blood);
    command
        .current_dir(dir)
        .args(["build", package, "--emit", "cdylib", "-o"])
        .arg(library);
    if let Some(target) = target {
        command.args(["--target", target]);
    }
    // Blood's default needs AVX2; a plugin runs on its users' computers.
    let x64 = target.map_or(cfg!(target_arch = "x86_64"), |t| t.starts_with("x86_64"));
    if x64 && std::env::var_os("BLOOD_CPU").is_none() {
        command.env("BLOOD_CPU", "x86-64");
    }
    let output = command
        .output()
        .map_err(|e| format!("cannot run {}: {e}", blood.display()))?;
    if output.status.success() {
        return Ok(());
    }
    let version = Command::new(blood)
        .arg("--version")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    Err(format!(
        "{package}: blood build failed (tested with Blood {TESTED_BLOOD}, this is {version})\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

/// Writes the binding into a Blood package's folder, if it is not there or an older one.
pub fn write_binding(dir: &Path) -> Result<(), String> {
    for (file, parts) in BINDING {
        let path = dir.join(file);
        // Without regard to line endings: git may check the files out with CRLF.
        let text = parts.concat().replace("\r\n", "\n");
        if std::fs::read_to_string(&path).is_ok_and(|old| old.replace("\r\n", "\n") == text) {
            continue;
        }
        std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(())
}

/// The package's sources, in its subfolders too.
fn blood_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(blood_files(&path)?);
        } else if path.extension().is_some_and(|e| e == "blood" || e == "c") {
            files.push(path);
        }
    }
    Ok(files)
}

/// `name: "..."` of a `package.blood`.
fn package_name(text: &str) -> Option<&str> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("name:"))
        .and_then(|rest| rest.split('"').nth(1))
}

/// The Blood compiler, if there is one.
pub fn compiler() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("BLOOD") {
        return Some(PathBuf::from(path));
    }
    let exe = format!("blood{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let installed = [
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Programs/Blood/bin")),
        std::env::var_os("HOME").map(|d| PathBuf::from(d).join(".blood/bin")),
    ];
    std::env::split_paths(&path)
        .chain(installed.into_iter().flatten())
        .map(|dir| dir.join(&exe))
        .find(|file| file.is_file())
}

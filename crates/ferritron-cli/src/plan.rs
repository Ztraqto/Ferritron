//! What `bundle` builds when the project file says (`[build]`, performance plan BL-2), and the
//! shipping options: `--shipping` (security plan SC-2, PX-5, PX-9), `--fast` (BL-5) and the
//! commands run after linking (`[build] post_link`, PX-3).

use std::path::{Path, PathBuf};
use std::process::Command;

/// The cargo triple of a `[build] targets` name; `None` for this computer.
pub fn triple_of(name: &str) -> Option<&'static str> {
    let host = (std::env::consts::OS, std::env::consts::ARCH);
    match name {
        "windows-x64" if host == ("windows", "x86_64") => None,
        "windows-x64" => Some("x86_64-pc-windows-msvc"),
        "linux-x64" if host == ("linux", "x86_64") => None,
        "linux-x64" => Some("x86_64-unknown-linux-gnu"),
        "macos-universal" => Some("universal-apple-darwin"),
        "macos-arm64" if host == ("macos", "aarch64") => None,
        "macos-arm64" => Some("aarch64-apple-darwin"),
        "macos-x64" if host == ("macos", "x86_64") => None,
        "macos-x64" => Some("x86_64-apple-darwin"),
        "android" => Some("android"),
        "ios" => Some("ios"),
        "web" => Some("web"),
        _ => None,
    }
}

/// Whether `format` can be built for `os` (`windows`, `macos`, `linux`, `android`, `ios`, `web`).
pub fn buildable(format: &str, os: &str) -> bool {
    match format {
        "vst3" | "clap" | "lv2" => matches!(os, "windows" | "macos" | "linux"),
        "au" => os == "macos",
        "auv3" => matches!(os, "macos" | "ios"),
        "aax" | "vst2" => matches!(os, "windows" | "macos"),
        "standalone" => os != "web",
        "wam" => os == "web",
        _ => false,
    }
}

/// The `--features` list for one target: the user's list, the formats of `[build]` that can be
/// built there (`ferritron/<format>`), and `ferritron/shipping`. Formats that cannot are named
/// in `skipped`.
pub fn features(
    user: Option<&str>,
    formats: Option<&[String]>,
    os: &str,
    shipping: bool,
    skipped: &mut Vec<String>,
) -> Option<String> {
    let mut list: Vec<String> = user
        .into_iter()
        .flat_map(|l| l.split([',', ' ']))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    for format in formats.unwrap_or_default() {
        if buildable(format, os) {
            list.push(format!("ferritron/{format}"));
        } else {
            skipped.push(format.clone());
        }
    }
    if shipping {
        list.push("ferritron/shipping".into());
    }
    let mut seen = Vec::new();
    list.retain(|f| {
        let new = !seen.contains(f);
        seen.push(f.clone());
        new
    });
    (!list.is_empty()).then(|| list.join(","))
}

/// A new build seed: 128 bits from the system's random source (through std's hasher keys).
pub fn new_seed() -> String {
    use std::hash::{BuildHasher, Hasher};
    let part = || {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        h.finish()
    };
    format!("{:016x}{:016x}", part(), part())
}

/// Checks a seed given with `--seed`: 1 to 64 hex digits.
pub fn check_seed(seed: &str) -> Result<String, String> {
    if seed.is_empty() || seed.len() > 64 || !seed.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("--seed needs 1 to 64 hexadecimal digits".into());
    }
    Ok(seed.to_ascii_lowercase())
}

/// `RUSTFLAGS` of a shipping build, after what the environment already has: source paths
/// remapped (no user or folder names in panic locations), Control Flow Guard and no PDB
/// reference on Windows.
pub fn shipping_rustflags(
    existing: Option<&str>,
    package_dir: &Path,
    framework: Option<&Path>,
    os: &str,
) -> String {
    let mut flags: Vec<String> = existing
        .map(|e| e.split_whitespace().map(str::to_string).collect())
        .unwrap_or_default();
    let mut remap = |from: Option<PathBuf>, to: &str| {
        if let Some(from) = from.filter(|p| !p.as_os_str().is_empty()) {
            let from = from
                .to_string_lossy()
                .trim_start_matches(r"\\?\")
                .to_string();
            if !from.contains(char::is_whitespace) {
                flags.push(format!("--remap-path-prefix={from}={to}"));
            }
        }
    };
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    remap(
        std::env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".cargo"))),
        "cargo",
    );
    remap(
        std::env::var_os("RUSTUP_HOME")
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(".rustup"))),
        "rustup",
    );
    remap(framework.map(Path::to_path_buf), "fr");
    // Later entries win: the package's own folder last.
    remap(
        std::fs::canonicalize(package_dir)
            .ok()
            .or_else(|| Some(package_dir.to_path_buf())),
        "src",
    );
    if os == "windows" {
        flags.extend([
            "-Ccontrol-flow-guard=yes".to_string(),
            "-Clink-arg=/DEBUG:NONE".to_string(),
        ]);
    }
    flags.join(" ")
}

/// Runs the `[build] post_link` commands on `binary` (`{binary}` is replaced by its path), in
/// order; the first that fails stops the bundle.
pub fn post_link(commands: &[String], binary: &Path, dir: &Path) -> Result<(), String> {
    for command in commands {
        let line = command.replace("{binary}", &format!("\"{}\"", binary.display()));
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.arg("/C").arg(&line);
            c
        } else {
            let mut c = Command::new("sh");
            c.arg("-c").arg(&line);
            c
        };
        let status = cmd
            .current_dir(dir)
            .status()
            .map_err(|e| format!("[build] post_link: cannot run `{line}`: {e}"))?;
        if !status.success() {
            return Err(format!(
                "[build] post_link: `{line}` failed ({status}); nothing was bundled"
            ));
        }
    }
    Ok(())
}

/// What a bundle was built with, next to the bundles (`<name>.build.json`): to rebuild the same
/// binary later (the seed) and to know what went in.
pub struct Record<'a> {
    pub name: &'a str,
    pub version: &'a str,
    pub target: &'a str,
    pub profile: &'a str,
    pub shipping: bool,
    pub seed: Option<&'a str>,
    pub features: Option<&'a str>,
    pub formats: &'a [String],
}

pub fn write_record(out_dir: &Path, record: &Record) -> Result<PathBuf, String> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let value = serde_json::json!({
        "name": record.name,
        "version": record.version,
        "ferritron": env!("CARGO_PKG_VERSION"),
        "target": record.target,
        "profile": record.profile,
        "shipping": record.shipping,
        "seed": record.seed,
        "features": record.features,
        "formats": record.formats,
        "built_unix": seconds,
    });
    std::fs::create_dir_all(out_dir)
        .map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;
    let path = out_dir.join(format!("{}.build.json", record.name));
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&value).unwrap_or_default(),
    )
    .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(path)
}

/// `cargo ferritron sync <package>`: writes the formats of `[build]` into the `ferritron`
/// dependency of the package's Cargo.toml (`default-features = false`, `features = [...]`), so
/// that a plain `cargo build` / `cargo test` builds the same formats. Other features stay.
pub fn sync(package_dir: &Path) -> Result<String, String> {
    let project = ferritron_manifest::locate(package_dir)?;
    let text = std::fs::read_to_string(&project)
        .map_err(|e| format!("cannot read {}: {e}", project.display()))?;
    let build = ferritron_manifest::build_settings(&text)
        .map_err(|e| format!("{}: {e}", project.display()))?;
    let formats = build.formats_or_default();
    let mut needed = needed_by_project(&text);
    for f in needed_by_sources(&package_dir.join("src")) {
        if !needed.contains(&f) {
            needed.push(f);
        }
    }
    let cargo_toml = package_dir.join("Cargo.toml");
    let cargo = std::fs::read_to_string(&cargo_toml)
        .map_err(|e| format!("cannot read {}: {e}", cargo_toml.display()))?;
    let updated = sync_text(&cargo, &formats, &needed)?;
    if updated != cargo {
        std::fs::write(&cargo_toml, &updated)
            .map_err(|e| format!("cannot write {}: {e}", cargo_toml.display()))?;
    }
    Ok(formats.join(", "))
}

/// The default features of the `ferritron` crate (2.1). `sync` writes `default-features = false`,
/// so a dependency that had the defaults on keeps them as listed features.
pub const DEFAULT_FEATURES: &[&str] = &[
    "dsp",
    "mcp",
    "directlink",
    "megalink",
    "share",
    "isolation",
    "hot-reload",
];

/// Features of the `ferritron` crate the project file needs: `[mcp]`, process isolation
/// (`[isolation] mode = "process"`), editors in their own process (`[view] process = true`), `[ara]`.
pub fn needed_by_project(project: &str) -> Vec<String> {
    let Ok(table) = project.parse::<toml::Table>() else {
        return Vec::new();
    };
    let section = |name: &str| table.get(name).and_then(|v| v.as_table());
    let mut needed = Vec::new();
    if table.contains_key("mcp") {
        needed.push("mcp".to_string());
    }
    let isolated = section("isolation")
        .and_then(|t| t.get("mode"))
        .and_then(|v| v.as_str())
        == Some("process");
    let view_process = section("view")
        .and_then(|t| t.get("process"))
        .and_then(|v| v.as_bool())
        == Some(true);
    if isolated || view_process {
        needed.push("isolation".to_string());
    }
    if table.contains_key("ara") {
        needed.push("ara".to_string());
    }
    needed
}

/// Features the plugin's sources use by name: `ferritron::directlink`, `ferritron::megalink` and `ferritron::share`.
pub fn needed_by_sources(src: &Path) -> Vec<String> {
    let mut text = String::new();
    let mut stack = vec![src.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                text.push_str(&std::fs::read_to_string(&path).unwrap_or_default());
            }
        }
    }
    let uses = |module: &str| {
        text.contains(&format!("{module}::"))
            || text.contains(&format!("ferritron::{{{module}"))
            || text.contains(&format!(" {module},"))
    };
    ["directlink", "megalink", "share"]
        .into_iter()
        .filter(|m| uses(m))
        .map(str::to_string)
        .collect()
}

/// The Cargo.toml text with the `ferritron = { ... }` line of `[dependencies]` set to `formats`,
/// with the features in `needed` turned on.
pub fn sync_text(cargo: &str, formats: &[String], needed: &[String]) -> Result<String, String> {
    let mut out = String::with_capacity(cargo.len() + 64);
    let mut section = String::new();
    let mut done = false;
    for line in cargo.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed.to_string();
        }
        let is_dep = section == "[dependencies]"
            && (trimmed.starts_with("ferritron =")
                || trimmed.starts_with("ferritron.workspace")
                || trimmed.starts_with("ferritron="));
        if !is_dep || done {
            out.push_str(line);
            continue;
        }
        let ending = if line.ends_with("\r\n") {
            "\r\n"
        } else if line.ends_with('\n') {
            "\n"
        } else {
            ""
        };
        let value = trimmed
            .split_once('=')
            .map(|(_, v)| v.trim())
            .unwrap_or_default();
        let table: toml::Table = format!("d = {value}").parse().map_err(|e| {
            format!("Cargo.toml: cannot read the ferritron dependency ({e}); write it on one line")
        })?;
        let dep = table
            .get("d")
            .ok_or("Cargo.toml: no ferritron dependency")?;
        let mut fields: Vec<(String, String)> = Vec::new();
        let mut features: Vec<String> = Vec::new();
        // The default features (`dsp`) were on unless the line turned them off: kept as a feature.
        let mut defaults_on = true;
        match dep {
            toml::Value::Table(t) => {
                for (k, v) in t {
                    match k.as_str() {
                        "features" => {
                            features = v
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|f| f.as_str().map(str::to_string))
                                .collect()
                        }
                        "default-features" | "default_features" => {
                            defaults_on = v.as_bool() != Some(false)
                        }
                        _ => fields.push((k.clone(), v.to_string())),
                    }
                }
            }
            toml::Value::String(version) => fields.push(("version".into(), format!("{version:?}"))),
            toml::Value::Boolean(true) if trimmed.starts_with("ferritron.workspace") => {
                fields.push(("workspace".into(), "true".into()))
            }
            _ => return Err("Cargo.toml: the ferritron dependency is not a table".into()),
        }
        // Keep the non-format features (dsp, fng, web, shipping, ...), then the formats.
        features.retain(|f| !ferritron_manifest::BUILD_FORMATS.contains(&f.as_str()));
        // The defaults were on unless the line turned them off: they stay, as listed features.
        if defaults_on {
            for (i, f) in DEFAULT_FEATURES.iter().enumerate() {
                if !features.iter().any(|g| g == f) {
                    features.insert(i.min(features.len()), f.to_string());
                }
            }
        }
        // What the project file and the sources need (2.1: parts of the core are features).
        for f in needed {
            if !features.contains(f) {
                features.push(f.clone());
            }
        }
        for f in formats {
            if !features.contains(f) {
                features.push(f.clone());
            }
        }
        let mut parts: Vec<String> = fields.iter().map(|(k, v)| format!("{k} = {v}")).collect();
        parts.push("default-features = false".into());
        parts.push(format!(
            "features = [{}]",
            features
                .iter()
                .map(|f| format!("{f:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        out.push_str(&format!("ferritron = {{ {} }}{ending}", parts.join(", ")));
        done = true;
    }
    if !done {
        return Err("Cargo.toml has no `ferritron = ...` line under [dependencies]".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn sync_writes_the_formats_and_keeps_other_features() {
        let cargo = "[package]\nname = \"x\"\n\n[dependencies]\nferritron = { path = \"../f\", version = \"2.0.0\", features = [\"web\", \"vst3\", \"standalone\"] }\nother = \"1\"\n";
        let out = super::sync_text(cargo, &["vst3".into(), "clap".into()], &[]).unwrap();
        // The default features were on: all of them stay (2.1: dsp and the core's parts).
        let defaults = "\"dsp\", \"mcp\", \"directlink\", \"megalink\", \"share\", \"isolation\", \"hot-reload\"";
        assert!(
            out.contains(&format!("ferritron = {{ path = \"../f\", version = \"2.0.0\", default-features = false, features = [{defaults}, \"web\", \"vst3\", \"clap\"] }}\n")),
            "{out}"
        );
        assert!(out.contains("other = \"1\""));
        let off = super::sync_text("[dependencies]\nferritron = { path = \"../f\", default-features = false, features = [\"vst3\"] }\n", &["clap".into()], &[]).unwrap();
        assert_eq!(
            off,
            "[dependencies]\nferritron = { path = \"../f\", default-features = false, features = [\"clap\"] }\n",
            "off stays off"
        );
        let ws = super::sync_text(
            "[dependencies]\nferritron.workspace = true\n",
            &["lv2".into()],
            &[],
        )
        .unwrap();
        assert_eq!(
            ws,
            format!(
                "[dependencies]\nferritron = {{ workspace = true, default-features = false, features = [{defaults}, \"lv2\"] }}\n"
            )
        );
        assert!(super::sync_text("[dependencies]\nserde = \"1\"\n", &[], &[]).is_err());
    }

    /// 2.1: a plugin synced with 2.0 (defaults off) gets back the parts its project file needs.
    #[test]
    fn sync_turns_on_what_the_project_needs() {
        let synced = "[dependencies]\nferritron = { path = \"../f\", default-features = false, features = [\"dsp\", \"vst3\"] }\n";
        let project = "[plugin]\nid = \"x\"\n[mcp]\n[isolation]\nmode = \"process\"\n";
        let needed = super::needed_by_project(project);
        assert_eq!(needed, ["mcp", "isolation"]);
        let out = super::sync_text(synced, &["vst3".into()], &needed).unwrap();
        assert_eq!(
            out,
            "[dependencies]\nferritron = { path = \"../f\", default-features = false, features = [\"dsp\", \"mcp\", \"isolation\", \"vst3\"] }\n"
        );
        assert_eq!(
            super::needed_by_project("[view]\nprocess = true\n[ara]\n"),
            ["isolation", "ara"]
        );
        assert!(
            super::needed_by_project(
                "[isolation]\nmode = \"guarded\"\n[view]\nbackend = \"web\"\n"
            )
            .is_empty()
        );
    }

    #[test]
    fn sync_finds_modules_used_by_the_sources() {
        let dir = std::env::temp_dir().join(format!("ferritron-sync-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("nested")).unwrap();
        std::fs::write(
            dir.join("lib.rs"),
            "use ferritron::directlink::{DirectLink, Port};\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("nested/ir.rs"),
            "let ir = ferritron::share::cached(\"k\", || 1);\n",
        )
        .unwrap();
        assert_eq!(super::needed_by_sources(&dir), ["directlink", "share"]);
        std::fs::write(dir.join("nested/ir.rs"), "// nothing shared here\n").unwrap();
        assert_eq!(super::needed_by_sources(&dir), ["directlink"]);
        std::fs::write(
            dir.join("nested/rec.rs"),
            "use ferritron::megalink::{MegaLink, as_bytes};\n",
        )
        .unwrap();
        assert_eq!(super::needed_by_sources(&dir), ["directlink", "megalink"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn features_follow_the_target() {
        let mut skipped = Vec::new();
        let f = super::features(
            Some("ferritron/aax"),
            Some(&["vst3".into(), "au".into()]),
            "windows",
            true,
            &mut skipped,
        );
        assert_eq!(
            f.as_deref(),
            Some("ferritron/aax,ferritron/vst3,ferritron/shipping")
        );
        assert_eq!(skipped, ["au"]);
        assert_eq!(
            super::features(None, None, "windows", false, &mut Vec::new()),
            None
        );
    }

    #[test]
    fn seeds_are_hex_and_differ() {
        let (a, b) = (super::new_seed(), super::new_seed());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
        assert!(
            super::check_seed("00ff").is_ok()
                && super::check_seed("xyz").is_err()
                && super::check_seed("").is_err()
        );
    }

    #[test]
    fn shipping_flags_remap_and_harden() {
        let flags = super::shipping_rustflags(
            Some("-Ctarget-cpu=x86-64-v2"),
            std::path::Path::new("."),
            None,
            "windows",
        );
        assert!(flags.starts_with("-Ctarget-cpu=x86-64-v2 "));
        assert!(flags.contains("=src") && flags.contains("-Ccontrol-flow-guard=yes"));
    }
}

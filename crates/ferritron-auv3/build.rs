//! Compiles the extension's principal class (Objective-C) for macOS and iOS.
//! Its name is unique to this build, so two Ferritron AUv3s loaded into one
//! host process never share a class; `cargo ferritron bundle` reads it back
//! from the binary's exports for the extension's Info.plist.

/// What the class name is made from. A universal macOS build compiles this crate once per
/// architecture, but the bundle's Info.plist names one class: so it is the target folder
/// (`OUT_DIR` up to the target triple), the profile and this copy of the crate, the same for
/// both. Without `--target` there is only one build, and `OUT_DIR` itself says which.
fn build_identity() -> String {
    // Cargo sets all of these. An empty one would give different builds the same class.
    let var = |name: &str| std::env::var(name).unwrap_or_else(|e| panic!("{name}: {e}"));
    let (out_dir, target) = (var("OUT_DIR"), var("TARGET"));
    let parts: Vec<&str> = out_dir.split(['/', '\\']).collect();
    match parts.iter().rposition(|part| *part == target) {
        Some(at) => [
            parts[..at].join("/"),
            var("PROFILE"),
            var("CARGO_MANIFEST_DIR"),
            var("CARGO_PKG_VERSION"),
        ]
        .join("|"),
        None => out_dir,
    }
}

fn main() {
    println!("cargo::rerun-if-changed=objc/auv3.m");
    println!("cargo::rerun-if-env-changed=FERRITRON_SKIP_NATIVE");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os != "macos" && os != "ios" {
        return;
    }
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in build_identity().bytes() {
        hash = (hash ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    let class = format!("FerritronAUv3_{hash:016x}");
    // Also needed when native compilation is skipped for type-checking.
    println!("cargo::rustc-env=FERRITRON_AUV3_CLASS={class}");
    for framework in ["AudioToolbox", "CoreAudioKit", "Foundation", "AVFAudio"] {
        println!("cargo::rustc-link-lib=framework={framework}");
    }
    println!(
        "cargo::rustc-link-lib=framework={}",
        if os == "macos" { "AppKit" } else { "UIKit" }
    );
    // `cargo check` from another OS has no Objective-C toolchain.
    if std::env::var_os("FERRITRON_SKIP_NATIVE").is_some() {
        return;
    }
    cc::Build::new()
        .file("objc/auv3.m")
        .flag("-fobjc-arc")
        .flag("-fapplication-extension")
        .define("FERRITRON_AUV3_CLASS", class.as_str())
        .compile("ferritron_auv3");
}

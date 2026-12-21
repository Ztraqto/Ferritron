//! Compiles `c/helpers.c` and `c/megalink.c` twice, as C11 and as C++17: the shims are written in
//! both, and the shared headers must mean the same thing in each. Needs no plugin SDK.

fn main() {
    ferritron_build::rerun_if_changed([
        "c/helpers.c",
        "c/helpers.cpp",
        "c/megalink.c",
        "c/megalink.cpp",
    ]);
    let include = ferritron_build::abi_include();
    println!("cargo::rerun-if-changed={}", include.display());
    cc::Build::new()
        .std("c11")
        .include(&include)
        .file("c/helpers.c")
        .file("c/megalink.c")
        .compile("ferritron_shim_helpers_c");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include(&include)
        .file("c/helpers.cpp")
        .file("c/megalink.cpp")
        .compile("ferritron_shim_helpers_cpp");
}

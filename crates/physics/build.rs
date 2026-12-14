//! Compiles the Jolt physics library and our C++ shim into the crate (natively, and for wasm against wasi-sdk headers).
use std::path::{Path, PathBuf};

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "cpp") {
            out.push(p);
        }
    }
}

fn main() {
    let jolt = Path::new("../../third_party/JoltPhysics");
    let mut files = Vec::new();
    collect(&jolt.join("Jolt"), &mut files);
    files.retain(|p| {
        let s = p.to_string_lossy();
        !s.contains("/ObjectStream/") || s.ends_with("SerializableObject.cpp")
    });
    files.sort();
    files.push("cpp/shim.cpp".into());

    let wasm = std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|a| a == "wasm32");
    let mut b = cc::Build::new();
    if wasm {
        let sdk = PathBuf::from(std::env::var("WASI_SDK").expect("WASI_SDK must point at the wasi-sdk (tools/wasi_sdk.sh)"));
        let root = sdk.join("share/wasi-sysroot");
        let triple = "wasm32-wasip1-threads";
        b.compiler(sdk.join("bin/clang++"))
            .archiver(sdk.join("bin/llvm-ar"))
            .flag(format!("--target={triple}"))
            .flag(format!("--sysroot={}", root.display()))
            .flag("-isystem")
            .flag(root.join(format!("include/{triple}/c++/v1")).to_str().unwrap())
            .flag("-isystem")
            .flag(root.join("include/c++/v1").to_str().unwrap())
            .flag("-matomics")
            .flag("-mbulk-memory")
            .flag("-mmutable-globals")
            .flag("-pthread")
            .cpp_link_stdlib(None)
            .define("JPH_PLATFORM_WASM", None);
        println!("cargo:rustc-link-search=native={}", root.join(format!("lib/{triple}")).display());
        for l in ["c++", "c++abi", "c"] {
            println!("cargo:rustc-link-lib=static={l}");
        }
        println!("cargo:rerun-if-env-changed=WASI_SDK");
    }
    b.cpp(true)
        .std("c++17")
        .include(jolt)
        .define("JPH_OBJECT_LAYER_BITS", "16")
        .warnings(false)
        .files(&files);
    if !b.get_compiler().is_like_msvc() {
        b.flag("-fno-exceptions").flag("-fno-rtti").flag("-ffp-contract=off");
    }
    if std::env::var_os("CARGO_FEATURE_DETERMINISTIC").is_some() {
        b.define("JPH_CROSS_PLATFORM_DETERMINISTIC", None);
    }
    b.compile("jolt_shim");

    println!("cargo:rerun-if-changed=cpp");
    println!("cargo:rerun-if-changed=../../third_party/JoltPhysics/Jolt");
}

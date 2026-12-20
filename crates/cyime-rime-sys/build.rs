use std::path::{Path, PathBuf};

const NATIVE_SOURCES: &[&str] = &[
    "json.cc",
    "spelling.cc",
    "calculus.cc",
    "algebra.cc",
    "algebra_by_part.cc",
    "full_pinyin_aux.cc",
    "full_pinyin_tail.cc",
    "sentence_score.cc",
    "cyime_native.cc",
];

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    for sub in ["include", "src", "rime"] {
        let candidate = dir.join(sub).join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let native_dir = manifest_dir.join("../../native/cyime-native");
    let src_dir = native_dir.join("src");
    let include_dir = native_dir.join("include");

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", include_dir.display());
    println!("cargo:rerun-if-changed={}", src_dir.display());

    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++20")
        .include(&include_dir)
        .include(&src_dir);
    for source in NATIVE_SOURCES {
        let path = src_dir.join(source);
        println!("cargo:rerun-if-changed={}", path.display());
        build.file(path);
    }
    build.compile("cyime_native");

    println!("cargo:rustc-check-cfg=cfg(cyime_librime)");

    let feature_enabled = std::env::var_os("CARGO_FEATURE_LIBRIME").is_some();
    println!("cargo:rerun-if-env-changed=CYIME_LIBRIME_DIR");
    let librime_dir = std::env::var_os("CYIME_LIBRIME_DIR").map(PathBuf::from);

    if let (true, Some(librime_dir)) = (feature_enabled, librime_dir) {
        let wrapper_dir = native_dir.join("librime");
        let wrapper = wrapper_dir.join("librime_ffi.cc");
        let header = find_file(&librime_dir, "rime_api.h").unwrap_or_else(|| {
            panic!(
                "CYIME_LIBRIME_DIR={} does not contain rime_api.h (looked in ., include/, src/); \
                 build librime with scripts/build-librime.sh or unset the librime feature",
                librime_dir.display()
            )
        });
        let rime_include = header.parent().expect("rime_api.h parent").to_path_buf();
        println!("cargo:rerun-if-changed={}", wrapper.display());

        let mut ffi = cc::Build::new();
        ffi.cpp(true)
            .std("c++20")
            .include(&rime_include)
            .include(&wrapper_dir)
            .file(&wrapper);
        ffi.compile("cyime_rime_ffi");

        let lib_dir = ["lib", "lib64", "build"]
            .iter()
            .map(|sub| librime_dir.join(sub))
            .find(|dir| dir.is_dir())
            .unwrap_or_else(|| {
                panic!(
                    "CYIME_LIBRIME_DIR={} has no lib/ directory; run scripts/build-librime.sh",
                    librime_dir.display()
                )
            });
        println!("cargo:rustc-link-search=native={}", lib_dir.display());
        println!("cargo:rustc-link-lib=rime");
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
            println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib_dir.display());
        }
        println!("cargo:rustc-cfg=cyime_librime");
    }
}

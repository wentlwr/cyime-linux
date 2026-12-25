fn main() {
    println!("cargo:rerun-if-env-changed=CYIME_SHERPA_LIB_DIR");
    println!("cargo:rerun-if-changed=build.rs");

    if std::env::var_os("CARGO_FEATURE_SHERPA").is_none() {
        return;
    }

    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let default_dir = manifest.join("../../third_party/sherpa-onnx/lib");
    let dir = match std::env::var_os("CYIME_SHERPA_LIB_DIR") {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => default_dir,
    };
    if !dir.is_dir() {
        panic!(
            "sherpa library directory {} is not a directory",
            dir.display()
        );
    }
    let lib = dir.join("libsherpa-onnx-c-api.so");
    if !lib.exists() {
        panic!("libsherpa-onnx-c-api.so not found in {}", dir.display());
    }
    let dir = std::fs::canonicalize(&dir).unwrap_or(dir);

    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=dylib=sherpa-onnx-c-api");
    println!("cargo:rerun-if-env-changed=CYIME_PACKAGED");
    // Installed layout: /usr/bin/cyime -> /usr/lib/cyime/libsherpa-onnx-c-api.so
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../lib/cyime");
    if std::env::var_os("CYIME_PACKAGED").is_none() {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", dir.display());
    }
}

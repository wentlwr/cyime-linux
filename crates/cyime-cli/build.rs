fn main() {
    println!("cargo:rerun-if-env-changed=CYIME_SHERPA_LIB_DIR");
    if std::env::var_os("CARGO_FEATURE_SHERPA").is_none() {
        return;
    }
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let dir = match std::env::var_os("CYIME_SHERPA_LIB_DIR") {
        Some(v) if !v.is_empty() => std::path::PathBuf::from(v),
        _ => manifest.join("../../third_party/sherpa-onnx/lib"),
    };
    let dir = std::fs::canonicalize(&dir).unwrap_or(dir);
    println!("cargo:rerun-if-env-changed=CYIME_PACKAGED");
    // Installed layout: /usr/bin/cyime -> /usr/lib/cyime/libsherpa-onnx-c-api.so
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN/../lib/cyime");
    if std::env::var_os("CYIME_PACKAGED").is_none() {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", dir.display());
    }
}

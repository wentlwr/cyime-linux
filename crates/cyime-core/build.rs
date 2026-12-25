fn main() {
    println!("cargo:rerun-if-changed=src/traditional.c");
    cc::Build::new()
        .file("src/traditional.c")
        .compile("cyime_icu");
    println!("cargo:rustc-link-lib=icui18n");
}

fn main() {
    println!("cargo:rerun-if-changed=src/archive.c");
    cc::Build::new().file("src/archive.c").compile("cyime_zip");
    println!("cargo:rustc-link-lib=zip");
}

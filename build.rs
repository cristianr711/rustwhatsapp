fn main() {
    // Enlace a libasound.so.2 del sistema (ver .cargo/config.toml).
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-link-search=native={dir}/sistema/lib");
    println!("cargo:rerun-if-changed=build.rs");
}

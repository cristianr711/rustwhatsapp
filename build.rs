fn main() {
    // Solo en Linux: enlace a libasound.so.2 del sistema (ver .cargo/config.toml y la carpeta
    // `sistema/`), para compilar el audio sin tener instalado libasound2-dev.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-search=native={dir}/sistema/lib");
    }
    println!("cargo:rerun-if-changed=build.rs");
}

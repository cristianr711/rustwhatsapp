fn main() {
    // Solo en Linux: enlace a libasound.so.2 del sistema (ver .cargo/config.toml y la carpeta
    // `sistema/`), para compilar el audio sin tener instalado libasound2-dev.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-search=native={dir}/sistema/lib");
    }
    // En Windows: icono incrustado en el .exe (el que muestra el Explorador y la barra de tareas).
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/whatsapp.ico");
        res.set("ProductName", "WhatsApp Rust");
        res.set("FileDescription", "WhatsApp Rust · By Cris");
        if let Err(e) = res.compile() {
            println!("cargo:warning=no se pudo incrustar el icono de Windows: {e}");
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/whatsapp.ico");
}

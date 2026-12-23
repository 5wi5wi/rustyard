fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/rustyard.ico");
    println!("cargo:rerun-if-changed=assets/rustyard.manifest");
    // EXTERNAL: Windows takes a program's icon, version details and manifest from inside the .exe.
    #[cfg(windows)]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/rustyard.ico")
            .set_manifest_file("assets/rustyard.manifest")
            .set("ProductName", "Rustyard")
            .set("FileDescription", "Rustyard");
        if let Err(e) = res.compile() {
            println!("cargo:warning=building without an icon: {e}");
        }
    }
}

fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations("ui/i18n")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", config).expect("slint compile");
    // Cargo 在本机对目录级 rerun-if-changed 不稳定：显式监听实际源文件。
    println!("cargo:rerun-if-changed=ui/app.slint");
    println!("cargo:rerun-if-changed=ui/emoji-data.json");
    println!("cargo:rerun-if-changed=ui/icons");
    println!("cargo:rerun-if-changed=ui/i18n");
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-changed=ui/assets/icon.ico");
    println!("cargo:rerun-if-changed=ui/assets/app.manifest");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("ui/assets/icon.ico");
        res.set_manifest(include_str!("ui/assets/app.manifest"));
        res.set("ProductName", "Arpeggio");
        res.set("FileDescription", "Arpeggio clipboard manager");
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.set("FileVersion", env!("CARGO_PKG_VERSION"));
        res.set("CompanyName", "Crequency");
        res.set("LegalCopyright", "Apache-2.0");
        if let Err(e) = res.compile() {
            println!("cargo:warning=failed to embed Windows icon resource: {e}");
        }
    }
}

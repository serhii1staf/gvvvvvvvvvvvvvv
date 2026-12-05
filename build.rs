// Вшивает в AutoClicker.exe иконку, манифест (DPI, стили контролов) и сведения о файле.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let version = env!("CARGO_PKG_VERSION");
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/icon.ico")
                .set_manifest_file("assets/app.manifest")
                .set("ProductName", "Автокликер")
                .set("FileDescription", "Автокликер")
                .set("OriginalFilename", "AutoClicker.exe")
                .set("InternalName", "AutoClicker")
                .set("ProductVersion", version)
                .set("FileVersion", version)
                .set("LegalCopyright", "MIT License");
            res.compile().expect("Не удалось вшить ресурсы в exe");
        }
    }
}

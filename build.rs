// Вшивает в AutoClicker.exe иконку и сведения о файле (Свойства -> Подробно).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(windows)]
    {
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
            let version = env!("CARGO_PKG_VERSION");
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/icon.ico")
                .set("ProductName", "Автокликер")
                .set("FileDescription", "Автокликер на Rust + Win32")
                .set("OriginalFilename", "AutoClicker.exe")
                .set("InternalName", "AutoClicker")
                .set("ProductVersion", version)
                .set("FileVersion", version)
                .set("LegalCopyright", "MIT License");
            if let Err(e) = res.compile() {
                println!("cargo:warning=Не удалось вшить иконку: {e}");
            }
        }
    }
}

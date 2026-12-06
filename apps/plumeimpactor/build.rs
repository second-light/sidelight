use std::io;
use winresource::WindowsResource;

fn main() -> io::Result<()> {
    // The translations (`i18n!` in main.rs) and the icon are outside this folder, so Cargo wouldn't otherwise rebuild
    // the app when only they change.
    println!("cargo:rerun-if-changed=../../locales");
    println!("cargo:rerun-if-changed=../../package/windows/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_FAMILY").unwrap() == "windows" {
        let mut res = WindowsResource::new();
        match std::env::var("CARGO_CFG_TARGET_ENV").unwrap().as_str() {
            "gnu" => {
                res.set_ar_path("x86_64-w64-mingw32-ar")
                    .set_windres_path("x86_64-w64-mingw32-windres");
            }
            "msvc" => {}
            _ => panic!("unsupported env"),
        };
        res.set_icon("../../package/windows/icon.ico");
        // Shown in Task Manager and the file's properties; otherwise the crate's name.
        res.set("ProductName", "Sidelight");
        res.set("FileDescription", "Sidelight");
        res.compile()?;
    }
    Ok(())
}

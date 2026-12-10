//! Rebuilds the app when its translations or icon change (both live outside this folder), and gives the Windows
//! program its icon and its name in Task Manager and the file's properties.
use winresource::WindowsResource;

const ICON: &str = "../../package/windows/icon.ico";

fn main() -> std::io::Result<()> {
    for watched in ["../../locales", ICON, "build.rs"] {
        println!("cargo:rerun-if-changed={watched}");
    }
    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() != Ok("windows") {
        return Ok(());
    }
    let mut resources = WindowsResource::new();
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        // MinGW's own tools, by their full names.
        Ok("gnu") => {
            resources
                .set_ar_path("x86_64-w64-mingw32-ar")
                .set_windres_path("x86_64-w64-mingw32-windres");
        }
        Ok("msvc") => {}
        other => panic!("no resource compiler for the {other:?} toolchain"),
    }
    resources.set_icon(ICON);
    for field in ["ProductName", "FileDescription"] {
        resources.set(field, "Sidelight");
    }
    resources.compile()
}

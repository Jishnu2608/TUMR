//! The logo and a readable name for Windows (Task Manager, Explorer, the administrator prompt).

fn main() {
    let icon = "../../apps/desktop/icons/icon.ico";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let mut r = tauri_winres::WindowsResource::new();
    r.set_icon(icon)
        .set("FileDescription", "TUMR administrator helper")
        .set("ProductName", "Toolchain Universal Mobile Runtime");
    r.compile().expect("the program's icon and name");
}

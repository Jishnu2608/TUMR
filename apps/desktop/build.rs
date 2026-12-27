fn main() {
    // without this line a new icon stays out of the program until something else changes
    println!("cargo:rerun-if-changed=icons/icon.ico");
    tauri_build::build();
}

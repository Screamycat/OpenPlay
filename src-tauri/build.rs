fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "android" {
        tauri_build::build();
    }
}

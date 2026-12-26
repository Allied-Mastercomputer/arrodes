//! Gives the Windows program its icon, which the taskbar, the file explorer and every window show.

fn main() {
    println!("cargo::rerun-if-changed=assets");
    if std::env::var_os("CARGO_CFG_TARGET_OS").is_some_and(|system| system == "windows") {
        if let Err(error) = embed_resource::compile("assets/arrodes.rc", embed_resource::NONE).manifest_optional() {
            println!("cargo::error=the icon: {error}");
        }
    }
}

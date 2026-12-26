//! Gives the Windows program its icon, its name and its version, which the taskbar, the task manager and the file explorer
//! show.

use std::path::Path;

fn main() {
    println!("cargo::rerun-if-changed=assets");
    if std::env::var_os("CARGO_CFG_TARGET_OS").is_none_or(|system| system != "windows") {
        return;
    }
    let of = |name| std::env::var(name).unwrap_or_default();
    let version = of("CARGO_PKG_VERSION");
    let numbers = version.split('.').chain(["0"]).collect::<Vec<_>>().join(",");
    let icon = format!("{}/assets/arrodes.ico", of("CARGO_MANIFEST_DIR")).replace('\\', "/");
    // icon number 1: the interface looks for its icon there
    let about = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILETYPE 0x1
{{
  BLOCK "StringFileInfo"
  {{
    BLOCK "040904b0"
    {{
      VALUE "CompanyName", "Allied-Mastercomputer"
      VALUE "FileDescription", "Arrodes"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "arrodes"
      VALUE "OriginalFilename", "arrodes.exe"
      VALUE "ProductName", "Arrodes"
      VALUE "ProductVersion", "{version}"
    }}
  }}
  BLOCK "VarFileInfo"
  {{
    VALUE "Translation", 0x409, 1200
  }}
}}
"#
    );
    let file = Path::new(&of("OUT_DIR")).join("arrodes.rc");
    let made = std::fs::write(&file, about).map_err(|error| error.to_string()).and_then(|()| {
        let made = embed_resource::compile(&file, embed_resource::NONE).manifest_optional();
        made.map_err(|error| error.to_string())
    });
    if let Err(error) = made {
        println!("cargo::error=the icon and the version: {error}");
    }
}

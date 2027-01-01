//! Gives the Windows program its icon, its name and its version, which the taskbar, the task manager and the file explorer
//! show.

use std::path::{Path, PathBuf};

#[path = "../arrodes-common/build/draw.rs"]
mod draw;

use draw::{draw, ICON_SIZES, LARGE_FROM};

const LOGO: &str = "../arrodes-common/assets/logo";

/// The logo at this size, from the drawing that is meant for it.
fn logo(side: u32) -> Result<Vec<u8>, String> {
    let name = if side < LARGE_FROM { "logo-small.svg" } else { "logo.svg" };
    let drawing = std::fs::read_to_string(Path::new(LOGO).join(name)).map_err(|error| error.to_string())?;
    draw(&drawing, side)
}

/// The icon of the program: a list of pictures, each as the system has known them longest, a bitmap with a mask behind it.
fn icon() -> Result<Vec<u8>, String> {
    let pictures = ICON_SIZES.map(|side| logo(side).map(|pixels| (side, bitmap(side, &pixels))));
    let pictures = pictures.into_iter().collect::<Result<Vec<_>, _>>()?;
    let count = u16::try_from(pictures.len()).unwrap_or_default();
    let mut file: Vec<u8> = [0_u16, 1, count].iter().flat_map(|number| number.to_le_bytes()).collect();
    let mut place = u32::from(count) * 16 + 6;
    for (side, bytes) in &pictures {
        let length = u32::try_from(bytes.len()).unwrap_or_default();
        // 256 is written as 0
        let side = u8::try_from(*side).unwrap_or(0);
        file.extend([side, side, 0, 0, 1, 0, 32, 0]);
        file.extend(length.to_le_bytes());
        file.extend(place.to_le_bytes());
        place += length;
    }
    file.extend(pictures.into_iter().flat_map(|(_, bytes)| bytes));
    Ok(file)
}

fn bitmap(side: u32, pixels: &[u8]) -> Vec<u8> {
    let mut bytes: Vec<u8> = Vec::new();
    // the size of this head, the width, and the height of the picture with its mask
    bytes.extend([40, side, side * 2].iter().flat_map(|number| number.to_le_bytes()));
    bytes.extend([1_u16, 32].iter().flat_map(|number| number.to_le_bytes()));
    bytes.extend([0; 24]);
    // from the lowest row up, in blue, green and red
    for row in pixels.chunks_exact(side as usize * 4).rev() {
        bytes.extend(row.as_chunks::<4>().0.iter().flat_map(|[red, green, blue, cover]| [*blue, *green, *red, *cover]));
    }
    // how much a pixel covers stands beside its colour, so the mask says nothing
    let row = side.div_ceil(32) * 4;
    bytes.resize(bytes.len() + (row * side) as usize, 0);
    bytes
}

/// The icons the desktop of Linux looks for, beside the program.
fn icons_beside(out: &Path) -> Result<(), Box<dyn std::error::Error>> {
    // how deep the folder of a build script lies below `build` is not the same in every version of cargo
    let build = out.ancestors().find(|folder| folder.ends_with("build")).and_then(Path::parent);
    let folder = build.ok_or("no folder of the build")?.join("icons");
    std::fs::create_dir_all(&folder)?;
    for side in [48, 128, 256] {
        let pixels = logo(side)?;
        std::fs::write(folder.join(format!("{side}.png")), png(side, &pixels)?)?;
    }
    Ok(())
}

fn png(side: u32, pixels: &[u8]) -> Result<Vec<u8>, String> {
    let mut picture = resvg::tiny_skia::Pixmap::new(side, side).ok_or("a picture without a size")?;
    for (to, from) in picture.pixels_mut().iter_mut().zip(pixels.as_chunks::<4>().0) {
        let [red, green, blue, cover] = *from;
        *to = resvg::tiny_skia::ColorU8::from_rgba(red, green, blue, cover).premultiply();
    }
    picture.encode_png().map_err(|error| error.to_string())
}

fn main() {
    println!("cargo::rerun-if-changed=assets");
    println!("cargo::rerun-if-changed={LOGO}");
    println!("cargo::rerun-if-changed=../arrodes-common/build");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default());
    // also where it is not used: a test looks at it
    let made = icon().map_err(Into::into).and_then(|icon| Ok(std::fs::write(out.join("arrodes.ico"), icon)?));
    if let Err(error) = made.and_then(|()| icons_beside(&out)) {
        println!("cargo::error=the pictures of the logo: {error}");
        return;
    }
    if std::env::var_os("CARGO_CFG_TARGET_OS").is_none_or(|system| system != "windows") {
        return;
    }
    let of = |name| std::env::var(name).unwrap_or_default();
    let version = of("CARGO_PKG_VERSION");
    let numbers = version.split('.').chain(["0"]).collect::<Vec<_>>().join(",");
    let icon = format!("{}/arrodes.ico", of("OUT_DIR")).replace('\\', "/");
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
    let file = out.join("arrodes.rc");
    let made = std::fs::write(&file, about).map_err(|error| error.to_string()).and_then(|()| {
        let made = embed_resource::compile(&file, embed_resource::NONE).manifest_optional();
        made.map_err(|error| error.to_string())
    });
    if let Err(error) = made {
        println!("cargo::error=the icon and the version: {error}");
    }
}

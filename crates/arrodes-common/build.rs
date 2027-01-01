//! Draws the pictures for the tray from the drawings of the logo.

use std::path::Path;

#[path = "build/draw.rs"]
#[allow(dead_code, reason = "the icon of the program is made elsewhere")]
mod draw;

/// As large as a tray shows it at twice the usual size.
const SIDE: u32 = 32;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=assets/logo");
    println!("cargo::rerun-if-changed=build");
    let out = std::env::var("OUT_DIR")?;
    for (name, drawing) in [("waits", "tray.svg"), ("records", "tray-recording.svg")] {
        let drawing = std::fs::read_to_string(Path::new("assets/logo").join(drawing))?;
        for (bar, ink) in [("dark", "#f9fafb"), ("light", "#0f1215")] {
            let pixels = draw::draw(&drawing.replace("currentColor", ink), SIDE)?;
            std::fs::write(Path::new(&out).join(format!("{name}-on-{bar}")), pixels)?;
        }
    }
    Ok(())
}

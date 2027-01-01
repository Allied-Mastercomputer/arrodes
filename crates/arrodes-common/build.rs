//! Draws the pictures for the tray from the drawings of the logo.

use std::path::Path;

#[path = "build/draw.rs"]
#[allow(dead_code, reason = "the icon of the program is made elsewhere")]
mod draw;

/// As large as a tray shows it at 100, 125, 150 and 200%.
const SIDES: [u32; 4] = [16, 20, 24, 32];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=assets/logo");
    println!("cargo::rerun-if-changed=build");
    let out = std::env::var("OUT_DIR")?;
    for (name, drawing) in [("waits", "tray.svg"), ("keeps", "tray-keeping.svg"), ("records", "tray-recording.svg")] {
        let drawing = std::fs::read_to_string(Path::new("assets/logo").join(drawing))?;
        for (bar, ink) in [("dark", "#f9fafb"), ("light", "#0f1215")] {
            let drawing = drawing.replace("currentColor", ink);
            // one after the other in one file, the smallest first
            let pixels: Result<Vec<Vec<u8>>, String> = SIDES.iter().map(|side| draw::draw(&drawing, *side)).collect();
            std::fs::write(Path::new(&out).join(format!("{name}-on-{bar}")), pixels?.concat())?;
        }
    }
    Ok(())
}

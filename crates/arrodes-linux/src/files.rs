//! Pictures on disk, the file manager and the bin.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrodes_common::layers;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::scene::Writer;
use arrodes_core::drawing::work::Work;
use arrodes_core::library::is_layered;
use arrodes_core::port::{Files, PortError, PortResult};

/// Reads a picture of any kind that is known, with blue first as the app keeps it.
pub fn open_picture(path: &Path) -> PortResult<Bitmap> {
    let failed = |e: &dyn std::fmt::Display| PortError::failed("picture file", e);
    let rgba = image::open(path).map_err(|e| failed(&e))?.to_rgba8();
    let (width, height) = rgba.dimensions();
    Bitmap::from_rgba(width, height, rgba.into_raw()).ok_or_else(|| failed(&"the picture is empty"))
}

pub struct Desktop {
    pub writer: Arc<dyn Writer>,
}

impl Files for Desktop {
    fn save_picture(&self, picture: &Bitmap, path: &Path) -> PortResult<()> {
        let failed = |e: &dyn std::fmt::Display| PortError::failed("picture file", e);
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| failed(&e))?;
        }
        let jpeg =
            path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("jpg") || kind.eq_ignore_ascii_case("jpeg"));
        let rgba = image::RgbaImage::from_raw(picture.width(), picture.height(), picture.rgba())
            .ok_or_else(|| failed(&"the picture is empty"))?;
        let saved = if jpeg { image::DynamicImage::ImageRgba8(rgba).to_rgb8().save(path) } else { rgba.save(path) };
        saved.map_err(|e| failed(&e))
    }

    fn save_layers(&self, work: &Work, path: &Path) -> PortResult<()> {
        layers::save(work, path, &*self.writer)
    }

    fn load_layers(&self, path: &Path) -> PortResult<Work> {
        layers::load(path)
    }

    fn load_picture(&self, path: &Path) -> PortResult<Bitmap> {
        if is_layered(path) {
            layers::finished(path)
        } else {
            open_picture(path)
        }
    }

    fn show(&self, path: &Path) -> PortResult<()> {
        let file = std::fs::File::open(path).map_err(|e| PortError::failed("open", e))?;
        pollster::block_on(async {
            ashpd::desktop::open_uri::OpenFileRequest::default().send_file(&file).await?.response()
        })
        .map_err(|e| PortError::failed("open", e))
    }

    /// The call of the file managers, which chooses the file; where none answers, its folder is opened.
    fn reveal(&self, path: &Path) -> PortResult<()> {
        let uri = gstreamer::glib::filename_to_uri(path, None).map_err(|e| PortError::failed("folder", e))?;
        let asked = zbus::blocking::Connection::session().and_then(|connection| {
            connection.call_method(
                Some("org.freedesktop.FileManager1"),
                "/org/freedesktop/FileManager1",
                Some("org.freedesktop.FileManager1"),
                "ShowItems",
                &(vec![uri.as_str()], ""),
            )
        });
        match (asked, path.parent()) {
            (Ok(_), _) | (Err(_), None) => Ok(()),
            (Err(_), Some(folder)) => self.show(folder),
        }
    }

    fn discard(&self, path: &Path) -> PortResult<()> {
        trash::delete(path).map_err(|e| PortError::failed("bin", e))
    }

    /// A drag begins with the press that the window of the interface got, so only the interface can start it.
    fn drag_out(&self, _: &[PathBuf], _: Option<&Bitmap>) -> PortResult<bool> {
        Err(PortError::Unsupported)
    }
}

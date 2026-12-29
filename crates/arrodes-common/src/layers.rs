//! The file of a drawing that can be changed again: a ZIP with the drawing as text, its pictures, and how it looks when it is
//! finished, so that it can be shown without being put together.

use std::fs::File;
use std::io::{BufReader, BufWriter, Cursor, Error, ErrorKind, Read, Write};
use std::path::Path;
use std::sync::Arc;

use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::scene::Writer;
use arrodes_core::drawing::work::Work;
use arrodes_core::library::UNFINISHED;
use arrodes_core::port::{PortError, PortResult};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, ImageFormat};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::easel::render;

const DRAWING: &str = "drawing.json";
const FINISHED: &str = "finished.png";
/// A text or a picture that claims to be larger than this is no drawing of this app.
const LARGEST: u64 = 1 << 30;

fn failed(error: impl std::fmt::Display) -> PortError {
    PortError::failed("picture file", error)
}

fn picture_name(number: usize) -> String {
    format!("pictures/{number}.png")
}

fn to_png(picture: &Bitmap) -> PortResult<Vec<u8>> {
    let mut file = Vec::new();
    let encoder = PngEncoder::new_with_quality(&mut file, CompressionType::Fast, FilterType::Adaptive);
    encoder
        .write_image(&picture.rgba(), picture.width(), picture.height(), ExtendedColorType::Rgba8)
        .map_err(failed)?;
    Ok(file)
}

fn from_png(file: &[u8]) -> PortResult<Bitmap> {
    let picture = image::load(Cursor::new(file), ImageFormat::Png).map_err(failed)?.into_rgba8();
    let (width, height) = picture.dimensions();
    let mut pixels = picture.into_raw();
    pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel.swap(0, 2));
    Bitmap::new(width, height, pixels).ok_or(PortError::EmptyArea)
}

/// Writes a drawing. The old file stays until the new one is whole: whoever saves over it must not lose both.
///
/// # Errors
/// When the folder or the disk refuses it.
pub fn save(work: &Work, path: &Path, writer: &dyn Writer) -> PortResult<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let writing = path.with_file_name(format!("{UNFINISHED}{name}"));
    path.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(failed)?;
    let written = write(work, &writing, writer).and_then(|()| std::fs::rename(&writing, path).map_err(failed));
    if written.is_err() {
        let _ = std::fs::remove_file(&writing);
    }
    written
}

fn write(work: &Work, path: &Path, writer: &dyn Writer) -> PortResult<()> {
    let (text, pictures) = work.to_layers();
    let mut file = ZipWriter::new(BufWriter::new(File::create(path).map_err(failed)?));
    // pictures are small already
    let (packed, plain) = (SimpleFileOptions::default(), CompressionMethod::Stored);
    let plain = SimpleFileOptions::default().compression_method(plain);
    file.start_file(DRAWING, packed).map_err(failed)?;
    file.write_all(text.as_bytes()).map_err(failed)?;
    file.start_file(FINISHED, plain).map_err(failed)?;
    file.write_all(&to_png(&render(work, writer))?).map_err(failed)?;
    for (number, picture) in pictures.iter().enumerate() {
        file.start_file(picture_name(number), plain).map_err(failed)?;
        file.write_all(&to_png(picture)?).map_err(failed)?;
    }
    file.finish().map_err(failed)?.flush().map_err(failed)
}

type Archive = ZipArchive<BufReader<File>>;

fn open(path: &Path) -> PortResult<Archive> {
    ZipArchive::new(BufReader::new(File::open(path).map_err(failed)?)).map_err(failed)
}

fn read(archive: &mut Archive, name: &str) -> PortResult<Vec<u8>> {
    let part = archive.by_name(name).map_err(failed)?;
    let mut bytes = Vec::new();
    let read = part.take(LARGEST + 1).read_to_end(&mut bytes).map_err(failed)?;
    if read as u64 > LARGEST {
        return Err(failed(Error::from(ErrorKind::FileTooLarge)));
    }
    Ok(bytes)
}

/// Reads a drawing with all that can be moved in it.
///
/// # Errors
/// When it is no such file, is damaged, or was made by a newer app.
pub fn load(path: &Path) -> PortResult<Work> {
    let mut archive = open(path)?;
    let text = String::from_utf8(read(&mut archive, DRAWING)?).map_err(failed)?;
    let mut pictures = Vec::new();
    while archive.index_for_name(&picture_name(pictures.len())).is_some() {
        let picture = read(&mut archive, &picture_name(pictures.len()))?;
        pictures.push(Arc::new(from_png(&picture)?));
    }
    Work::from_layers(&text, &pictures).ok_or_else(|| failed(Error::from(ErrorKind::InvalidData)))
}

/// How the drawing in a file looks when it is finished.
///
/// # Errors
/// As for [`load`].
pub fn finished(path: &Path) -> PortResult<Bitmap> {
    from_png(&read(&mut open(path)?, FINISHED)?)
}

#[cfg(test)]
mod tests {
    use arrodes_core::drawing::scene::Writing;
    use arrodes_core::library::LAYERS;

    use super::*;

    struct Mute;

    impl Writer for Mute {
        fn write(&self, _: &str, _: f64) -> Writing {
            Writing::default()
        }
    }

    #[test]
    fn a_saved_drawing_is_read_again_and_a_broken_one_is_refused() {
        let folder = std::env::temp_dir().join(format!("arrodes-layers-{}", std::process::id()));
        let path = folder.join(format!("note.{LAYERS}"));
        let mut work = Work::sheet();
        for blue in [10, 200] {
            work.add_picture(Bitmap::filled(40, 30, [blue, 20, 30, 255]));
        }
        save(&work, &path, &Mute).unwrap();
        save(&work, &path, &Mute).unwrap();
        let back = load(&path).unwrap();
        assert_eq!(back.pictures(), 2);
        assert_eq!(render(&back, &Mute), render(&work, &Mute));
        assert_eq!(finished(&path).unwrap(), render(&work, &Mute));
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "nothing half written is left");
        std::fs::write(&path, "no drawing").unwrap();
        assert!(load(&path).is_err() && finished(&path).is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}

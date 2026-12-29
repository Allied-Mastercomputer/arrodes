//! Makes a video readable again that was cut off while it was written.
//!
//! A recording is written in pieces that each stand for themselves, so everything up to the last whole piece can be watched.
//! What was begun behind it is not, and a player that comes upon it may refuse the whole file. So it is taken off.
//! The boxes are those of ISO/IEC 14496-12: a length, a name, and what is in it.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// One box of the file: its name, and where it ends.
struct Part {
    name: [u8; 4],
    end: u64,
}

/// The box that begins at a place; `None` when it is not whole.
fn part_at(file: &mut File, at: u64, length: u64) -> std::io::Result<Option<Part>> {
    let mut head = [0; 8];
    if length - at < 8 {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut head)?;
    let [a, b, c, d, name @ ..] = head;
    let (size, least) = match u32::from_be_bytes([a, b, c, d]) {
        // it goes on to the end of the file, and nobody knows whether that was its end
        0 => return Ok(None),
        1 => {
            let mut long = [0; 8];
            if length - at < 16 {
                return Ok(None);
            }
            file.read_exact(&mut long)?;
            (u64::from_be_bytes(long), 16)
        }
        size => (u64::from(size), 8),
    };
    let end = at.checked_add(size).filter(|end| size >= least && *end <= length);
    Ok(end.map(|end| Part { name, end }))
}

/// How much of a video can be read: up to the last piece whose pictures are all there. `None` when not even its beginning is.
fn whole(file: &mut File) -> std::io::Result<Option<u64>> {
    let length = file.metadata()?.len();
    let (mut at, mut begun, mut pictures, mut good) = (0, false, false, 0);
    // the description of a piece is worth nothing without its pictures
    let mut waits = false;
    while let Some(part) = part_at(file, at, length)? {
        match &part.name {
            b"moov" => begun = true,
            b"moof" => waits = true,
            b"mdat" => (waits, pictures) = (false, true),
            _ => {}
        }
        at = part.end;
        if !waits {
            good = at;
        }
    }
    Ok((begun && pictures).then_some(good))
}

/// Takes off what was only begun. Whether there is something to see in the video; one that is whole is not touched.
///
/// # Errors
/// When the file cannot be read or written.
pub fn trim(path: &Path) -> std::io::Result<bool> {
    let mut file = File::open(path)?;
    let Some(good) = whole(&mut file)? else { return Ok(false) };
    if good < file.metadata()?.len() {
        OpenOptions::new().write(true).open(path)?.set_len(good)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: [u8; 4], inside: usize) -> Vec<u8> {
        let size = u32::try_from(inside + 8).unwrap();
        [&size.to_be_bytes()[..], &name, &vec![7; inside]].concat()
    }

    fn trimmed(name: &str, bytes: &[u8]) -> (bool, usize) {
        let path = std::env::temp_dir().join(format!("arrodes-fragments-{name}-{}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let seen = trim(&path).unwrap();
        let left = std::fs::read(&path).unwrap().len();
        std::fs::remove_file(path).unwrap();
        (seen, left)
    }

    #[test]
    fn everything_behind_the_last_whole_piece_goes() {
        let begin = [part(*b"ftyp", 16), part(*b"moov", 40)].concat();
        let piece = [part(*b"moof", 20), part(*b"mdat", 100)].concat();
        let two = [begin.clone(), piece.clone(), piece.clone()].concat();
        assert_eq!(trimmed("whole", &two), (true, two.len()), "a whole one is not touched");
        // cut off inside of the pictures, behind their description, inside of the description, and inside of a length
        for cut in [50, 100 + 8, 100 + 8 + 9, piece.len() - 3] {
            let left = two.len() - cut;
            assert_eq!(trimmed("cut", &two[..left]), (true, begin.len() + piece.len()), "{cut} bytes are missing");
        }
        let once = [part(*b"ftyp", 16), part(*b"mdat", 90), part(*b"moov", 30)].concat();
        assert_eq!(trimmed("once", &once), (true, once.len()), "one that was written at once");
    }

    #[test]
    fn without_a_beginning_or_pictures_there_is_nothing_to_see() {
        let begin = [part(*b"ftyp", 16), part(*b"moov", 40)].concat();
        assert!(!trimmed("empty", &[]).0 && !trimmed("begin", &begin).0);
        assert!(!trimmed("pictures", &[part(*b"ftyp", 16), part(*b"mdat", 90)].concat()).0);
        assert!(!trimmed("other", b"no video at all, but words").0);
    }

    #[test]
    fn a_long_piece_tells_its_length_in_another_place() {
        let mut long = [&1_u32.to_be_bytes()[..], b"mdat", &36_u64.to_be_bytes()].concat();
        long.extend([7; 20]);
        let video = [part(*b"moov", 40), long].concat();
        assert_eq!(trimmed("long", &video), (true, video.len()));
        assert!(!trimmed("lies", &[&part(*b"moov", 4)[..], &u32::MAX.to_be_bytes(), b"mdat"].concat()).0);
    }
}

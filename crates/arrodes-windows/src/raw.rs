//! The parts of a recording that is edited afterwards: sound, camera and what happened, each in a file of its own.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use arrodes_core::camera::Face;
use arrodes_core::paint::flip_rows;
use arrodes_core::project::{Event, Happening, CAMERA, EVENTS, MICROPHONE, SYSTEM};
use arrodes_core::typed::{Press, Typed};
use windows::core::Result;

use crate::encoder::{SoundFile, VideoWriter, BYTES_PER_SECOND};
use crate::media::Layout;
use crate::record::{Format, TICKS_PER_SECOND};

/// A camera whose first picture comes within this time, in ticks, was on when the recording began.
const FROM_THE_START: i64 = 10_000_000;
/// Pictures a second of the camera's part.
const FPS: u32 = 30;

/// What happened, a line for each.
struct Diary {
    file: BufWriter<File>,
    typed: Typed,
}

impl Diary {
    fn note(&mut self, at: i64, what: Happening) {
        let event = Event { at: at.unsigned_abs() / (TICKS_PER_SECOND / 1000), what };
        if let Ok(line) = serde_json::to_string(&event) {
            // a full disk is told by the picture, which needs far more of it
            let _ = writeln!(self.file, "{line}");
        }
    }
}

/// The camera's part. It runs beside the picture of the screen, which must not wait for it.
struct CameraPart {
    face: Arc<Mutex<Option<Face>>>,
    over: Arc<AtomicBool>,
    work: JoinHandle<()>,
}

pub struct Tracks {
    microphone: Option<SoundFile>,
    system: Option<SoundFile>,
    diary: Diary,
    camera: Option<CameraPart>,
    /// The time of the video now, or -1 while nothing is recorded, as in a pause.
    now: Arc<AtomicI64>,
    folder: PathBuf,
    pointer: Option<(i32, i32)>,
    /// How many bytes of sound the recording has so far, heard or not.
    sounded: u64,
}

impl Tracks {
    /// The folder is there already.
    pub fn new(folder: &Path, microphone: bool, system: bool) -> Result<Self> {
        let sound = |wanted: bool, name: &str| wanted.then(|| SoundFile::new(&folder.join(name))).transpose();
        let file = File::create(folder.join(EVENTS))?;
        Ok(Self {
            microphone: sound(microphone, MICROPHONE)?,
            system: sound(system, SYSTEM)?,
            diary: Diary { file: BufWriter::new(file), typed: Typed::default() },
            camera: None,
            now: Arc::new(AtomicI64::new(-1)),
            folder: folder.to_owned(),
            pointer: None,
            sounded: 0,
        })
    }

    /// Tells the time of the video, which the camera's part follows. `None` in a pause.
    pub fn tick(&self, now: Option<i64>) {
        self.now.store(now.unwrap_or(-1), Ordering::Relaxed);
    }

    /// What is switched on now has a part from here on, with silence until now.
    pub fn hear(&mut self, microphone: bool, system: bool) -> Result<()> {
        for (wanted, file, name) in [(microphone, &mut self.microphone, MICROPHONE), (system, &mut self.system, SYSTEM)]
        {
            if !wanted || file.is_some() {
                continue;
            }
            let mut begun = SoundFile::new(&self.folder.join(name))?;
            let (silence, mut left) = (vec![0; usize::try_from(BYTES_PER_SECOND).unwrap_or_default()], self.sounded);
            while left > 0 {
                let piece = left.min(BYTES_PER_SECOND);
                begun.write(&silence[..usize::try_from(piece).unwrap_or_default()])?;
                left -= piece;
            }
            *file = Some(begun);
        }
        Ok(())
    }

    pub fn sound(&mut self, microphone: &[u8], system: &[u8]) -> Result<()> {
        for (file, bytes) in [(&mut self.microphone, microphone), (&mut self.system, system)] {
            if let Some(file) = file {
                file.write(bytes)?;
            }
        }
        self.sounded += u64::try_from(system.len()).unwrap_or_default();
        Ok(())
    }

    pub fn keys(&mut self, at: i64, press: &Press) {
        self.diary.typed.press(press, Instant::now());
        let shown = self.diary.typed.shown().to_owned();
        self.diary.note(at, Happening::Keys { shown });
    }

    pub fn press(&mut self, at: i64, (x, y): (i32, i32)) {
        self.diary.note(at, Happening::Press { x, y });
    }

    pub fn release(&mut self, at: i64) {
        self.diary.note(at, Happening::Release);
    }

    pub fn mark(&mut self, at: i64) {
        self.diary.note(at, Happening::Mark);
    }

    /// The place of the pointer, noted when it has changed.
    pub fn pointer(&mut self, at: i64, place: (i32, i32)) {
        if self.pointer.replace(place) != Some(place) {
            self.diary.note(at, Happening::Pointer { x: place.0, y: place.1 });
        }
    }

    /// The face from now on. Its part begins with the first one, and shows black while there is none.
    pub fn show_face(&mut self, face: Option<Face>) {
        if let Some(part) = &self.camera {
            *part.face.lock().unwrap_or_else(PoisonError::into_inner) = face;
        } else if face.is_some() {
            let (face, over) = (Arc::new(Mutex::new(face)), Arc::new(AtomicBool::new(false)));
            let (path, now) = (self.folder.join(CAMERA), self.now.clone());
            let (watched, ended) = (face.clone(), over.clone());
            let work = std::thread::spawn(move || record_camera(&path, &watched, &now, &ended));
            self.camera = Some(CameraPart { face, over, work });
        }
    }

    /// Completes all files. What went wrong is told, and the others are whole all the same.
    pub fn close(self) -> Vec<String> {
        let Self { microphone, system, mut diary, camera, .. } = self;
        let mut faults = Vec::new();
        for (file, name) in [(microphone, "microphone"), (system, "system sound")] {
            if let Some(Err(error)) = file.map(SoundFile::finish) {
                faults.push(format!("{name}: {error}"));
            }
        }
        if let Err(error) = diary.file.flush() {
            faults.push(format!("events: {error}"));
        }
        if let Some(camera) = camera {
            camera.over.store(true, Ordering::Relaxed);
            let _ = camera.work.join();
        }
        faults
    }
}

/// Writes every new picture of the camera at the time of the video at which it came.
fn record_camera(path: &Path, face: &Mutex<Option<Face>>, now: &AtomicI64, over: &AtomicBool) {
    let mut encoder: Option<(Box<dyn VideoWriter>, (u32, u32))> = None;
    let (mut seen, mut last) = (0, -1);
    while !over.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(5));
        let at = now.load(Ordering::Relaxed);
        let newest = face.lock().unwrap_or_else(PoisonError::into_inner).as_ref().and_then(|face| face.camera.newest());
        let Some((number, picture)) = newest.filter(|(number, _)| *number != seen && at > last) else { continue };
        seen = number;
        let size = (picture.width() & !1, picture.height() & !1);
        if encoder.is_none() {
            let video_bps = arrodes_core::health::bits_per_second(size.0, size.1, FPS);
            let format = Format { width: size.0, height: size.1, fps: FPS, video_bps, sound: false };
            match format.encoder(path, Layout::Fragments) {
                Ok(mut made) => {
                    // it begins at the zero of the video, so that both run side by side: with the first picture when the camera was
                    // there from the start, and black when it came later
                    let area = arrodes_core::area::Area { left: 0, top: 0, width: size.0, height: size.1 };
                    let first = picture.crop(area).filter(|_| at < FROM_THE_START);
                    let black = || arrodes_core::bitmap::Bitmap::filled(size.0, size.1, [0, 0, 0, 255]);
                    let mut first = first.unwrap_or_else(black).into_bgra();
                    flip_rows(&mut first, size.0);
                    let _ = made.frame(Arc::new(first), 0);
                    encoder = Some((made, size));
                }
                Err(error) => {
                    tracing::warn!("the camera cannot be recorded: {error}");
                    return;
                }
            }
        }
        let Some((encoder, size)) = &mut encoder else { return };
        // another camera may have another size
        let picture = if (picture.width() & !1, picture.height() & !1) == *size {
            picture.crop(arrodes_core::area::Area { left: 0, top: 0, width: size.0, height: size.1 })
        } else {
            Some(picture.stretched(size.0, size.1))
        };
        let Some(picture) = picture.filter(|_| encoder.has_room()) else { continue };
        let mut pixels = picture.into_bgra();
        flip_rows(&mut pixels, size.0);
        if let Err(error) = encoder.frame(Arc::new(pixels), at) {
            tracing::warn!("the camera is not recorded any more: {error}");
            return;
        }
        last = at;
    }
    if let Some((encoder, _)) = encoder {
        if let Err(error) = encoder.finish() {
            tracing::warn!("the camera's part was not completed: {error}");
        }
    }
}

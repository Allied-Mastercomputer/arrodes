//! Records and exports with the real encoder of this machine, and looks at the pictures of the finished video.

use std::sync::Arc;

use arrodes_core::drawing::scene::Writing;
use arrodes_core::export::{Cut, Quality};
use arrodes_core::health::bits_per_second;
use arrodes_core::project::{Clip, Stretch, SCREEN};

use super::*;

struct NoLetters;

impl Writer for NoLetters {
    fn write(&self, _: &str, _: f64) -> Writing {
        Writing::default()
    }
}

/// A folder that is gone after the test.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A recording of `count` pictures, written as the recorder does.
fn record(name: &str, size: (u32, u32), fps: u32, count: u32, draw: impl Fn(u32) -> Bitmap) -> (Folder, Project) {
    let folder = Folder(std::env::temp_dir().join(format!("arrodes-{name}-{}", std::process::id())));
    std::fs::create_dir_all(&folder.0).unwrap();
    let video_bps = bits_per_second(size.0, size.1, fps);
    let format = Format { width: size.0, height: size.1, fps, video_bps, sound: false };
    let mut encoder = format.encoder(&folder.0.join(SCREEN), Layout::Fragments).unwrap();
    for i in 0..count {
        let mut pixels = draw(i).into_bgra();
        flip_rows(&mut pixels, size.0);
        while !encoder.has_room() {
            std::thread::sleep(Duration::from_millis(1));
        }
        encoder.frame(Arc::new(pixels), i64::from(i) * 10_000_000 / i64::from(fps)).unwrap();
    }
    encoder.finish().unwrap();
    (folder, Project::new(size.0, size.1, fps, u64::from(count) * 1000 / u64::from(fps)))
}

/// Exports with the usual settings and tells the pictures of the video.
fn exported((folder, project): &(Folder, Project), fps: u32) -> Vec<Bitmap> {
    let to = folder.0.join("out.mp4");
    let cut = Cut { from: Duration::ZERO, to: Duration::from_millis(project.edit.length()) };
    let quality = Quality::by_hand((project.width, project.height), fps, false);
    let plan = ExportPlan { cut, format: Kind::Mp4, quality };
    export(&folder.0, project, &plan, &to, &|_| true, &NoLetters).unwrap();
    let mut video = Pictures::open(&to).unwrap();
    let size = video.size;
    std::iter::from_fn(|| video.read().unwrap()).filter_map(|frame| picture_of(&frame.sample, size).unwrap()).collect()
}

const STAMP: (u32, u32) = (640, 360);
const BITS: u32 = 10;

/// A picture that carries its number, as ten large fields that are black or white.
fn stamp(number: u32) -> Bitmap {
    let field = |x: u32| if number >> (x * BITS / STAMP.0) & 1 == 1 { [255; 4] } else { [0, 0, 0, 255] };
    let row: Vec<u8> = (0..STAMP.0).flat_map(field).collect();
    Bitmap::new(STAMP.0, STAMP.1, row.repeat(STAMP.1 as usize)).unwrap()
}

fn number_of(picture: &Bitmap) -> u32 {
    let pixels = picture.clone().into_bgra();
    let middle = (STAMP.1 / 2 * STAMP.0) as usize;
    (0..BITS)
        .filter(|bit| pixels[(middle + ((bit * 2 + 1) * STAMP.0 / BITS / 2) as usize) * 4] > 127)
        .map(|bit| 1 << bit)
        .sum()
}

#[test]
fn every_recorded_picture_is_exported_once() {
    // the second number: every so many pictures are wanted
    for (recorded, fps, every) in [(30, 30, 1), (60, 60, 1), (60, 30, 2), (25, 25, 1)] {
        let mut recording = record(&format!("even-{recorded}-{fps}"), STAMP, recorded, recorded * 2, stamp);
        // also when it begins at any millisecond, as after a cut
        for from in [0, 33, 99, 101, 500] {
            recording.1.edit.clips = vec![Clip { source: Stretch { from, to: recording.1.length }, speed: 1.0 }];
            let numbers: Vec<u32> = exported(&recording, fps).iter().map(number_of).collect();
            assert!(numbers.len() > fps as usize, "{} pictures", numbers.len());
            let uneven: Vec<_> = numbers.windows(2).filter(|two| two[1] != two[0] + every).collect();
            assert!(uneven.is_empty(), "{recorded} to {fps}, from {from} ms: {uneven:?}");
        }
    }
}

/// 24 does not divide what is recorded, so a step may be one picture longer than the next, and never more.
#[test]
fn an_export_at_24_stays_as_even_as_it_can() {
    for recorded in [30, 60] {
        let recording = record(&format!("film-{recorded}"), STAMP, recorded, recorded * 2, stamp);
        let numbers: Vec<u32> = exported(&recording, 24).iter().map(number_of).collect();
        assert!((47..=48).contains(&numbers.len()), "two seconds: {} pictures", numbers.len());
        let step = recorded / 24;
        let uneven: Vec<_> = numbers.windows(2).filter(|two| !(step..=step + 1).contains(&(two[1] - two[0]))).collect();
        assert!(uneven.is_empty(), "{recorded} to 24: {uneven:?}");
    }
}

const BUSY: (u32, u32) = (1920, 1080);

/// Letter-like marks that scroll, beside a film with grain.
fn busy(number: u32) -> Bitmap {
    let hash = |x: u32, y: u32, z: u32| {
        let mixed = (x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ z.wrapping_mul(0xC2B2_AE3D))
            .wrapping_mul(0x27D4_EB2F);
        mixed ^ mixed >> 15
    };
    let mut pixels = Vec::with_capacity((BUSY.0 * BUSY.1 * 4) as usize);
    for y in 0..BUSY.1 {
        for x in 0..BUSY.0 {
            let level = if x < BUSY.0 / 2 {
                let wave = f64::from(x + number * 9) / 23.0 + (f64::from(y + number * 5) / 31.0).sin() * 3.0;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "from 30 to 210")]
                let wave = (120.0 + wave.sin() * 90.0) as u32;
                wave + hash(x, y, number) % 12
            } else {
                let y = y + number * 6;
                let is_ink = y % 18 < 12 && x % 9 < 7 && hash(x / 3, y / 3, 0) % 5 < 2;
                if is_ink {
                    230
                } else {
                    17
                }
            };
            let level = u8::try_from(level).unwrap();
            pixels.extend([level, level, level, 255]);
        }
    }
    Bitmap::new(BUSY.0, BUSY.1, pixels).unwrap()
}

/// How near the side with the letters is to what was drawn, in decibels.
fn sharpness(picture: &Bitmap, drawn: &Bitmap) -> f64 {
    let letters = |bitmap: &Bitmap| {
        let pixels = bitmap.clone().into_bgra();
        let row = BUSY.0 as usize * 4;
        pixels.chunks_exact(row).flat_map(|row| row[row.len() / 2..].iter().step_by(4).copied()).collect::<Vec<u8>>()
    };
    let (one, other) = (letters(picture), letters(drawn));
    let wrong: f64 = one.iter().zip(&other).map(|(a, b)| f64::from(a.abs_diff(*b)).powi(2)).sum();
    #[allow(clippy::cast_precision_loss, reason = "the pixels of one picture")]
    let mean = wrong / one.len() as f64;
    10.0 * (255.0 * 255.0 / mean.max(0.01)).log10()
}

#[test]
fn letters_stay_readable_beside_a_film() {
    let recording = record("busy", BUSY, 30, 60, busy);
    let pictures = exported(&recording, 30);
    // the first second is that of the rate control
    let mean = (30..60).map(|i| sharpness(&pictures[i as usize], &busy(i))).sum::<f64>() / 30.0;
    // it was 38 when this was written, and 34 with less than half the bits, where letters are smeared
    assert!(mean > 36.5, "the letters are blurred: {mean:.1} dB");
}

#[test]
fn colours_come_back_as_they_were() {
    // Windows turns the colours of a small video into other numbers than those of a large one
    for size in [(1280, 576), (640, 578), (1920, 1080)] {
        let colour = [40, 90, 200, 255];
        let recording = record(&format!("colour-{}", size.1), size, 30, 15, |_| Bitmap::filled(size.0, size.1, colour));
        let picture = exported(&recording, 30).pop().unwrap().into_bgra();
        let middle = &picture[(size.1 / 2 * size.0 + size.0 / 2) as usize * 4..][..3];
        assert!(middle.iter().zip(colour).all(|(is, was)| is.abs_diff(was) <= 6), "{middle:?} at {size:?}");
    }
}

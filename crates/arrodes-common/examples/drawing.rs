//! Paints one of everything that can be drawn, to be looked at: `drawing <typeface file> <picture to write>`.

use std::sync::Arc;

use arrodes_common::easel::{paint, Pen};
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::mark::{
    block_at, block_between, ArrowLook, Boldness, Colour, HideLook, Kind, Mark, PictureLook, ShapeLook, Sign,
    StressLook, Style, TextLook,
};
use arrodes_core::drawing::scene::{paints, sign_size, text_size, veil};
use arrodes_core::reshape::Block;
use kurbo::{Point, Rect};

fn main() {
    let mut names = std::env::args().skip(1);
    let (Some(font), Some(to)) = (names.next(), names.next()) else { return };
    let pen = Pen::new("Geist", std::fs::read(font));
    let colours = [[0xf0, 0x56, 0x56], [0xff, 0xd2, 0x3f], [0x3e, 0xcf, 0x6e], [0x47, 0x85, 0xff]].map(Colour);
    let style = |i: usize, boldness| Style { colour: colours[i % 4], boldness, ..Style::default() };
    let mut marks = Vec::new();
    let at = |x: f64, y: f64| Point::new(x, y);
    let looks = [ShapeLook::Box, ShapeLook::Rounded, ShapeLook::Filled, ShapeLook::Ellipse];
    for (i, look) in looks.into_iter().enumerate() {
        let left = 30.0 + 190.0 * f64::from(u32::try_from(i).unwrap_or_default());
        let block = block_between(at(left, 30.0), at(left + 160.0, 110.0));
        let mut mark = Mark::new(Kind::Shape { look, block }, style(i, Boldness::ALL[i]));
        mark.style.dashed = i == 0;
        mark.style.shadow = i == 1;
        marks.push(mark);
        let turned = Block { angle: 0.3, middle: at(left + 80.0, 190.0), ..block };
        marks.push(Mark::new(Kind::Shape { look, block: turned }, style(i + 1, Boldness::Thin)));
    }
    let arrows = [ArrowLook::Plain, ArrowLook::Bold, ArrowLook::Curved, ArrowLook::TwoHeads];
    for (i, look) in arrows.into_iter().enumerate() {
        let left = 30.0 + 190.0 * f64::from(u32::try_from(i).unwrap_or_default());
        let bend = (look == ArrowLook::Curved).then(|| at(left + 40.0, 270.0));
        let kind = Kind::Arrow { look, from: at(left, 340.0), to: at(left + 150.0, 290.0), bend };
        marks.push(Mark::new(kind, style(i, Boldness::Medium)));
    }
    let texts = [TextLook::Plain, TextLook::Outlined, TextLook::Ground, TextLook::Rounded];
    for (i, look) in texts.into_iter().enumerate() {
        let left = 30.0 + 190.0 * f64::from(u32::try_from(i).unwrap_or_default());
        let (text, boldness) = ("Nút bấm lệch\nkhỏi thẻ, sửa".to_owned(), Boldness::Medium);
        let block = block_at(at(left, 370.0), text_size(&pen, &text, boldness));
        marks.push(Mark::new(Kind::Text { look, text, block }, style(i, boldness)));
    }
    let wave = |top: f64| (0..60).map(f64::from).map(|x| at(30.0 + x * 5.0, top + (x / 5.0).sin() * 18.0)).collect();
    marks.push(Mark::new(Kind::Pen { highlighter: false, points: wave(490.0) }, style(3, Boldness::Medium)));
    marks.push(Mark::new(Kind::Pen { highlighter: true, points: wave(530.0) }, style(1, Boldness::Medium)));
    let signs = [Sign::Number(12), Sign::Letter(3), Sign::Bubble("!".into()), Sign::Emoji("👀".into())];
    for (i, sign) in signs.into_iter().enumerate() {
        let left = 380.0 + 70.0 * f64::from(u32::try_from(i).unwrap_or_default());
        let block = block_at(at(left, 480.0), sign_size(Boldness::Thick));
        marks.push(Mark::new(Kind::Sign { sign, block }, style(i, Boldness::Thick)));
    }
    for (i, look) in [HideLook::Blur, HideLook::Blocks, HideLook::Black].into_iter().enumerate() {
        let left = 380.0 + 130.0 * f64::from(u32::try_from(i).unwrap_or_default());
        let block = block_between(at(left, 545.0), at(left + 115.0, 580.0));
        marks.push(Mark::new(Kind::Hide { look, block }, Style::default()));
    }
    let magnifier = block_between(at(660.0, 470.0), at(750.0, 540.0));
    marks.push(Mark::new(Kind::Stress { look: StressLook::Magnifier, block: magnifier }, Style::default()));
    let small = Arc::new(Bitmap::filled(40, 30, [0x80, 0x40, 0x20, 0xff]));
    let block = Block { angle: -0.2, ..block_between(at(780.0, 40.0), at(900.0, 130.0)) };
    let kind = Kind::Picture { look: PictureLook::Shadow, picture: small, block, flipped: false, tipped: false };
    marks.push(Mark::new(kind, Style::default()));
    let spot = block_between(at(20.0, 20.0), at(920.0, 590.0));
    marks.push(Mark::new(Kind::Stress { look: StressLook::DimRest, block: spot }, Style::default()));

    let mut picture = Bitmap::filled(940, 610, [0xf4, 0xf1, 0xee, 0xff]);
    // something below what is hidden and enlarged
    let below = |text: &str, x: f64, y: f64| {
        let block = block_at(at(x, y), text_size(&pen, text, Boldness::Medium));
        let style = Style { colour: Colour([0x22; 3]), ..Style::default() };
        Mark::new(Kind::Text { look: TextLook::Plain, text: text.to_owned(), block }, style)
    };
    for mark in [below("0912 345 678 mật khẩu 2468", 375.0, 542.0), below("nhỏ xíu", 655.0, 485.0)] {
        paint(&mut picture, &paints(&mark, &pen));
    }
    let whole = Rect::new(0.0, 0.0, 940.0, 610.0);
    let all: Vec<_> = marks.iter().flat_map(|mark| paints(mark, &pen)).chain(veil(&marks, whole)).collect();
    paint(&mut picture, &all);
    if let Some(picture) = image::RgbaImage::from_raw(picture.width(), picture.height(), picture.rgba()) {
        let _ = picture.save(to);
    }
}

//! Paints a drawing into a picture, and turns words into surfaces.

use std::sync::{Arc, Mutex, PoisonError};

use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::mark::{Align, Colour, HideLook, Typeface, GRAIN_ROOM};
use arrodes_core::drawing::scene::{Paint, Writer, Writing};
use arrodes_core::drawing::work::Work;
use cosmic_text::{
    Attrs, Buffer, Command, Family, FontSystem, Metrics, Shaping, Style, SwashCache, SwashContent, Weight, Wrap,
};
use kurbo::{Affine, BezPath, PathEl, Rect, Shape, Size, Vec2};
use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Mask, Path, PathBuilder, PixmapMut, PixmapPaint, PixmapRef, Stroke,
    StrokeDash, Transform,
};

/// The height of a line of words, seen from the height of its letters.
const LINE: f32 = 1.3;

#[allow(clippy::cast_possible_truncation, reason = "a place in a picture is far inside the range of f32")]
fn narrow(number: f64) -> f32 {
    number as f32
}

/// Writes with the typefaces it was given, and with those of the system for signs they do not have.
pub struct Pen {
    family: String,
    tools: Mutex<(FontSystem, SwashCache)>,
}

impl Pen {
    /// `fonts` are the bytes of typefaces; `family` is the name of the one to write with.
    #[must_use]
    pub fn new(family: &str, fonts: impl IntoIterator<Item = Vec<u8>>) -> Self {
        let mut system = FontSystem::new();
        for font in fonts {
            system.db_mut().load_font_data(font);
        }
        Self { family: family.to_owned(), tools: Mutex::new((system, SwashCache::new())) }
    }
}

impl Writer for Pen {
    fn family(&self) -> Option<&str> {
        Some(&self.family)
    }

    fn write(&self, text: &str, height: f64) -> Writing {
        self.write_with(text, height, Typeface::default(), Align::default())
    }

    fn families(&self) -> Vec<String> {
        let tools = self.tools.lock().unwrap_or_else(PoisonError::into_inner);
        // the first name is the English one, which is known everywhere
        let names = tools.0.db().faces().filter_map(|face| face.families.first().map(|(name, _)| name.clone()));
        // those with a dot in front belong to the system and are for no one to choose
        let mut names: Vec<String> = names.filter(|name| !name.starts_with('.')).collect();
        names.sort_by_key(|name| name.to_lowercase());
        names.dedup();
        names
    }

    fn write_with(&self, text: &str, height: f64, typeface: Typeface, align: Align) -> Writing {
        let mut tools = self.tools.lock().unwrap_or_else(PoisonError::into_inner);
        let (system, cache) = &mut *tools;
        let height = narrow(height).max(1.0);
        let mut buffer = Buffer::new(system, Metrics::new(height, height * LINE));
        buffer.set_wrap(Wrap::None);
        buffer.set_size(None, None);
        let family = Family::Name(typeface.family.unwrap_or(&self.family));
        let weight = match (typeface.bold, typeface.family) {
            // the typeface of the app is a little lighter than bold, as it is everywhere in the app
            (true, None) => Weight::SEMIBOLD,
            (true, Some(_)) => Weight::BOLD,
            (false, _) => Weight::NORMAL,
        };
        let slant = if typeface.italic { Style::Italic } else { Style::Normal };
        let attrs = Attrs::new().family(family).weight(weight).style(slant);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(system, false);
        let mut writing = Writing::default();
        let mut size = Size::ZERO;
        let longest = buffer.layout_runs().map(|run| run.line_w).fold(0.0, f32::max);
        for run in buffer.layout_runs() {
            size.width = size.width.max(run.line_w.into());
            size.height = size.height.max((run.line_top + run.line_height).into());
            let beside = match align {
                Align::Left => 0.0,
                Align::Middle => (longest - run.line_w) / 2.0,
                Align::Right => longest - run.line_w,
            };
            for glyph in run.glyphs {
                let at = glyph.physical((beside, run.line_y), 1.0);
                let place = Affine::translate((f64::from(at.x), f64::from(at.y))) * Affine::FLIP_Y;
                // signs in colours of their own come as pictures
                let image = cache.get_image_uncached(system, at.cache_key).filter(|i| i.content == SwashContent::Color);
                if let Some(image) = image {
                    let mut bgra = image.data;
                    bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel.swap(0, 2));
                    let (width, height) = (image.placement.width, image.placement.height);
                    if let Some(picture) = Bitmap::new(width, height, bgra) {
                        let left = f64::from(at.x + image.placement.left);
                        let top = f64::from(at.y - image.placement.top);
                        let area = Rect::new(left, top, left + f64::from(width), top + f64::from(height));
                        writing.pictures.push((Arc::new(picture), area));
                    }
                } else if let Some(commands) = cache.get_outline_commands(system, at.cache_key) {
                    writing.letters.extend(place * outline(commands));
                }
            }
        }
        writing.size = size;
        writing
    }
}

fn outline(commands: &[Command]) -> BezPath {
    let at = |x: f32, y: f32| (f64::from(x), f64::from(y));
    let mut path = BezPath::new();
    for command in commands {
        match command {
            Command::MoveTo(to) => path.move_to(at(to.x, to.y)),
            Command::LineTo(to) => path.line_to(at(to.x, to.y)),
            Command::QuadTo(by, to) => path.quad_to(at(by.x, by.y), at(to.x, to.y)),
            Command::CurveTo(a, b, to) => path.curve_to(at(a.x, a.y), at(b.x, b.y), at(to.x, to.y)),
            Command::Close => path.close_path(),
        }
    }
    path
}

fn trace(path: &BezPath) -> Option<Path> {
    let mut traced = PathBuilder::new();
    for element in path.elements() {
        match element {
            PathEl::MoveTo(to) => traced.move_to(narrow(to.x), narrow(to.y)),
            PathEl::LineTo(to) => traced.line_to(narrow(to.x), narrow(to.y)),
            PathEl::QuadTo(by, to) => traced.quad_to(narrow(by.x), narrow(by.y), narrow(to.x), narrow(to.y)),
            PathEl::CurveTo(a, b, to) => {
                traced.cubic_to(narrow(a.x), narrow(a.y), narrow(b.x), narrow(b.y), narrow(to.x), narrow(to.y));
            }
            PathEl::ClosePath => traced.close(),
        }
    }
    traced.finish()
}

fn ink(colour: Colour, opacity: f64) -> tiny_skia::Paint<'static> {
    let [r, g, b] = colour.0;
    let mut paint = tiny_skia::Paint { anti_alias: true, ..tiny_skia::Paint::default() };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it lies between 0 and 255")]
    let cover = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    // the picture has blue first, and nothing in the painting cares which of the two is which
    paint.set_color_rgba8(b, g, r, cover);
    paint
}

/// The whole pixels a rectangle touches, as far as they lie in the picture.
fn pixels_of(rect: Rect, picture: &Bitmap) -> Option<Area> {
    all_pixels_of(rect).within(picture.bounds())
}

/// Makes a place unreadable, whatever is written there: a wish for finer blocks counts only as far as they hide it.
fn hide(picture: &mut Bitmap, area: Rect, look: HideLook, grain: f64) {
    let Some(area) = pixels_of(area, picture) else { return };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "some ten pixels")]
    let grain = grain.clamp(GRAIN_ROOM.0, GRAIN_ROOM.1).round() as u32;
    let block = picture.block_that_hides(area, grain);
    if look == HideLook::Blur {
        soften(picture, area, block);
    } else {
        picture.pixelate(area, block);
    }
}

/// Only one colour of every block is kept, and those few colours are spread smoothly, so nothing more can be read from it than from
/// the blocks.
pub fn soften(picture: &mut Bitmap, area: Area, block: u32) {
    let Some(part) = picture.crop(area) else { return };
    let few = part.scaled(area.width.div_ceil(block), area.height.div_ceil(block));
    let (width, height) = (f64::from(area.width), f64::from(area.height));
    let place = Affine::translate((f64::from(area.left), f64::from(area.top)));
    // blocks below it: at the edge the smooth picture is half see-through
    picture.pixelate(area, block);
    put(picture, &few, place * Affine::scale_non_uniform(width, height), 1.0, None);
}

fn enlarge(picture: &mut Bitmap, area: kurbo::Ellipse) -> Option<()> {
    let whole = area.bounding_box();
    // the middle half of the place is what fills it
    let source = Rect::from_center_size(whole.center(), whole.size() / 2.0);
    let part = picture.crop(pixels_of(source, picture)?)?;
    let mut mask = Mask::new(picture.width(), picture.height())?;
    mask.fill_path(&trace(&area.to_path(0.1))?, FillRule::Winding, true, Transform::identity());
    let place = Affine::translate(whole.origin().to_vec2()) * Affine::scale_non_uniform(whole.width(), whole.height());
    put(picture, &part, place, 1.0, Some(&mask));
    Some(())
}

/// Puts a picture into the square from 0 to 1 that `place` moves to where it stands.
fn put(picture: &mut Bitmap, other: &Bitmap, place: Affine, opacity: f64, mask: Option<&Mask>) {
    put_with(picture, other, place, opacity, mask, FilterQuality::Bicubic);
}

fn put_with(
    picture: &mut Bitmap,
    other: &Bitmap,
    place: Affine,
    opacity: f64,
    mask: Option<&Mask>,
    quality: FilterQuality,
) {
    let (width, height) = (other.width(), other.height());
    let place = place * Affine::scale_non_uniform(1.0 / f64::from(width), 1.0 / f64::from(height));
    let [scale_x, skew_y, skew_x, scale_y, left, top] = place.as_coeffs().map(narrow);
    let place = Transform::from_row(scale_x, skew_y, skew_x, scale_y, left, top);
    let paint = PixmapPaint { opacity: narrow(opacity), quality, ..PixmapPaint::default() };
    let (across, down) = (picture.width(), picture.height());
    let Some(other) = PixmapRef::from_bytes(other.bgra(), width, height) else { return };
    let Some(mut canvas) = PixmapMut::from_bytes(picture.bgra_mut(), across, down) else { return };
    canvas.draw_pixmap(0, 0, other, &paint, place, mask);
}

/// Puts a picture where `place` moves the square from 0 to 1, and only shows what lies inside of `shape`.
pub fn masked(picture: &mut Bitmap, other: &Bitmap, place: Affine, shape: &BezPath) {
    let mask = Mask::new(picture.width(), picture.height()).zip(trace(shape));
    if let Some((mut mask, shape)) = mask {
        mask.fill_path(&shape, FillRule::Winding, true, Transform::identity());
        put(picture, other, place, 1.0, Some(&mask));
    }
}

/// Puts a picture as it is with its corner at `corner`, and only shows what lies inside of `shape`. Far quicker than `masked`, which
/// works out every pixel from those around it.
pub fn shown_in(picture: &mut Bitmap, other: &Bitmap, corner: (u32, u32), shape: &BezPath) {
    let mask = Mask::new(picture.width(), picture.height()).zip(trace(shape));
    if let Some((mut mask, shape)) = mask {
        mask.fill_path(&shape, FillRule::Winding, true, Transform::identity());
        let place = Affine::translate((f64::from(corner.0), f64::from(corner.1)))
            * Affine::scale_non_uniform(f64::from(other.width()), f64::from(other.height()));
        put_with(picture, other, place, 1.0, Some(&mask), FilterQuality::Nearest);
    }
}

/// Paints everything into the picture, the first below all others.
pub fn paint(picture: &mut Bitmap, paints: &[Paint]) {
    let (width, height) = (picture.width(), picture.height());
    for paint in paints {
        match paint {
            Paint::Hidden { look, area, grain } => hide(picture, *area, *look, *grain),
            Paint::Larger { area } => {
                enlarge(picture, *area);
            }
            Paint::Picture { picture: other, place, opacity } => put(picture, other, *place, *opacity, None),
            Paint::Surface { path, colour, opacity } => {
                let canvas = PixmapMut::from_bytes(picture.bgra_mut(), width, height);
                if let (Some(path), Some(mut canvas)) = (trace(path), canvas) {
                    canvas.fill_path(&path, &ink(*colour, *opacity), FillRule::Winding, Transform::identity(), None);
                }
            }
            Paint::Line { path, width: wide, dashes, colour, opacity } => {
                let canvas = PixmapMut::from_bytes(picture.bgra_mut(), width, height);
                let dash = dashes.and_then(|(dash, gap)| StrokeDash::new(vec![narrow(dash), narrow(gap)], 0.0));
                let stroke = Stroke {
                    width: narrow(*wide),
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    dash,
                    ..Stroke::default()
                };
                if let (Some(path), Some(mut canvas)) = (trace(path), canvas) {
                    canvas.stroke_path(&path, &ink(*colour, *opacity), &stroke, Transform::identity(), None);
                }
            }
        }
    }
}

/// The whole pixels a rectangle touches, wherever they lie.
fn all_pixels_of(rect: Rect) -> Area {
    #[allow(clippy::cast_possible_truncation, reason = "a place in a picture is far inside the range of i32")]
    let corner = |x: f64, y: f64| (x as i32, y as i32);
    let rect = rect.expand();
    Area::between(corner(rect.x0, rect.y0), corner(rect.x1, rect.y1))
}

/// The part of a picture that one paint changes, with all that lies below it.
#[must_use]
pub fn patch(ground: &Bitmap, below: &[Paint], this: &Paint, area: Rect) -> Option<(Area, Bitmap)> {
    let area = pixels_of(area, ground)?;
    // what is seen larger comes from inside of its own place, so the part holds all that is needed
    let mut part = ground.crop(area)?;
    let way = Vec2::new(-f64::from(area.left), -f64::from(area.top));
    let moved: Vec<Paint> = below.iter().chain([this]).map(|paint| paint.moved(way)).collect();
    paint(&mut part, &moved);
    Some((area, part))
}

/// A picture where `place` moves the square from 0 to 1, with nothing around it. `quick` takes about a third of the time, for a
/// picture that is being turned; the difference can hardly be seen.
#[must_use]
pub fn alone(picture: &Bitmap, place: Affine, opacity: f64, quick: bool) -> (Area, Bitmap) {
    let area = all_pixels_of(place.transform_rect_bbox(Rect::new(0.0, 0.0, 1.0, 1.0)));
    let mut part = Bitmap::filled(area.width, area.height, [0; 4]);
    let place = Affine::translate((-f64::from(area.left), -f64::from(area.top))) * place;
    let quality = if quick { FilterQuality::Bilinear } else { FilterQuality::Bicubic };
    put_with(&mut part, picture, place, opacity, None, quality);
    (area, part)
}

/// The finished picture: what is copied and saved.
#[must_use]
pub fn render(work: &Work, writer: &dyn Writer) -> Bitmap {
    let mut picture = work.ground_picture();
    paint(&mut picture, &work.paints(writer));
    picture.crop(work.kept()).unwrap_or(picture)
}

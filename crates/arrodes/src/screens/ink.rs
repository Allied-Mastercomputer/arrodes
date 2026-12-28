//! Paints a drawing on the screen the way it will be in the file: the same list of things, only with the paths of the interface.

use std::fmt::Write;
use std::sync::Arc;

use allied_gpui::Look;
use arrodes_common::easel::{alone, patch};
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::mark::{Colour, Kind, Mark};
use arrodes_core::drawing::scene::{Paint, Writer, ROOM};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::Size;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    canvas, div, AnyElement, App, Bounds, ContentMask, Corners, Entity, FillOptions, FillRule, FontWeight, Hsla,
    InteractiveElement, IntoElement, LineCap, LineJoin, ParentElement, PathBuilder, PathStyle, Pixels, Point,
    RenderImage, Rgba, StrokeOptions, Styled, Window,
};
use kurbo::{Affine, BezPath, PathEl, Rect, Shape, Vec2};

use super::place::View;
use super::support::to_clear_image;

/// The graphics card takes no picture with a longer side.
const LONGEST: u32 = 16_384;

/// The colour of a mark. It is part of the picture, so it comes from the mark and not from the theme.
pub fn colour(colour: Colour, opacity: f64) -> Hsla {
    let [r, g, b] = colour.0.map(|part| f32::from(part) / 255.0);
    Rgba { r, g, b, a: narrow(opacity) }.into()
}

#[allow(clippy::cast_possible_truncation, reason = "a place in a picture needs no more than f32 holds")]
fn narrow(number: f64) -> f32 {
    number as f32
}

/// A place of the picture in the window.
pub fn place(view: View, at: kurbo::Point) -> Point<Pixels> {
    view.to_window((narrow(at.x), narrow(at.y)))
}

pub fn bounds(view: View, rect: Rect) -> Bounds<Pixels> {
    Bounds::from_corners(place(view, rect.origin()), place(view, kurbo::Point::new(rect.x1, rect.y1)))
}

/// The field in which the words of a mark are typed, right over them. Its own letters are clear: those that are seen are drawn
/// with the mark. All of it is told to the field itself, which has a colour and a size of its own for what it is not told.
pub fn field(view: View, mark: &Mark, state: &Entity<TextareaState>, writer: &dyn Writer, cx: &App) -> AnyElement {
    let look = Look::of(cx);
    let of_mark = mark.bounds();
    // words stand at the left inside of their room, those of a sign in its middle
    let (letters, inside) = match &mark.kind {
        Kind::Sign { block, .. } => (block.size.width / 2.0, None),
        _ => (mark.style.boldness.words(), Some(ROOM)),
    };
    let line = writer.write(" ", letters).size.height;
    let above = inside.map_or((of_mark.height() - line) / 2.0, |inside| inside.y);
    let beside = inside.map_or(0.0, |inside| inside.x);
    let room = bounds(view, of_mark.inset((-beside, -above)));
    let field = Textarea::new(state)
        .appearance(false)
        .size_full()
        .text_color(gpui_kit::transparent_black())
        .text_size(view.length(narrow(letters)))
        .line_height(view.length(narrow(line)))
        .font_weight(FontWeight::SEMIBOLD)
        .when_some(writer.family(), |field, family| field.font_family(family.to_owned()))
        .when(inside.is_none(), Styled::text_center);
    // the field keeps its letters this far from its edge
    let (side, top) = (Size::default().input_px(), Size::default().input_py());
    div()
        .absolute()
        .occlude()
        .left(room.origin.x - side)
        .top(room.origin.y - top)
        .min_w(room.size.width + side * 2.0 + if inside.is_some() { look.density.control_height } else { Pixels::ZERO })
        .h((room.size.height + top * 2.0).max(look.density.control_sm))
        .child(field)
        .into_any_element()
}

/// Something that is ready to be painted in the window.
enum Ready {
    Surface(BezPath, Hsla),
    Line { path: BezPath, width: f32, dashes: Option<[f32; 2]>, colour: Hsla },
    Image(Rect, Arc<RenderImage>),
}

/// One thing that cannot be painted with paths, turned into a picture, and what it was made of.
struct Made {
    of: String,
    area: Rect,
    image: Arc<RenderImage>,
    /// Held because `of` holds its address, which another picture could get once it is gone.
    _from: Option<Arc<Bitmap>>,
}

/// Turns paints into what the window can paint. What costs time is kept until it changes.
#[derive(Default)]
pub struct Inks {
    made: Vec<Made>,
    ready: Arc<Vec<Ready>>,
    /// Pictures that are not shown any more; the window has to forget them.
    gone: Vec<Arc<RenderImage>>,
}

/// What an image depends on: all that lies below it where it stands, and the thing itself.
fn recipe(below: &[Paint], paint: &Paint, area: Rect) -> String {
    let touching = below.iter().filter(|other| bounds_of(other).overlaps(area));
    let mut text = String::new();
    for paint in touching.chain([paint]) {
        match paint {
            // the pixels of a picture never change, so where they are says which picture it is
            Paint::Picture { picture, place, opacity } => {
                let _ = write!(text, "{:p}{place:?}{opacity}", Arc::as_ptr(picture));
            }
            Paint::Surface { path, colour, opacity } => {
                let _ = write!(text, "{}{colour:?}{opacity}", path.to_svg());
            }
            Paint::Line { path, width, dashes, colour, opacity } => {
                let _ = write!(text, "{}{width}{dashes:?}{colour:?}{opacity}", path.to_svg());
            }
            Paint::Hidden { .. } | Paint::Larger { .. } => {
                let _ = write!(text, "{paint:?}");
            }
        }
    }
    text
}

fn rect_of(area: Area) -> Rect {
    let (left, top) = (f64::from(area.left), f64::from(area.top));
    Rect::new(left, top, left + f64::from(area.width), top + f64::from(area.height))
}

/// The part of a picture's place that has to be painted into its image, and how far from there it stands. The graphics card moves
/// and stretches an image by itself, but it cannot turn one: only a turned picture has a way.
fn split(picture: &Bitmap, place: Affine) -> (Affine, Option<Vec2>) {
    let [a, b, c, d, left, top] = place.as_coeffs();
    if b.abs().max(c.abs()) > 1e-6 {
        return (Affine::new([a, b, c, d, 0.0, 0.0]), Some(Vec2::new(left, top)));
    }
    // as large as it is, and only mirrored
    let (width, height) = (f64::from(picture.width()), f64::from(picture.height()));
    let begin = |size: f64, along: f64| if along < 0.0 { size } else { 0.0 };
    let mirrored = [width.copysign(a), 0.0, 0.0, height.copysign(d), begin(width, a), begin(height, d)];
    (Affine::new(mirrored), None)
}

fn make_picture(of: String, from: &Arc<Bitmap>, shape: Affine, opacity: f64, quick: bool) -> Made {
    let small = (from.width().max(from.height()) > LONGEST).then(|| from.fitted(LONGEST, LONGEST));
    let picture = small.as_ref().unwrap_or(from);
    // a turned one keeps the size it has on the sheet
    let shape = if small.is_some() && split(from, shape).1.is_none() { split(picture, shape).0 } else { shape };
    let (area, made) = alone(picture, shape, opacity, quick);
    Made { of, area: rect_of(area), image: to_clear_image(&made), _from: Some(from.clone()) }
}

fn bounds_of(paint: &Paint) -> Rect {
    match paint {
        Paint::Picture { place, .. } => place.transform_rect_bbox(Rect::new(0.0, 0.0, 1.0, 1.0)),
        Paint::Hidden { area, .. } => *area,
        Paint::Larger { area } => area.bounding_box(),
        Paint::Surface { path, .. } => path.bounding_box(),
        Paint::Line { path, width, .. } => path.bounding_box().inflate(*width, *width),
    }
}

impl Inks {
    /// `ground` is the picture below everything. `quick`: something is being moved or turned, so time counts more than the last bit
    /// of sharpness.
    pub fn follow(&mut self, ground: &Bitmap, paints: &[Paint], quick: bool) {
        let mut before = std::mem::take(&mut self.made);
        let mut ready = Vec::with_capacity(paints.len());
        for (at, paint) in paints.iter().enumerate() {
            match paint {
                Paint::Surface { path, colour: of, opacity } => {
                    ready.push(Ready::Surface(path.clone(), colour(*of, *opacity)));
                }
                Paint::Line { path, width, dashes, colour: of, opacity } => ready.push(Ready::Line {
                    path: path.clone(),
                    width: narrow(*width),
                    dashes: dashes.map(|(dash, gap)| [narrow(dash), narrow(gap)]),
                    colour: colour(*of, *opacity),
                }),
                Paint::Picture { picture, place, opacity } => {
                    let (shape, away) = split(picture, *place);
                    let quick = quick && away.is_some();
                    let of = |quick: bool| format!("{:p}{shape:?}{opacity}{quick}", Arc::as_ptr(picture));
                    // one that is sharp already stays so
                    let known = before.iter().position(|made| made.of == of(false) || quick && made.of == of(true));
                    let made = match known {
                        Some(at) => before.swap_remove(at),
                        None => make_picture(of(quick), picture, shape, *opacity, quick),
                    };
                    let spot = away.map_or_else(|| bounds_of(paint), |away| made.area + away);
                    ready.push(Ready::Image(spot, made.image.clone()));
                    self.made.push(made);
                }
                Paint::Hidden { .. } | Paint::Larger { .. } => {
                    let area = bounds_of(paint);
                    let below = &paints[..at];
                    let of = recipe(below, paint, area);
                    let made = before.iter().position(|made| made.of == of).map(|at| before.swap_remove(at));
                    let made = made.or_else(|| {
                        let (area, picture) = patch(ground, below, paint, area)?;
                        Some(Made { of, area: rect_of(area), image: to_clear_image(&picture), _from: None })
                    });
                    if let Some(made) = made {
                        ready.push(Ready::Image(made.area, made.image.clone()));
                        self.made.push(made);
                    }
                }
            }
        }
        self.gone.extend(before.into_iter().map(|made| made.image));
        self.ready = Arc::new(ready);
    }

    /// Everything, as an element that fills its parent. Only what lies in `frame` is seen.
    pub fn draw(&mut self, view: View, frame: Rect) -> impl IntoElement {
        let (ready, gone) = (self.ready.clone(), std::mem::take(&mut self.gone));
        let paint = move |room: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            for image in gone {
                let _ = window.drop_image(image);
            }
            let mut seen = bounds(view, frame);
            seen.origin += room.origin;
            window.with_content_mask(Some(ContentMask { bounds: seen }), |window| {
                for ready in &*ready {
                    ready.paint(view, room.origin, window);
                }
            });
        };
        canvas(|_, _, _| {}, paint).absolute().top_0().left_0().size_full()
    }
}

fn trace(builder: PathBuilder, path: &BezPath, view: View, origin: Point<Pixels>) -> Option<gpui_kit::Path> {
    let at = |point: kurbo::Point| place(view, point) + origin;
    let mut builder = builder;
    for part in path.elements() {
        match *part {
            PathEl::MoveTo(to) => builder.move_to(at(to)),
            PathEl::LineTo(to) => builder.line_to(at(to)),
            PathEl::QuadTo(by, to) => builder.curve_to(at(to), at(by)),
            PathEl::CurveTo(a, b, to) => builder.cubic_bezier_to(at(to), at(a), at(b)),
            PathEl::ClosePath => builder.close(),
        }
    }
    builder.build().ok()
}

impl Ready {
    fn paint(&self, view: View, origin: Point<Pixels>, window: &mut Window) {
        let (builder, path, colour) = match self {
            Self::Image(area, image) => {
                let mut bounds = bounds(view, *area);
                bounds.origin += origin;
                let _ = window.paint_image(bounds, bounds, Corners::default(), image.clone(), 0, false);
                return;
            }
            Self::Surface(path, colour) => {
                let fill = PathStyle::Fill(FillOptions { fill_rule: FillRule::NonZero });
                (PathBuilder::fill().with_style(fill), path, *colour)
            }
            Self::Line { path, width, dashes, colour } => {
                let stroke = PathStyle::Stroke(StrokeOptions {
                    line_width: width * view.zoom,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..StrokeOptions::default()
                });
                let builder = PathBuilder::fill().with_style(stroke);
                let builder = match dashes {
                    Some(dashes) => builder.dash_array(&dashes.map(|length| view.length(length))),
                    None => builder,
                };
                (builder, path, *colour)
            }
        };
        if let Some(path) = trace(builder, path, view, origin) {
            window.paint_path(path, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use arrodes_core::drawing::mark::HideLook;

    use super::*;

    fn picture() -> Arc<Bitmap> {
        Arc::new(Bitmap::filled(40, 20, [9, 9, 9, 255]))
    }

    fn at(picture: &Arc<Bitmap>, place: Affine) -> Paint {
        Paint::Picture { picture: picture.clone(), place, opacity: 1.0 }
    }

    /// What is shown for the last of the paints: where, and which image.
    fn shown(inks: &mut Inks, paints: &[Paint], quick: bool) -> (Rect, usize) {
        inks.follow(&Bitmap::filled(300, 300, [255; 4]), paints, quick);
        match inks.ready.last() {
            Some(Ready::Image(area, image)) => (*area, Arc::as_ptr(image) as usize),
            _ => panic!("no image"),
        }
    }

    #[test]
    fn moving_and_resizing_a_picture_make_no_new_image() {
        let (mut inks, picture) = (Inks::default(), picture());
        let mut images = Vec::new();
        for (x, wide) in [(10.0, 40.0), (17.25, 40.0), (90.0, 40.0), (90.0, 130.5)] {
            let paint = at(&picture, Affine::translate((x, 5.0)) * Affine::scale_non_uniform(wide, 20.0));
            let (area, image) = shown(&mut inks, &[paint], true);
            assert_eq!(area, Rect::new(x, 5.0, x + wide, 25.0));
            images.push(image);
        }
        images.dedup();
        assert_eq!((images.len(), inks.gone.len()), (1, 0));
    }

    #[test]
    fn a_turned_picture_moves_without_a_new_image_and_turns_with_one() {
        let (mut inks, picture) = (Inks::default(), picture());
        let turned = |x: f64, angle: f64| {
            at(&picture, Affine::translate((x, 90.0)) * Affine::rotate(angle) * Affine::scale_non_uniform(40.0, 20.0))
        };
        let (before, first) = shown(&mut inks, &[turned(100.0, 0.5)], false);
        let (after, moved) = shown(&mut inks, &[turned(112.5, 0.5)], true);
        assert_eq!((first, before + Vec2::new(12.5, 0.0)), (moved, after), "it was sharp and stays so");
        let (_, quick) = shown(&mut inks, &[turned(112.5, 0.6)], true);
        let (_, sharp) = shown(&mut inks, &[turned(112.5, 0.6)], false);
        assert!(quick != moved && sharp != quick, "sharp again once it is let go");
    }

    #[test]
    fn a_mirrored_picture_and_a_fainter_one_are_other_images() {
        let (mut inks, picture) = (Inks::default(), picture());
        let mirrored = Affine::new([-40.0, 0.0, 0.0, 20.0, 60.0, 5.0]);
        let faint = Paint::Picture { picture: picture.clone(), place: mirrored, opacity: 0.5 };
        let plain = at(&picture, Affine::new([40.0, 0.0, 0.0, 20.0, 20.0, 5.0]));
        // all three are held together, so no address is used twice
        inks.follow(&Bitmap::filled(9, 9, [255; 4]), &[plain, at(&picture, mirrored), faint], false);
        let mut kinds: Vec<_> = inks.made.iter().map(|made| Arc::as_ptr(&made.image)).collect();
        kinds.dedup();
        assert_eq!(kinds.len(), 3);
        for ready in &*inks.ready {
            assert!(matches!(ready, Ready::Image(area, _) if *area == Rect::new(20.0, 5.0, 60.0, 25.0)));
        }
    }

    #[test]
    fn what_hides_a_place_follows_the_picture_below_it() {
        let (mut inks, picture) = (Inks::default(), picture());
        let hidden = || Paint::Hidden { look: HideLook::Blur, area: Rect::new(20.0, 5.0, 60.0, 25.0) };
        let below = |x: f64| at(&picture, Affine::translate((x, 5.0)) * Affine::scale_non_uniform(40.0, 20.0));
        inks.follow(&Bitmap::filled(300, 300, [255; 4]), &[below(10.0), hidden()], true);
        let of = |inks: &Inks| inks.made.last().map(|made| made.of.clone());
        let first = of(&inks);
        inks.follow(&Bitmap::filled(300, 300, [255; 4]), &[below(30.0), hidden()], true);
        assert_ne!(first, of(&inks));
    }

    #[test]
    fn a_picture_longer_than_the_graphics_card_takes_is_made_shorter() {
        let (mut inks, long) = (Inks::default(), Arc::new(Bitmap::filled(4, LONGEST + 100, [9, 9, 9, 255])));
        let height = f64::from(LONGEST + 100);
        let paint = at(&long, Affine::scale_non_uniform(4.0, height));
        assert_eq!(shown(&mut inks, &[paint], false).0, Rect::new(0.0, 0.0, 4.0, height), "seen as long as it is");
        assert!(inks.made[0].area.height() <= f64::from(LONGEST));
    }
}

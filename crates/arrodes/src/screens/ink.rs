//! Paints a drawing on the screen the way it will be in the file: the same list of things, only with the paths of the interface.

use std::sync::Arc;

use arrodes_common::easel::patch;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::mark::Colour;
use arrodes_core::drawing::scene::Paint;
use gpui_kit::{
    canvas, Bounds, ContentMask, Corners, FillOptions, FillRule, Hsla, IntoElement, LineCap, LineJoin, PathBuilder,
    PathStyle, Pixels, Point, RenderImage, Rgba, StrokeOptions, Styled, Window,
};
use kurbo::{BezPath, PathEl, Rect, Shape};

use super::place::View;
use super::support::to_clear_image;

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

/// Something that is ready to be painted in the window.
enum Ready {
    Surface(BezPath, Hsla),
    Line { path: BezPath, width: f32, dashes: Option<[f32; 2]>, colour: Hsla },
    Image(Area, Arc<RenderImage>),
}

/// One thing that cannot be painted with paths, turned into a picture, and what it was made of.
struct Made {
    of: String,
    area: Area,
    image: Arc<RenderImage>,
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
    let touching = below.iter().filter(|other| bounds_of(other).is_none_or(|there| there.overlaps(area)));
    let mut text = String::new();
    for paint in touching.chain([paint]) {
        match paint {
            // the pixels of a picture never change, so where they are says which picture it is
            Paint::Picture { picture, place, opacity } => {
                text.push_str(&format!("{:p}{place:?}{opacity}", Arc::as_ptr(picture)));
            }
            Paint::Surface { path, colour, opacity } => {
                text.push_str(&format!("{}{colour:?}{opacity}", path.to_svg()));
            }
            Paint::Line { path, width, dashes, colour, opacity } => {
                text.push_str(&format!("{}{width}{dashes:?}{colour:?}{opacity}", path.to_svg()));
            }
            Paint::Hidden { .. } | Paint::Larger { .. } => text.push_str(&format!("{paint:?}")),
        }
    }
    text
}

fn bounds_of(paint: &Paint) -> Option<Rect> {
    match paint {
        Paint::Picture { place, .. } => Some(place.transform_rect_bbox(Rect::new(0.0, 0.0, 1.0, 1.0))),
        Paint::Hidden { area, .. } => Some(*area),
        Paint::Larger { area } => Some(area.bounding_box()),
        Paint::Surface { path, .. } => Some(path.bounding_box()),
        Paint::Line { path, width, .. } => Some(path.bounding_box().inflate(*width, *width)),
    }
}

impl Inks {
    /// `ground` is the picture below everything.
    pub fn follow(&mut self, ground: &Bitmap, paints: &[Paint]) {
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
                Paint::Picture { .. } | Paint::Hidden { .. } | Paint::Larger { .. } => {
                    let Some(area) = bounds_of(paint) else { continue };
                    let alone = matches!(paint, Paint::Picture { .. });
                    let below = if alone { &[] } else { &paints[..at] };
                    let of = recipe(below, paint, area);
                    let made = before.iter().position(|made| made.of == of).map(|at| before.swap_remove(at));
                    let made = made.or_else(|| {
                        let (area, picture) = patch((!alone).then_some(ground), below, paint, area)?;
                        Some(Made { of, area, image: to_clear_image(&picture) })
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
        let paint = move |room: Bounds<Pixels>, (), window: &mut Window, _: &mut gpui_kit::App| {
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
                let mut bounds = view.bounds(*area);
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

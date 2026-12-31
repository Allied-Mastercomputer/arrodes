//! Turns marks into lines and surfaces, and finds the mark under the pointer.

use std::sync::Arc;

use am_tokens::window::INK;
use kurbo::{Affine, BezPath, Circle, Ellipse, ParamCurveNearest, PathEl, Point, Rect, RoundedRect, Shape, Size, Vec2};
use perfect_freehand::{get_stroke, InputPoint, StrokeOptions};

use super::mark::{
    Align, ArrowLook, Colour, HideLook, Kind, Mark, PictureLook, ShapeLook, Sign, StressLook, Style, TextLook, Typeface,
};
use crate::bitmap::Bitmap;
use crate::reshape::Block;

/// The corners of the rounded ground of words, in pixels of the picture.
const ROUND: f64 = 10.0;
/// Words keep this far from the edge of their ground.
pub const ROOM: Vec2 = Vec2::new(12.0, 6.0);
/// How exactly curves are followed.
const FINE: f64 = 0.1;
/// How much a highlighter covers.
#[allow(clippy::cast_lossless, reason = "a constant cannot be made with From")]
const HIGHLIGHT: f64 = INK.highlight as f64;
const DIM: Colour = Colour::of(INK.dim_color);
const BLACK: Colour = Colour::of(INK.cover);
const WHITE: Colour = Colour::of(INK.pen_white);
const EDGE: Colour = Colour::of(INK.edge);
const INK_ON_LIGHT: Colour = Colour::of(INK.pen_black);

/// Words as surfaces, from their upper left corner.
#[derive(Debug, Clone, Default)]
pub struct Writing {
    pub letters: BezPath,
    /// Signs in colours of their own, such as emoji, with the places they stand at.
    pub pictures: Vec<(Arc<Bitmap>, Rect)>,
    pub size: Size,
}

/// Turns words into surfaces. The same writer serves the screen and the file, so lines break at the same places.
pub trait Writer: Send + Sync {
    /// `height` is that of the letters, in pixels of the picture.
    fn write(&self, text: &str, height: f64) -> Writing;

    /// The same with another typeface, and with its lines at another side.
    fn write_with(&self, text: &str, height: f64, _typeface: Typeface, _align: Align) -> Writing {
        self.write(text, height)
    }

    /// The names of the typefaces of this machine, in their order.
    fn families(&self) -> Vec<String> {
        Vec::new()
    }

    /// The name of its typeface, for a field that has to stand exactly over its words.
    fn family(&self) -> Option<&str> {
        None
    }
}

/// One thing to be painted, the first one below all others.
#[derive(Debug, Clone)]
pub enum Paint {
    Surface {
        path: BezPath,
        colour: Colour,
        opacity: f64,
    },
    /// Round at its ends and corners. `dashes`: how long a dash is, and the gap after it.
    Line {
        path: BezPath,
        width: f64,
        dashes: Option<(f64, f64)>,
        colour: Colour,
        opacity: f64,
    },
    /// A picture that fills the square from 0 to 1 before `place` is applied.
    Picture {
        picture: Arc<Bitmap>,
        place: Affine,
        opacity: f64,
    },
    /// What lies below is hidden there.
    Hidden {
        look: HideLook,
        area: Rect,
        /// How large the blocks are.
        grain: f64,
    },
    /// What lies below is seen twice as large there.
    Larger {
        area: Ellipse,
    },
}

impl Paint {
    /// The same thing at another place.
    #[must_use]
    pub fn moved(&self, way: Vec2) -> Self {
        let shift = Affine::translate(way);
        let mut moved = self.clone();
        match &mut moved {
            Self::Surface { path, .. } | Self::Line { path, .. } => path.apply_affine(shift),
            Self::Picture { place, .. } => *place = shift * *place,
            Self::Hidden { area, .. } => *area = *area + way,
            Self::Larger { area } => *area = *area + way,
        }
        moved
    }
}

fn path(shape: impl Shape) -> BezPath {
    shape.to_path(FINE)
}

/// The block as a place: from a rectangle around the zero point to where the mark stands.
fn standing(block: &Block) -> Affine {
    Affine::translate(block.middle.to_vec2()) * Affine::rotate(block.angle)
}

fn around_zero(size: Size) -> Rect {
    Rect::from_center_size(Point::ZERO, size)
}

/// The curve of an arrow. With a bend it goes through that place in its middle.
fn shaft(from: Point, to: Point, bend: Option<Point>) -> (BezPath, Point, Point) {
    let mut path = BezPath::new();
    path.move_to(from);
    let Some(bend) = bend else {
        path.line_to(to);
        return (path, to, from);
    };
    let control = (bend.to_vec2() * 2.0 - (from.to_vec2() + to.to_vec2()) / 2.0).to_point();
    path.quad_to(control, to);
    (path, control, control)
}

/// The two short lines at the end of an arrow that comes from `from`.
fn head(tip: Point, from: Point, width: f64) -> BezPath {
    let (way, length) = (tip - from, 12.0 + width * 2.0);
    let wing = |turn: f64| tip - Vec2::from_angle(way.atan2() + turn) * length;
    let mut path = BezPath::new();
    path.move_to(wing(0.5));
    path.line_to(tip);
    path.line_to(wing(-0.5));
    path
}

/// The surface a pen leaves behind.
fn pen_stroke(points: &[Point], width: f64) -> BezPath {
    if let [only] = points {
        return path(Circle::new(*only, width / 2.0));
    }
    let points: Vec<_> = points.iter().map(|point| InputPoint::Array([point.x, point.y], None)).collect();
    let options = StrokeOptions {
        size: Some(width),
        // a mouse knows no pressure: the line is as wide as it was chosen
        thinning: Some(0.0),
        smoothing: Some(0.5),
        streamline: Some(0.5),
        simulate_pressure: Some(false),
        last: Some(true),
        ..StrokeOptions::default()
    };
    let mut path = BezPath::new();
    for (i, [x, y]) in get_stroke(&points, &options).into_iter().enumerate() {
        if i == 0 {
            path.move_to((x, y));
        } else {
            path.line_to((x, y));
        }
    }
    if !path.is_empty() {
        path.close_path();
    }
    path
}

/// How large a text is with the room around it.
#[must_use]
pub fn text_size(writer: &dyn Writer, text: &str, style: &Style) -> Size {
    writer.write_with(text, style.words, style.typeface, style.align).size + (ROOM * 2.0).to_size()
}

/// How large a round sign is whose words have this height.
#[must_use]
pub fn sign_size(words: f64) -> Size {
    let side = words * 1.8;
    Size::new(side, side)
}

/// Collects what one mark is made of.
struct Pot<'a> {
    mark: &'a Mark,
    paints: Vec<Paint>,
}

impl Pot<'_> {
    fn surface(&mut self, path: BezPath, colour: Colour) {
        self.paints.push(Paint::Surface { path, colour, opacity: self.mark.style.opacity });
    }

    fn line(&mut self, path: BezPath, width: f64, broken: bool) {
        let style = &self.mark.style;
        let dashes = broken.then_some((width * 3.0, width * 2.5));
        self.paints.push(Paint::Line { path, width, dashes, colour: style.colour, opacity: style.opacity });
    }

    fn picture(&mut self, picture: &Arc<Bitmap>, place: Affine) {
        self.paints.push(Paint::Picture { picture: picture.clone(), place, opacity: self.mark.style.opacity });
    }

    /// Words in the middle of a block.
    fn words(&mut self, writing: &Writing, block: &Block, colour: Colour, edge: Option<Colour>) {
        let place = standing(block) * Affine::translate(-writing.size.to_vec2() / 2.0);
        let letters = place * writing.letters.clone();
        if let Some(colour) = edge {
            let opacity = self.mark.style.opacity;
            self.paints.push(Paint::Line { path: letters.clone(), width: 3.0, dashes: None, colour, opacity });
        }
        self.surface(letters, colour);
        for (picture, at) in &writing.pictures {
            self.picture(picture, place * into(*at));
        }
    }
}

/// From the square from 0 to 1 to a rectangle.
fn into(at: Rect) -> Affine {
    Affine::translate(at.origin().to_vec2()) * Affine::scale_non_uniform(at.width(), at.height())
}

/// What a mark is made of, the first part below the others.
#[must_use]
pub fn paints(mark: &Mark, writer: &dyn Writer) -> Vec<Paint> {
    if mark.hidden {
        return Vec::new();
    }
    let (style, mut pot) = (mark.style, Pot { mark, paints: Vec::new() });
    let width = style.line;
    match &mark.kind {
        Kind::Shape { look, block } => {
            let rect = around_zero(block.size);
            // the line lies inside of the rectangle that was drawn
            let inner = rect.inset(-(width / 2.0).min(rect.width().min(rect.height()) / 2.0));
            let place = standing(block);
            let shape = match look {
                ShapeLook::Filled => {
                    pot.surface(place * path(rect), style.colour);
                    None
                }
                ShapeLook::Box => Some(path(inner)),
                ShapeLook::Rounded => Some(path(RoundedRect::from_rect(inner, style.corners))),
                ShapeLook::Ellipse => Some(path(Ellipse::from_rect(inner))),
            };
            if let Some(shape) = shape.map(|shape| place * shape) {
                if let Some(inside) = style.inside {
                    pot.surface(shape.clone(), inside);
                }
                pot.line(shape, width, style.dashed);
            }
        }
        Kind::Line { from, to } => pot.line(shaft(*from, *to, None).0, width, style.dashed),
        Kind::Arrow { look, from, to, bend } => {
            let width = if *look == ArrowLook::Bold { width * 2.0 } else { width };
            let (body, before_from, before_to) = shaft(*from, *to, *bend);
            pot.line(body, width, style.dashed);
            pot.line(head(*to, before_to, width), width, false);
            if *look == ArrowLook::TwoHeads {
                pot.line(head(*from, before_from, width), width, false);
            }
        }
        Kind::Pen { highlighter: false, points } => pot.surface(pen_stroke(points, width), style.colour),
        Kind::Pen { highlighter: true, points } => {
            // one surface: where it crosses itself it is not darker
            let opacity = style.opacity * HIGHLIGHT;
            let path = pen_stroke(points, width * 4.0);
            pot.paints.push(Paint::Surface { path, colour: style.colour, opacity });
        }
        Kind::Text { look, text, block } => {
            let writing = writer.write_with(text, style.words, style.typeface, style.align);
            let on_ground = if style.colour.is_light() { INK_ON_LIGHT } else { WHITE };
            let (rect, place) = (around_zero(block.size), standing(block));
            match look {
                TextLook::Plain => pot.words(&writing, block, style.colour, None),
                TextLook::Outlined => pot.words(&writing, block, style.colour, Some(on_ground)),
                TextLook::Ground | TextLook::Rounded => {
                    let round = if *look == TextLook::Rounded { ROUND } else { 0.0 };
                    pot.surface(place * path(RoundedRect::from_rect(rect, round)), style.colour);
                    pot.words(&writing, block, on_ground, None);
                }
            }
        }
        Kind::Sign { sign, block } => {
            let side = block.size.width;
            let ink = if style.colour.is_light() { INK_ON_LIGHT } else { WHITE };
            if let Sign::Emoji(_) = sign {
                pot.words(&writer.write(&sign.text(), side * 0.9), block, style.colour, None);
            } else {
                let half = side / 2.0;
                // a bubble points to the lower left
                let tail = if matches!(sign, Sign::Bubble(_)) { side * 0.12 } else { half };
                let ground = RoundedRect::from_rect(around_zero(block.size), (half, half, half, tail));
                pot.surface(standing(block) * path(ground), style.colour);
                pot.words(&writer.write(&sign.text(), side / 2.0), block, ink, None);
            }
        }
        Kind::Hide { look: HideLook::Black, block } => {
            pot.surface(standing(block) * path(around_zero(block.size)), BLACK);
        }
        Kind::Hide { look, block } => {
            pot.paints.push(Paint::Hidden { look: *look, area: straight(block), grain: style.grain });
        }
        Kind::Stress { look: StressLook::Magnifier, block } => {
            let area = Ellipse::from_rect(straight(block));
            pot.paints.push(Paint::Larger { area });
            pot.paints.push(Paint::Line { path: path(area), width: 3.0, dashes: None, colour: WHITE, opacity: 1.0 });
        }
        // what lies around it is darkened by `veil`, once for all of them
        Kind::Stress { .. } => {}
        Kind::Picture { look, picture, block, flipped, tipped } => {
            let turn = |back: bool| if back { -1.0 } else { 1.0 };
            let place = standing(block) * Affine::scale_non_uniform(turn(*flipped), turn(*tipped));
            pot.picture(picture, place * into(around_zero(block.size)));
            if *look == PictureLook::Framed {
                let (path, opacity) = (standing(block) * path(around_zero(block.size)), style.opacity);
                pot.paints.push(Paint::Line { path, width: 1.0, dashes: None, colour: EDGE, opacity });
            }
        }
    }
    let shadowed = style.shadow || matches!(mark.kind, Kind::Picture { look: PictureLook::Shadow, .. });
    if shadowed {
        let mut all = shadow(&pot.paints, mark);
        all.append(&mut pot.paints);
        return all;
    }
    pot.paints
}

fn straight(block: &Block) -> Rect {
    Rect::from_center_size(block.middle, block.size)
}

/// A soft shadow: the same shapes a little lower, wider and paler each time. Lines and surfaces can both be painted so.
fn shadow(paints: &[Paint], mark: &Mark) -> Vec<Paint> {
    const LAYERS: [(f64, f64); 3] = [(10.0, 0.08), (6.0, 0.12), (2.0, 0.16)];
    let down = Affine::translate((0.0, 3.0));
    let mut all = Vec::new();
    for (wider, strength) in LAYERS {
        let opacity = strength * mark.style.opacity;
        for paint in paints {
            let (path, width) = match paint {
                Paint::Surface { path, .. } => (path.clone(), wider),
                Paint::Line { path, width, .. } => (path.clone(), width + wider),
                Paint::Picture { place, .. } => (*place * path(Rect::new(0.0, 0.0, 1.0, 1.0)), wider),
                Paint::Hidden { .. } | Paint::Larger { .. } => continue,
            };
            all.push(Paint::Line { path: down * path, width, dashes: None, colour: BLACK, opacity });
        }
    }
    all
}

/// Darkens the whole picture but the places that are stressed; `None` when there are none.
#[must_use]
pub fn veil<'a>(marks: impl IntoIterator<Item = &'a Mark>, whole: Rect) -> Option<Paint> {
    // a little beyond the picture, which cuts it: its edge would be half as dark on a screen with a scale of its own
    let mut veil = path(whole.inflate(1.0, 1.0));
    // one veil lies over everything, as dark as the darkest wants it
    let mut dark: Option<f64> = None;
    for mark in marks.into_iter().filter(|mark| !mark.hidden) {
        let Kind::Stress { look, block } = &mark.kind else { continue };
        let area = straight(block);
        let hole = match look {
            StressLook::DimRest => path(RoundedRect::from_rect(area, 6.0)),
            StressLook::DimRound => path(Ellipse::from_rect(area)),
            StressLook::Magnifier => continue,
        };
        dark = Some(dark.unwrap_or_default().max(mark.style.dark));
        // the other way round, so that it is cut out
        veil.extend(hole.reverse_subpaths());
    }
    dark.map(|opacity| Paint::Surface { path: veil, colour: DIM, opacity })
}

/// Whether a press at `at` is meant for this mark. A frame is taken by its line, a filled thing by its surface.
#[must_use]
pub fn is_at(mark: &Mark, at: Point, reach: f64) -> bool {
    if mark.hidden {
        return false;
    }
    let near = |path: &BezPath, width: f64| {
        path.segments().any(|segment| segment.nearest(at, FINE).distance_sq.sqrt() <= reach + width / 2.0)
    };
    let width = mark.style.line;
    match &mark.kind {
        Kind::Line { from, to } => near(&shaft(*from, *to, None).0, width),
        Kind::Arrow { from, to, bend, .. } => near(&shaft(*from, *to, *bend).0, width),
        Kind::Pen { highlighter, points } => {
            let mut path = BezPath::new();
            path.extend(points.iter().enumerate().map(|(i, point)| match i {
                0 => PathEl::MoveTo(*point),
                _ => PathEl::LineTo(*point),
            }));
            let width = if *highlighter { width * 4.0 } else { width };
            near(&path, width) || points.first().is_some_and(|point| point.distance(at) <= reach + width / 2.0)
        }
        Kind::Shape { look, block } if *look != ShapeLook::Filled && mark.style.inside.is_none() => {
            let rect = around_zero(block.size);
            let line = if *look == ShapeLook::Ellipse { path(Ellipse::from_rect(rect)) } else { path(rect) };
            near(&(standing(block) * line), width)
        }
        _ => mark.block().is_some_and(|block| {
            let inside = block.inside_out(at);
            inside.x.abs() <= block.size.width / 2.0 + reach && inside.y.abs() <= block.size.height / 2.0 + reach
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::super::mark::{block_between, Style};
    use super::*;

    /// Every letter is a square.
    pub struct Squares;

    impl Writer for Squares {
        fn write(&self, text: &str, height: f64) -> Writing {
            let count = f64::from(u32::try_from(text.chars().count()).unwrap());
            let size = Size::new(count * height, height);
            Writing { letters: path(size.to_rect()), pictures: Vec::new(), size }
        }
    }

    fn mark(kind: Kind) -> Mark {
        Mark::new(kind, Style::default())
    }

    fn shape(look: ShapeLook) -> Mark {
        mark(Kind::Shape { look, block: block_between(Point::new(100.0, 100.0), Point::new(300.0, 200.0)) })
    }

    #[test]
    fn a_frame_is_taken_by_its_line_and_a_filled_one_everywhere() {
        let (middle, edge) = (Point::new(200.0, 150.0), Point::new(200.0, 101.0));
        assert!(!is_at(&shape(ShapeLook::Box), middle, 4.0) && is_at(&shape(ShapeLook::Box), edge, 4.0));
        assert!(is_at(&shape(ShapeLook::Filled), middle, 4.0));
        // the corner of the rectangle is not on the ellipse
        let corner = Point::new(102.0, 102.0);
        assert!(!is_at(&shape(ShapeLook::Ellipse), corner, 4.0) && is_at(&shape(ShapeLook::Box), corner, 4.0));
    }

    #[test]
    fn a_shape_with_a_colour_inside_is_painted_below_its_line_and_taken_everywhere() {
        let mut shape = shape(ShapeLook::Rounded);
        assert!(!is_at(&shape, Point::new(200.0, 150.0), 3.0));
        let inside = Colour([1, 2, 3]);
        shape.style.inside = Some(inside);
        assert!(is_at(&shape, Point::new(200.0, 150.0), 3.0));
        let made = paints(&shape, &Squares);
        assert!(
            matches!(&made[..], [Paint::Surface { colour, .. }, Paint::Line { .. }] if *colour == inside),
            "{made:?}"
        );
    }

    #[test]
    fn a_turned_mark_is_taken_where_it_is_seen() {
        let mut filled = shape(ShapeLook::Filled);
        let block = filled.block().unwrap();
        filled = filled.with_block(Block { angle: std::f64::consts::FRAC_PI_2, ..block });
        // it stands upright now: 100 wide and 200 high around the same middle
        assert!(is_at(&filled, Point::new(200.0, 240.0), 0.0) && !is_at(&filled, Point::new(290.0, 150.0), 0.0));
    }

    #[test]
    fn a_curved_arrow_goes_through_its_bend() {
        let (from, to, bend) = (Point::new(0.0, 0.0), Point::new(100.0, 0.0), Point::new(50.0, 40.0));
        let arrow = mark(Kind::Arrow { look: ArrowLook::Curved, from, to, bend: Some(bend) });
        assert!(is_at(&arrow, bend, 1.0) && !is_at(&arrow, Point::new(50.0, 0.0), 1.0));
    }

    #[test]
    fn a_highlighter_that_crosses_itself_is_one_surface() {
        let points = [(0.0, 0.0), (80.0, 80.0), (80.0, 0.0), (0.0, 80.0)].map(Point::from).to_vec();
        let drawn = paints(&mark(Kind::Pen { highlighter: true, points }), &Squares);
        assert!(matches!(drawn.as_slice(), [Paint::Surface { opacity, .. }] if (*opacity - HIGHLIGHT).abs() < 1e-9));
    }

    #[test]
    fn a_dot_of_the_pen_is_seen() {
        let dot = mark(Kind::Pen { highlighter: false, points: vec![Point::new(5.0, 5.0)] });
        let paints = paints(&dot, &Squares);
        assert!(matches!(paints.as_slice(), [Paint::Surface { path, .. }] if path.area().abs() > 1.0));
    }

    #[test]
    fn stressed_places_are_cut_out_of_one_veil() {
        let whole = Rect::new(0.0, 0.0, 400.0, 300.0);
        let stress =
            |look, a: (f64, f64), b: (f64, f64)| mark(Kind::Stress { look, block: block_between(a.into(), b.into()) });
        let marks = [
            stress(StressLook::DimRest, (10.0, 10.0), (110.0, 60.0)),
            stress(StressLook::DimRound, (200.0, 100.0), (300.0, 200.0)),
        ];
        let Some(Paint::Surface { path, .. }) = veil(&marks, whole) else { panic!("there is no veil") };
        let dark = |x: f64, y: f64| path.winding(Point::new(x, y)) != 0;
        assert!(dark(5.0, 5.0) && dark(150.0, 150.0) && !dark(60.0, 30.0) && !dark(250.0, 150.0));
        assert!(veil(&[shape(ShapeLook::Box)], whole).is_none());
    }

    #[test]
    fn what_is_hidden_is_neither_painted_nor_taken() {
        let mut hidden = shape(ShapeLook::Filled);
        hidden.hidden = true;
        assert!(paints(&hidden, &Squares).is_empty() && !is_at(&hidden, Point::new(200.0, 150.0), 9.0));
    }

    #[test]
    fn a_shadow_lies_below_its_mark() {
        let mut shaded = shape(ShapeLook::Box);
        shaded.style.shadow = true;
        let paints = paints(&shaded, &Squares);
        assert!(paints.len() > 1);
        assert!(matches!(paints.last(), Some(Paint::Line { colour, .. }) if *colour == shaded.style.colour));
    }
}

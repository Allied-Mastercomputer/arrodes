//! Draws marks over a picture on the screen the way they will be in the saved file.

use std::sync::Arc;

use allied_gpui::Look;
use arrodes_core::area::Area;
use arrodes_core::markup::{Document, Ink, Mark, Shape, BLUR_BLOCK, LETTERS};
use gpui_kit::{canvas, div, img, App, FontWeight, Hsla, IntoElement, ParentElement, PathBuilder, RenderImage, Styled};

use super::place::View;
use super::support::to_image;

/// The colour of a mark. It is part of the picture, so it comes from the mark and not from the theme.
pub fn color(ink: Ink) -> Hsla {
    gpui_kit::Rgba::try_from(format!("#{:06x}", ink.rgb()).as_str()).unwrap_or_default().into()
}

/// The hidden places of a document, kept until its marks change: making the blocks takes a while.
#[derive(Default)]
pub struct Hidden {
    marks: usize,
    patches: Vec<(Area, Arc<RenderImage>)>,
}

impl Hidden {
    pub fn follow(&mut self, document: &Document) {
        if self.marks == document.marks().len() && self.patches.len() == blurs(document).count() {
            return;
        }
        self.marks = document.marks().len();
        let picture = &document.shot().picture;
        self.patches = blurs(document)
            .filter_map(|mark| {
                let area = mark.area().within(picture.bounds())?;
                let mut patch = picture.crop(area)?;
                patch.pixelate(patch.bounds(), BLUR_BLOCK);
                Some((area, to_image(&patch)))
            })
            .collect();
    }

    pub fn draw(&self, view: View) -> impl Iterator<Item = impl IntoElement> + '_ {
        self.patches.iter().map(move |(area, image)| {
            let bounds = view.bounds(*area);
            img(image.clone())
                .absolute()
                .left(bounds.origin.x)
                .top(bounds.origin.y)
                .w(bounds.size.width)
                .h(bounds.size.height)
        })
    }
}

fn blurs(document: &Document) -> impl Iterator<Item = &Mark> {
    document.marks().iter().filter(|mark| mark.shape == Shape::Blur)
}

/// Lines, arrows, boxes and texts. A place that is just being hidden is shown as a shade.
pub fn draw(marks: Vec<Mark>, view: View, cx: &App) -> impl IntoElement {
    let look = Look::of(cx);
    let texts: Vec<_> = marks
        .iter()
        .filter_map(|mark| {
            let Shape::Text(text) = &mark.shape else { return None };
            let place = view.to_window(mark.from);
            #[allow(clippy::cast_precision_loss, reason = "letters are a few dozen pixels high")]
            let size = view.length(mark.weight.text() as f32);
            let line = div().absolute().left(place.x).top(place.y).whitespace_nowrap().text_size(size);
            Some(
                line.font_family(LETTERS)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color(mark.ink))
                    .child(text.clone()),
            )
        })
        .collect();
    let shades: Vec<_> = marks
        .iter()
        .filter(|mark| mark.shape == Shape::Blur)
        .map(|mark| {
            let bounds = view.bounds(mark.area());
            let shade = div().absolute().left(bounds.origin.x).top(bounds.origin.y);
            shade.w(bounds.size.width).h(bounds.size.height).bg(look.color.surface_scrim)
        })
        .collect();
    let strokes = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            for mark in &marks {
                for (from, to) in mark.strokes() {
                    let mut path = PathBuilder::stroke(view.length(mark.weight.line()));
                    path.move_to(view.to_window(from) + bounds.origin);
                    path.line_to(view.to_window(to) + bounds.origin);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color(mark.ink));
                    }
                }
            }
        },
    );
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .children(shades)
        .child(strokes.absolute().top_0().left_0().size_full())
        .children(texts)
}

//! The picture of the editor: how it lies in the window, and the frames on it that are pulled with the mouse.

use allied_gpui::{
    Button, Icon, Look, MarkHandles, Segmented, SelectionFrame, Skeleton, Styling, Tone, WindowBar, WindowStage,
};
use arrodes_core::project::{Cut, Happening};
use gpui_kit::{
    canvas, div, img, AnyElement, App, Bounds, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, Pixels, Point, Styled, Window,
};
use kurbo::{Rect, Vec2};

use super::{Chosen, EditorScreen, Hold, RATIOS};
use crate::screens::draw::{begins_anew, new_frame, pull_frame};
use crate::screens::ink;
use crate::screens::place::View;
use crate::screens::support::{act, change, hint};
use crate::words::Words;

fn part(at: f64, whole: f64) -> f64 {
    (at / whole.max(1.0)).clamp(0.0, 1.0)
}

/// A frame made to have a fixed shape, inside of the picture.
fn shaped(frame: Rect, ratio: Option<f64>, whole: Rect) -> Rect {
    let Some(ratio) = ratio else { return frame };
    let width = frame.width().min(whole.width()).min(whole.height() * ratio);
    let height = width / ratio;
    let left = frame.x0.clamp(whole.x0, (whole.x1 - width).max(whole.x0));
    let top = frame.y0.clamp(whole.y0, (whole.y1 - height).max(whole.y0));
    Rect::new(left, top, left + width, top + height)
}

/// What is seen of `seen` when it is looked at so closely around a point. It never leaves the picture.
fn looked_at(seen: Rect, middle: kurbo::Point, scale: f64) -> Rect {
    let (width, height) = (seen.width() / scale.max(1.0), seen.height() / scale.max(1.0));
    let left = (middle.x - width / 2.0).clamp(seen.x0, seen.x1 - width);
    let top = (middle.y - height / 2.0).clamp(seen.y0, seen.y1 - height);
    Rect::new(left, top, left + width, top + height)
}

impl EditorScreen {
    /// All of the recording, in its own pixels.
    fn whole(&self) -> Rect {
        let size = self.film.as_ref().map_or((16, 9), |film| (film.project.width, film.project.height));
        Rect::new(0.0, 0.0, f64::from(size.0), f64::from(size.1))
    }

    /// What is seen of the recording, and how it lies in the window.
    fn picture_view(&self) -> (Rect, View) {
        let whole = self.whole();
        let cut = self.film.as_ref().and_then(|film| film.project.edit.cut).filter(|_| self.crop.is_none());
        let seen = cut.map_or(whole, |cut| {
            let (left, top) = (cut.left * whole.width(), cut.top * whole.height());
            Rect::new(left, top, left + cut.width * whole.width(), top + cut.height * whole.height())
        });
        (seen, View::fitted(seen, self.room.size, 1.0))
    }

    /// Whether it is known where the mouse was; in a video from elsewhere nobody noted it.
    pub(super) fn knows_presses(&self) -> bool {
        let pressed =
            |film: &super::Film| film.events.iter().any(|event| matches!(event.what, Happening::Press { .. }));
        self.film.as_ref().is_some_and(pressed)
    }

    /// Whether anything is known of the mouse.
    pub(super) fn knows_mouse(&self) -> bool {
        self.film.as_ref().is_some_and(|film| {
            film.events.iter().any(|event| matches!(event.what, Happening::Pointer { .. } | Happening::Press { .. }))
        })
    }

    /// Whether the recording itself is seen and not the video that is made of it: while a frame on it is chosen, which would lie
    /// elsewhere in a picture that was moved or made larger.
    pub(super) fn shows_recording(&self) -> bool {
        self.crop.is_some()
            || match self.chosen {
                Some(Chosen::Veil(_)) => true,
                Some(Chosen::Zoom(i)) => self.look_of(i).is_some(),
                _ => false,
            }
    }

    /// The middle a zoom looks at, in parts of the recording; nothing while it follows the mouse.
    fn look_of(&self, i: usize) -> Option<(f64, f64)> {
        let zoom = self.film.as_ref()?.project.edit.zooms.get(i)?;
        zoom.middle.or_else(|| (!self.knows_mouse()).then_some((0.5, 0.5)))
    }

    /// The frame of what a zoom shows.
    fn look_frame(&self, i: usize) -> Option<Rect> {
        let (middle, scale) = (self.look_of(i)?, self.film.as_ref()?.project.edit.zooms.get(i)?.scale);
        let (seen, _) = self.picture_view();
        let whole = self.whole();
        Some(looked_at(seen, kurbo::Point::new(middle.0 * whole.width(), middle.1 * whole.height()), scale))
    }

    /// The frame of a hidden place.
    fn spot_frame(&self, i: usize) -> Option<Rect> {
        let (veil, whole) = (self.film.as_ref()?.project.edit.veils.get(i)?, self.whole());
        let (left, top) = (veil.left * whole.width(), veil.top * whole.height());
        Some(Rect::new(left, top, left + veil.width * whole.width(), top + veil.height * whole.height()))
    }

    /// A place in the window, in pixels of the recording.
    fn point_at(&self, place: Point<Pixels>) -> kurbo::Point {
        let (x, y) = self.picture_view().1.to_picture(place - self.room.origin);
        kurbo::Point::new(f64::from(x), f64::from(y))
    }

    /// How far the mouse went, in pixels of the recording.
    fn way(&self, from: Point<Pixels>, to: Point<Pixels>) -> Vec2 {
        let (way, zoom) = (to - from, self.picture_view().1.zoom);
        Vec2::new(f64::from(f32::from(way.x) / zoom), f64::from(f32::from(way.y) / zoom))
    }

    fn press_picture(&mut self, event: &MouseDownEvent, cx: &mut Context<'_, Self>) {
        let (from, at) = (event.position, self.point_at(event.position));
        if let Some(before) = self.crop {
            self.hold = Some(if begins_anew(before, at, self.picture_view().0) {
                Hold::NewFrame { from }
            } else {
                Hold::Frame { side: None, from, before }
            });
            return;
        }
        match self.chosen {
            Some(Chosen::Veil(i)) => {
                if let Some(before) = self.spot_frame(i).filter(|frame| frame.contains(at)) {
                    self.step();
                    self.hold = Some(Hold::Spot { veil: i, side: None, from, before });
                }
            }
            Some(Chosen::Zoom(i)) => {
                let Some(frame) = self.look_frame(i) else { return };
                self.step();
                let whole = self.whole();
                let of = |at: kurbo::Point| (part(at.x, whole.width()), part(at.y, whole.height()));
                // beside the frame the press says where to look, on it the frame is taken hold of where it stands
                let before = of(if frame.contains(at) { frame.center() } else { at });
                self.change_on(|edit| edit.zooms[i].middle = Some(before), cx);
                self.hold = Some(Hold::Look { zoom: i, from, before });
            }
            Some(Chosen::Text(i)) => {
                let Some(before) = self.film.as_ref().and_then(|film| film.project.edit.texts.get(i)) else { return };
                let before = before.middle;
                self.step();
                self.hold = Some(Hold::Words { text: i, from, before });
            }
            // with nothing of it in hand, a press plays and stops, as on every video
            _ => self.toggle_play(cx),
        }
        cx.notify();
    }

    /// What is held on the picture follows the mouse.
    pub(super) fn move_to(&mut self, event: &MouseMoveEvent, cx: &mut Context<'_, Self>) {
        let whole = self.whole();
        match self.hold {
            // the timeline tells by itself how far its blocks and its line were pulled
            None | Some(Hold::Line | Hold::Block { .. }) => {}
            Some(Hold::Spot { veil, side, from, before }) => {
                let frame = pull_frame(before, side, self.way(from, event.position), 0, whole);
                self.change_on(
                    |edit| {
                        if let Some(veil) = edit.veils.get_mut(veil) {
                            (veil.left, veil.top) = (part(frame.x0, whole.width()), part(frame.y0, whole.height()));
                            veil.width = part(frame.width(), whole.width());
                            veil.height = part(frame.height(), whole.height());
                        }
                    },
                    cx,
                );
            }
            Some(Hold::Look { zoom, from, before }) => {
                let way = self.way(from, event.position);
                let middle = kurbo::Point::new(before.0 * whole.width() + way.x, before.1 * whole.height() + way.y);
                let scale =
                    self.film.as_ref().and_then(|film| film.project.edit.zooms.get(zoom)).map(|zoom| zoom.scale);
                let Some(scale) = scale else { return };
                let middle = looked_at(self.picture_view().0, middle, scale).center();
                let middle = (part(middle.x, whole.width()), part(middle.y, whole.height()));
                self.change_on(|edit| edit.zooms[zoom].middle = Some(middle), cx);
            }
            Some(Hold::Words { text, from, before }) => {
                // it stands in the finished video, of which all is seen here
                let (seen, way) = (self.picture_view().0, self.way(from, event.position));
                let middle = (
                    (before.0 + way.x / seen.width().max(1.0)).clamp(0.0, 1.0),
                    (before.1 + way.y / seen.height().max(1.0)).clamp(0.0, 1.0),
                );
                self.change_on(
                    |edit| {
                        if let Some(text) = edit.texts.get_mut(text) {
                            text.middle = middle;
                        }
                    },
                    cx,
                );
            }
            Some(Hold::Frame { side, from, before }) => {
                let (seen, way) = (self.picture_view().0, self.way(from, event.position));
                self.crop = Some(shaped(pull_frame(before, side, way, 0, seen), RATIOS[self.ratio], seen));
                cx.notify();
            }
            Some(Hold::NewFrame { from }) => {
                let (from, to) = (self.point_at(from), self.point_at(event.position));
                if let Some(frame) = new_frame(from, to, RATIOS[self.ratio], self.picture_view().0) {
                    self.crop = Some(frame);
                    cx.notify();
                }
            }
        }
    }

    // ---- the frame of the whole video ----

    pub(super) fn begin_crop(&mut self, cx: &mut Context<'_, Self>) {
        let Some(film) = &self.film else { return };
        let (width, height) = (f64::from(film.project.width), f64::from(film.project.height));
        let cut = film.project.edit.cut.unwrap_or(Cut { left: 0.0, top: 0.0, width: 1.0, height: 1.0 });
        let (left, top) = (cut.left * width, cut.top * height);
        self.crop = Some(Rect::new(left, top, left + cut.width * width, top + cut.height * height));
        (self.ratio, self.playing, self.sound) = (0, None, None);
        self.show(cx);
        cx.notify();
    }

    pub(super) fn end_crop(&mut self, agreed: bool, cx: &mut Context<'_, Self>) {
        let (frame, whole) = (self.crop.take().filter(|_| agreed), self.whole());
        if let Some(frame) = frame {
            let all = frame.width() > whole.width() - 1.0 && frame.height() > whole.height() - 1.0;
            let cut = Cut {
                left: frame.x0 / whole.width(),
                top: frame.y0 / whole.height(),
                width: frame.width() / whole.width(),
                height: frame.height() / whole.height(),
            };
            self.change(|edit| edit.cut = (!all).then_some(cut), cx);
        } else {
            self.show(cx);
        }
        cx.notify();
    }

    /// The handles around a frame, which take hold of it with `hold`.
    fn handles(
        id: &'static str,
        place: Bounds<Pixels>,
        moving: bool,
        hold: impl Fn(&mut Self, usize, Point<Pixels>) + 'static,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let screen = cx.weak_entity();
        MarkHandles::sides(id, place, move |grab, _, cx| {
            let (side, from) = (grab.handle, grab.press.position);
            let _ = screen.update(cx, |screen: &mut Self, _| hold(screen, side, from));
        })
        .moving(moving)
        .into_any_element()
    }

    pub(super) fn stage(&self, cx: &Context<'_, Self>) -> WindowStage {
        let (seen, view) = self.picture_view();
        let shown = ink::bounds(view, seen);
        let screen = cx.weak_entity();
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                if screen.room != bounds {
                    screen.room = bounds;
                    let screen = cx.weak_entity();
                    cx.defer(move |cx| drop(screen.update(cx, |_, cx| cx.notify())));
                }
            });
        };
        let picture = self.picture.clone().map(|picture| {
            img(picture).absolute().left(shown.origin.x).top(shown.origin.y).w(shown.size.width).h(shown.size.height)
        });
        // what lies on the picture ends with it; the handles stand on its edge and are seen whole
        let (mut over, mut handles): (Vec<AnyElement>, Vec<AnyElement>) = (Vec::new(), Vec::new());
        if let Some(frame) = self.crop {
            let place = ink::bounds(view, frame);
            over.push(SelectionFrame::new(place).shade().into_any_element());
            let hold = move |screen: &mut Self, side, from| {
                screen.hold = Some(Hold::Frame { side: Some(side), from, before: frame });
            };
            handles.push(Self::handles("crop", place, false, hold, cx));
        } else if let Some(Chosen::Veil(i)) = self.chosen {
            if let Some(frame) = self.spot_frame(i) {
                let moving = matches!(self.hold, Some(Hold::Spot { .. }));
                let hold = move |screen: &mut Self, side, from| {
                    screen.step();
                    screen.hold = Some(Hold::Spot { veil: i, side: Some(side), from, before: frame });
                };
                handles.push(Self::handles("spot", ink::bounds(view, frame), moving, hold, cx));
            }
        } else if let Some(Chosen::Zoom(i)) = self.chosen {
            let frame = self.look_frame(i).map(|frame| SelectionFrame::new(ink::bounds(view, frame)).shade());
            over.extend(frame.map(IntoElement::into_any_element));
        }
        let press = cx.listener(|screen: &mut Self, event: &MouseDownEvent, _, cx| screen.press_picture(event, cx));
        WindowStage::new(
            div()
                .id("film")
                .relative()
                .size_full()
                .on_mouse_down(MouseButton::Left, press)
                .child(canvas(measure, |_, (), _, _| {}).absolute().top_0().left_0().size_full())
                .child(div().absolute().top_0().left_0().size_full().overflow_hidden().children(picture).children(over))
                .children(self.film.is_none().then(|| {
                    let calm = !self.studio.read(cx).system().own_windows.wants_motion();
                    div().absolute().top_0().left_0().size_full().child(Skeleton::new().calm(calm))
                }))
                .children(handles),
        )
    }

    pub(super) fn crop_bars(&self, frame: Rect, words: Words, cx: &Context<'_, Self>) -> (WindowBar, WindowBar) {
        let look = Look::of(cx);
        let shapes = Segmented::new(
            "ratio",
            [words.free(), "16:9", "4:3", "1:1", "9:16"],
            self.ratio,
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                screen.ratio = *chosen;
                let (seen, _) = screen.picture_view();
                screen.crop = screen.crop.map(|frame| shaped(frame, RATIOS[*chosen], seen));
                cx.notify();
            }),
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "the size of a picture")]
        let size = words.size(frame.width().round() as u32, frame.height().round() as u32);
        let above = WindowBar::top()
            .child(div().text(&look.text.label_13_strong).child(words.crop_the_video()))
            .child(hint(size, cx))
            .child(hint(words.how_to_crop_the_video(), cx))
            .end(shapes);
        let whole = act(cx, |screen: &mut Self, _, cx| {
            let (seen, _) = screen.picture_view();
            (screen.crop, screen.ratio) = (Some(seen), 0);
            cx.notify();
        });
        let cancel = act(cx, |screen: &mut Self, _, cx| screen.end_crop(false, cx));
        let agree = act(cx, |screen: &mut Self, _, cx| screen.end_crop(true, cx));
        let whole = Button::new("whole", words.whole_picture()).icon(Icon::RotateCcw).tone(Tone::Ghost).on_click(whole);
        let below = WindowBar::bottom()
            .child(whole)
            .end(Button::new("cancel", words.cancel()).tone(Tone::Secondary).on_click(cancel))
            .end(Button::new("agree", words.crop_it()).icon(Icon::Check).tone(Tone::Accent).on_click(agree));
        (above, below)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEEN: Rect = Rect::new(0.0, 0.0, 1600.0, 900.0);

    #[test]
    fn a_closer_look_stays_in_the_picture() {
        assert_eq!(looked_at(SEEN, kurbo::Point::new(800.0, 450.0), 2.0), Rect::new(400.0, 225.0, 1200.0, 675.0));
        assert_eq!(looked_at(SEEN, kurbo::Point::new(0.0, 900.0), 2.0), Rect::new(0.0, 450.0, 800.0, 900.0));
    }

    #[test]
    fn a_fixed_shape_fits_into_the_picture() {
        let frame = shaped(SEEN, Some(1.0), SEEN);
        assert!((frame.width() - 900.0).abs() < 1e-9 && (frame.height() - 900.0).abs() < 1e-9);
    }
}

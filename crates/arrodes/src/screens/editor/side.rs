//! The panel at the right of the editor: what can be changed about the chosen part, the camera, the keys, the zooms, the sound and
//! the hidden places.

use allied_gpui::{
    Button, ChipGroup, Icon, Look, OptionList, OptionRow, PanelSide, PlacePicker, Segmented, SliderRow, Styling,
    Switch, Tone, WindowPanel,
};
use arrodes_core::camera::FaceShape;
use arrodes_core::project::{Edit, FacePart, Happening, Stretch, Zoom};
use arrodes_core::settings::{KeysLook, KeysPlace};
use gpui_kit::{
    div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
};

use super::{Chosen, EditorScreen, Page, PAGES};
use crate::screens::support::{act, change, hint};
use crate::words::Words;

const SPEEDS: [f64; 5] = [0.5, 1.0, 1.5, 2.0, 4.0];
const SCALES: [f64; 3] = [1.5, 2.0, 3.0];
/// A new zoom, or one that was made from a click, lasts so long, and begins a little before the click.
const ZOOMED: u64 = 3000;
const BEFORE: u64 = 500;
/// The nine places of the face, as parts of the video.
const PLACES: [f64; 3] = [0.11, 0.5, 0.89];
/// The face is between a twentieth and half of the width of the video.
const WIDTHS: (f64, f64) = (0.05, 0.5);

/// Zooms at every click. Clicks that follow each other closely share one.
fn at_every_click(events: impl Iterator<Item = u64>, length: u64) -> Vec<Zoom> {
    let mut zooms: Vec<Zoom> = Vec::new();
    for at in events {
        let when = Stretch { from: at.saturating_sub(BEFORE), to: (at + ZOOMED - BEFORE).min(length) };
        match zooms.last_mut() {
            Some(last) if last.when.to >= when.from => last.when.to = when.to,
            _ => zooms.push(Zoom { when, scale: 2.0, middle: None }),
        }
    }
    zooms
}

impl EditorScreen {
    fn section(title: &'static str, content: impl IntoElement, cx: &Context<'_, Self>) -> AnyElement {
        let look = Look::of(cx);
        div()
            .flex()
            .flex_col()
            .gap(look.density.row_gap)
            .child(div().text(&look.text.label_13_strong).child(title))
            .child(content)
            .into_any_element()
    }

    fn flag(
        &self,
        id: &'static str,
        name: &'static str,
        on: bool,
        set: impl Fn(&mut Edit, bool) + 'static,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let flip = change(cx, move |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.change(|edit| set(edit, on), cx);
        });
        OptionList::new([OptionRow::new(name, Switch::new(id, on, flip))]).into_any_element()
    }

    fn press(
        id: &'static str,
        icon: Icon,
        name: &'static str,
        act: fn(&mut Self, &mut Context<'_, Self>),
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let act = self::act(cx, move |screen: &mut Self, _, cx| act(screen, cx));
        Button::new(id, name).tone(Tone::Secondary).icon(icon).on_click(act).into_any_element()
    }

    pub(super) fn side_panel(&self, words: Words, cx: &Context<'_, Self>) -> WindowPanel {
        let look = Look::of(cx);
        let panel = WindowPanel::new(PanelSide::End);
        let Some(film) = &self.film else { return panel };
        let edit = &film.project.edit;
        let tabs = Segmented::new(
            "about",
            [words.webcam(), words.keys_short(), words.zoom(), words.sound(), words.hide()],
            PAGES.iter().position(|page| *page == self.page).unwrap_or_default(),
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                (screen.page, screen.chosen) = (PAGES[*chosen], None);
                cx.notify();
            }),
        )
        .fill();
        let rows = if let Some(Chosen::Clip(i)) = self.chosen {
            self.clip_page(edit, i, words, cx)
        } else {
            match self.page {
                Page::Camera => self.camera_page(edit, film.has_camera, words, cx),
                Page::Keys => vec![
                    self.keys_look(edit, words, cx),
                    self.flag("keys", words.keys(), edit.keys, |edit, on| edit.keys = on, cx),
                    self.flag("clicks", words.clicks(), edit.clicks, |edit, on| edit.clicks = on, cx),
                ],
                Page::Zoom => self.zoom_page(edit, words, cx),
                Page::Sound => vec![
                    self.volume("mic", words.microphone(), edit.microphone, |edit, to| edit.microphone = to, cx),
                    self.volume("system", words.system_sound(), edit.system, |edit, to| edit.system = to, cx),
                ],
                Page::Hide => {
                    let mut rows = vec![hint(words.hide_by_dragging(), cx).into_any_element()];
                    if matches!(self.chosen, Some(Chosen::Veil(_))) {
                        rows.push(Self::press("remove", Icon::Trash, words.remove(), Self::remove_chosen, cx));
                    }
                    rows
                }
            }
        };
        panel.child(tabs).child(
            div()
                .id("editor-page")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap(look.density.region_gap)
                .children(rows),
        )
    }

    /// How the keys look, and where they stand.
    fn keys_look(&self, edit: &Edit, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        const LOOKS: [KeysLook; 3] = [KeysLook::Filled, KeysLook::Caps, KeysLook::Plate];
        const PLACES: [KeysPlace; 3] = [KeysPlace::Left, KeysPlace::Center, KeysPlace::Right];
        let look = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let look = LOOKS[*to];
            screen.change(|edit| edit.keys_look = look, cx);
        });
        let place = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let place = PLACES[*to];
            screen.change(|edit| edit.keys_place = place, cx);
        });
        let chosen = LOOKS.iter().position(|look| *look == edit.keys_look).unwrap_or_default();
        let stands = PLACES.iter().position(|place| *place == edit.keys_place).unwrap_or(1);
        let looks =
            ChipGroup::new("keys-look", [words.keys_filled(), words.keys_caps(), words.keys_plate()], chosen, look);
        let places =
            ChipGroup::new("keys-place", [words.at_left(), words.at_middle(), words.at_right()], stands, place);
        div()
            .flex()
            .flex_col()
            .gap(Look::of(cx).density.region_gap)
            .child(Self::section(words.look(), looks, cx))
            .child(Self::section(words.place(), places, cx))
            .into_any_element()
    }

    fn clip_page(&self, edit: &Edit, clip: usize, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let now = edit.clips.get(clip).map_or(1.0, |clip| clip.speed);
        let chosen = SPEEDS.iter().position(|speed| (speed - now).abs() < 0.01).unwrap_or(1);
        let pick = change(cx, move |screen: &mut Self, to: &usize, _, cx| {
            let speed = SPEEDS[*to];
            screen.change(
                |edit| {
                    if let Some(clip) = edit.clips.get_mut(clip) {
                        clip.speed = speed;
                    }
                },
                cx,
            );
        });
        let speeds = ChipGroup::new("speed", SPEEDS.map(|speed| format!("{speed}×")), chosen, pick);
        let mut rows = vec![
            Self::section(words.speed(), speeds, cx),
            hint(words.fast_is_silent(), cx).into_any_element(),
            Self::press("cut", Icon::Cut, words.cut_at_line(), Self::cut_here, cx),
        ];
        if edit.clips.len() > 1 {
            rows.push(Self::press("remove", Icon::Trash, words.remove_this_part(), Self::remove_chosen, cx));
        }
        rows
    }

    /// The part of the face that is chosen, else the one at the red line.
    fn face_here(&self, edit: &Edit) -> Option<usize> {
        if let Some(Chosen::Face(i)) = self.chosen {
            return Some(i).filter(|i| *i < edit.faces.len());
        }
        let source = self.source();
        edit.faces.iter().position(|face| face.when.holds(source))
    }

    fn change_face(&mut self, change: impl Fn(&mut FacePart), cx: &mut Context<'_, Self>) {
        let Some(here) = self.film.as_ref().and_then(|film| self.face_here(&film.project.edit)) else { return };
        self.change(|edit| change(&mut edit.faces[here]), cx);
    }

    /// From here on the face can stand elsewhere.
    fn split_face(&mut self, cx: &mut Context<'_, Self>) {
        let source = self.source();
        let Some(here) = self.film.as_ref().and_then(|film| self.face_here(&film.project.edit)) else { return };
        self.change(
            |edit| {
                let face = edit.faces[here];
                if face.when.from < source && source < face.when.to {
                    edit.faces[here].when.to = source;
                    let when = Stretch { from: source, to: face.when.to };
                    edit.faces.insert(here + 1, FacePart { when, ..face });
                }
            },
            cx,
        );
        self.chosen = Some(Chosen::Face(here + 1));
    }

    fn camera_page(&self, edit: &Edit, has: bool, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        const SHAPES: [FaceShape; 3] = [FaceShape::Round, FaceShape::Square, FaceShape::Wide];
        if !has {
            return vec![hint(words.no_camera_recorded(), cx).into_any_element()];
        }
        let Some(face) = self.face_here(edit).map(|i| edit.faces[i]) else {
            return vec![hint(words.no_face_here(), cx).into_any_element()];
        };
        let show = change(cx, |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.change_face(|face| face.shown = on, cx);
        });
        let near = |at: f64| {
            let far = |i: &usize| (PLACES[*i] - at).abs();
            (0..3usize).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or_default()
        };
        let place = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let middle = (PLACES[*to % 3], PLACES[(*to / 3).min(2)]);
            screen.change_face(|face| face.middle = middle, cx);
        });
        let shape = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let shape = SHAPES[*to];
            screen.change(|edit| edit.face_look.shape = shape, cx);
        });
        let shapes = SHAPES.iter().position(|shape| *shape == edit.face_look.shape).unwrap_or_default();
        let size = change(cx, |screen: &mut Self, to: &f32, _, cx| {
            let width = WIDTHS.0 + f64::from(*to) * (WIDTHS.1 - WIDTHS.0);
            screen.change_face(|face| face.width = width, cx);
        });
        #[allow(clippy::cast_possible_truncation, reason = "a part between 0 and 1")]
        let width = ((face.width - WIDTHS.0) / (WIDTHS.1 - WIDTHS.0)) as f32;
        let shown = OptionRow::new(words.show_in_this_part(), Switch::new("shown", face.shown, show));
        vec![
            OptionList::new([shown]).into_any_element(),
            Self::section(
                words.place(),
                PlacePicker::new("face-place", near(face.middle.1) * 3 + near(face.middle.0), place),
                cx,
            ),
            SliderRow::new("face-size", words.size_of_it(), format!("{:.0} %", face.width * 100.0), width, size)
                .into_any_element(),
            Self::section(
                words.shape(),
                ChipGroup::new("face-shape", [words.round(), words.square(), words.wide()], shapes, shape),
                cx,
            ),
            self.flag(
                "mirrored",
                words.mirrored(),
                edit.face_look.mirrored,
                |edit, on| edit.face_look.mirrored = on,
                cx,
            ),
            Self::press("split-face", Icon::Cut, words.from_here_on(), Self::split_face, cx),
        ]
    }

    fn add_zoom(&mut self, cx: &mut Context<'_, Self>) {
        let source = self.source();
        let Some(length) = self.film.as_ref().map(|film| film.project.length) else { return };
        let when = Stretch { from: source, to: (source + ZOOMED).min(length) };
        self.change(|edit| edit.zooms.push(Zoom { when, scale: 2.0, middle: None }), cx);
        let last = self.film.as_ref().map(|film| film.project.edit.zooms.len() - 1);
        self.chosen = last.map(Chosen::Zoom);
    }

    fn zoom_at_clicks(&mut self, cx: &mut Context<'_, Self>) {
        let Some(film) = &self.film else { return };
        let presses = film.events.iter().filter(|e| matches!(e.what, Happening::Press { .. })).map(|event| event.at);
        let zooms = at_every_click(presses, film.project.length);
        self.change(|edit| edit.zooms = zooms, cx);
        self.chosen = None;
    }

    fn zoom_page(&self, edit: &Edit, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        if let Some((i, zoom)) = match self.chosen {
            Some(Chosen::Zoom(i)) => edit.zooms.get(i).map(|zoom| (i, *zoom)),
            _ => None,
        } {
            let chosen = SCALES.iter().position(|scale| (scale - zoom.scale).abs() < 0.01).unwrap_or(1);
            let pick = change(cx, move |screen: &mut Self, to: &usize, _, cx| {
                let scale = SCALES[*to];
                screen.change(|edit| edit.zooms[i].scale = scale, cx);
            });
            let scales = ChipGroup::new("scale", SCALES.map(|scale| format!("{scale}×")), chosen, pick);
            rows.push(Self::section(words.how_close(), scales, cx));
            let follow = move |edit: &mut Edit, on: bool| edit.zooms[i].middle = (!on).then_some((0.5, 0.5));
            rows.push(self.flag("follow", words.follow_the_mouse(), zoom.middle.is_none(), follow, cx));
            rows.push(hint(words.press_to_look_there(), cx).into_any_element());
            rows.push(Self::press("remove", Icon::Trash, words.remove_this_zoom(), Self::remove_chosen, cx));
        } else {
            rows.push(hint(words.zoom_hint(), cx).into_any_element());
        }
        rows.push(Self::press("add-zoom", Icon::Zoom, words.zoom_here(), Self::add_zoom, cx));
        let clicked = self
            .film
            .as_ref()
            .is_some_and(|film| film.events.iter().any(|event| matches!(event.what, Happening::Press { .. })));
        // the system may not tell where was clicked
        if clicked {
            rows.push(Self::press("zoom-clicks", Icon::Click, words.zoom_at_clicks(), Self::zoom_at_clicks, cx));
        }
        rows
    }

    fn volume(
        &self,
        id: &'static str,
        name: &'static str,
        now: u32,
        set: fn(&mut Edit, u32),
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let slide = change(cx, move |screen: &mut Self, to: &f32, _, cx| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "hundredths")]
            let to = (to * 100.0).round() as u32;
            screen.change(|edit| set(edit, to), cx);
        });
        #[allow(clippy::cast_precision_loss, reason = "hundredths")]
        let part = now as f32 / 100.0;
        SliderRow::new(id, name, format!("{now} %"), part, slide).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_that_follow_each_other_share_one_zoom() {
        let zooms = at_every_click([1000, 2000, 9000].into_iter(), 10_000);
        let spans: Vec<(u64, u64)> = zooms.iter().map(|zoom| (zoom.when.from, zoom.when.to)).collect();
        assert_eq!(spans, [(500, 4500), (8500, 10_000)]);
    }
}

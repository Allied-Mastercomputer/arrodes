//! The panel at the right of the editor: what is chosen on the timeline, or else what holds for the whole video.

use allied_gpui::{
    Button, EmptyState, Field, Icon, Look, OptionList, OptionRow, PanelSide, PlacePicker, Segmented, SliderRow,
    Styling, Swatches, Switch, Tone, WindowPanel,
};
use arrodes_core::camera::FaceShape;
use arrodes_core::drawing::mark::Colour;
use arrodes_core::project::{Backing, Caption, Edit, FacePart, Happening, Stretch, Veil, VeilLook, Zoom};
use arrodes_core::settings::{KeysLook, KeysPlace, KeysSize};
use gpui_kit::{
    div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
};

use super::{Chosen, EditorScreen, Group, GROUPS};
use crate::screens::ink::colour;
use crate::screens::support::{act, change, hint};
use crate::screens::tools::colours;
use crate::words::Words;

const SPEEDS: [f64; 5] = [0.5, 1.0, 1.5, 2.0, 4.0];
const SCALES: [f64; 3] = [1.5, 2.0, 3.0];
/// A new block, or a zoom that was made from a click, lasts so long. The zoom begins a little before the click.
const NEW: u64 = 3000;
const BEFORE: u64 = 500;
/// The nine places of the face, as parts of the video.
const PLACES: [f64; 3] = [0.11, 0.5, 0.89];
/// The same for the keys, in thousandths. Near an edge they are pushed back into the video.
const KEYS_AT: [u32; 3] = [40, 500, 960];
/// The face is between a twentieth and half of the width of the video.
const WIDTHS: (f64, f64) = (0.05, 0.5);
/// How a ground begins that was just switched on.
const GROUND: (f64, f64) = (0.08, 0.06);

/// Zooms at every click. Clicks that follow each other closely share one.
fn at_every_click(events: impl Iterator<Item = u64>, length: u64) -> Vec<Zoom> {
    let mut zooms: Vec<Zoom> = Vec::new();
    for at in events {
        let when = Stretch { from: at.saturating_sub(BEFORE), to: (at + NEW - BEFORE).min(length) };
        match zooms.last_mut() {
            Some(last) if last.when.to >= when.from => last.when.to = when.to,
            _ => zooms.push(Zoom::new(when, 2.0)),
        }
    }
    zooms
}

/// Which of the nine places a face with this middle is nearest to.
pub(super) fn stands((across, down): (f64, f64)) -> usize {
    let near = |at: f64| {
        let far = |i: &usize| (PLACES[*i] - at).abs();
        (0..3).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or_default()
    };
    near(down) * 3 + near(across)
}

/// A part of a range as a slider has it, from 0 to 1, and back.
#[allow(clippy::cast_possible_truncation, reason = "a part between 0 and 1")]
fn slid(value: f64, (least, most): (f64, f64)) -> f32 {
    ((value - least) / (most - least)) as f32
}

fn unslid(part: f32, (least, most): (f64, f64)) -> f64 {
    least + f64::from(part) * (most - least)
}

/// So many colours stand in one line of the panel.
const SHADES: usize = 8;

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

    /// One of a few, each a word.
    fn choice(
        id: &'static str,
        title: &'static str,
        names: Vec<String>,
        chosen: Option<usize>,
        set: impl Fn(&mut Edit, usize) + 'static,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let pick = change(cx, move |screen: &mut Self, to: &usize, _, cx| {
            let to = *to;
            screen.change(|edit| set(edit, to), cx);
        });
        Self::section(title, Segmented::new(id, names, chosen, pick).fill(), cx)
    }

    fn flag(
        id: &'static str,
        name: &'static str,
        on: bool,
        set: impl Fn(&mut Edit, bool) + 'static,
        cx: &Context<'_, Self>,
    ) -> OptionRow {
        let flip = change(cx, move |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.change(|edit| set(edit, on), cx);
        });
        OptionRow::new(name, Switch::new(id, on, flip))
    }

    fn slider(
        id: &'static str,
        name: &'static str,
        shown: String,
        part: f32,
        set: impl Fn(&mut Edit, f32) + 'static,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let slide = change(cx, move |screen: &mut Self, to: &f32, _, cx| {
            let to = *to;
            screen.change(|edit| set(edit, to), cx);
        });
        SliderRow::new(id, name, shown, part, slide).into_any_element()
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
        let Some(film) = &self.film else {
            // what it holds is known in a moment
            let title = div().text(&look.text.heading_16).child(words.reading_the_video());
            return panel.child(title).child(hint(words.it_shows_in_a_moment(), cx));
        };
        let edit = &film.project.edit;
        let heading = |title: &'static str| div().text(&look.text.heading_16).child(title);
        let (panel, rows) = if let Some(chosen) = self.chosen {
            let (title, rows) = self.about(chosen, edit, words, cx);
            let away = act(cx, |screen: &mut Self, _, cx| screen.choose_none(cx));
            let back = Button::new("back", words.back_to_the_whole()).icon_only(Icon::Close).tone(Tone::Ghost);
            let head = div().flex().items_center().justify_between().child(heading(title)).child(back.on_click(away));
            (panel.child(head), rows)
        } else {
            // a finished video has nothing of its own but its picture and its sound
            let plain = film.project.source.is_some();
            let shown: Vec<Group> =
                GROUPS.into_iter().filter(|group| !plain || matches!(group, Group::Back | Group::Sound)).collect();
            let group = if shown.contains(&self.group) { self.group } else { Group::Back };
            let names = shown.iter().map(|group| (group.icon(), group.name(words))).collect::<Vec<_>>();
            let place = shown.iter().position(|other| *other == group);
            let groups = change(cx, move |screen: &mut Self, chosen: &usize, _, cx| {
                screen.group = shown[*chosen];
                cx.notify();
            });
            let rows = match group {
                Group::Back => Self::back_group(edit, words, cx),
                Group::Camera => self.camera_group(edit, film.has_camera, words, cx),
                Group::Mouse => Self::mouse_group(edit, words, cx),
                Group::Sound => self.sound_group(edit, plain, words, cx),
            };
            (
                panel.child(Segmented::icons("about", names, place, groups).fill()).child(heading(group.name(words))),
                rows,
            )
        };
        panel.child(
            div()
                .id("editor-page")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                // room for the grip of a slider that stands at its end
                .mx(-look.density.inline_gap)
                .px(look.density.inline_gap)
                .gap(look.density.region_gap)
                .children(rows),
        )
    }

    /// What can be changed about a block, under its name.
    fn about(
        &self,
        chosen: Chosen,
        edit: &Edit,
        words: Words,
        cx: &Context<'_, Self>,
    ) -> (&'static str, Vec<AnyElement>) {
        let remove = |name: &'static str| Self::press("remove", Icon::Trash, name, Self::remove_chosen, cx);
        match chosen {
            Chosen::Clip(i) => {
                let now = edit.clips.get(i).map_or(1.0, |clip| clip.speed);
                let speeds = SPEEDS.map(|speed| format!("{speed}×")).to_vec();
                let at = SPEEDS.iter().position(|speed| (speed - now).abs() < 0.01);
                let set = move |edit: &mut Edit, to: usize| {
                    if let Some(clip) = edit.clips.get_mut(i) {
                        clip.speed = SPEEDS[to];
                    }
                };
                let mut rows = vec![
                    Self::choice("speed", words.speed(), speeds, at, set, cx),
                    hint(words.sound_keeps_pitch(), cx).into_any_element(),
                ];
                // the last one stays: a video is made of something
                rows.extend((edit.clips.len() > 1).then(|| remove(words.remove_this_part())));
                (words.part_of_the_video(), rows)
            }
            Chosen::Zoom(i) => {
                let mut rows = edit.zooms.get(i).map_or_else(Vec::new, |zoom| self.zoom_rows(i, zoom, words, cx));
                rows.push(remove(words.remove_this_zoom()));
                (words.zoom(), rows)
            }
            Chosen::Face(i) => {
                let mut rows = edit
                    .faces
                    .get(i)
                    .map_or_else(Vec::new, |face| Self::face_rows(face, Some(i), edit.face_look.shape, words, cx));
                rows.push(Self::press("split-face", Icon::Cut, words.elsewhere_from_here(), Self::split_face, cx));
                rows.push(Self::press(
                    "everywhere",
                    Icon::Copy,
                    words.use_for_the_whole(),
                    Self::same_face_everywhere,
                    cx,
                ));
                let shown = edit.faces.get(i).is_some_and(|face| face.shown);
                let name = if shown { words.no_camera_here() } else { words.show_it_again() };
                rows.push(Self::press("shown", Icon::VideoCamera, name, Self::flip_face, cx));
                (words.camera_in_this_block(), rows)
            }
            Chosen::Veil(i) => {
                const LOOKS: [VeilLook; 3] = [VeilLook::Blur, VeilLook::Blocks, VeilLook::Black];
                let now = edit.veils.get(i).map(|veil| veil.look);
                let at = LOOKS.iter().position(|look| Some(*look) == now);
                let names = [words.blurred(), words.blocks(), words.black()].map(str::to_owned).to_vec();
                let set = move |edit: &mut Edit, to: usize| {
                    if let Some(veil) = edit.veils.get_mut(i) {
                        veil.look = LOOKS[to];
                    }
                };
                let rows = vec![
                    hint(words.drag_over_what_is_private(), cx).into_any_element(),
                    Self::choice("veil-look", words.how_hidden(), names, at, set, cx),
                    hint(words.stands_still(), cx).into_any_element(),
                    remove(words.show_it_again()),
                ];
                (words.hidden(), rows)
            }
            Chosen::Text(i) => {
                let text = edit.texts.get(i);
                let known = colours().iter().position(|colour| text.is_some_and(|text| text.colour == colour.0));
                let paint = change(cx, move |screen: &mut Self, to: &usize, _, cx| {
                    let Colour(new) = colours()[*to];
                    screen.change(|edit| edit.texts[i].colour = new, cx);
                });
                let shades = colours().into_iter().zip(words.colours()).take(SHADES);
                let shades = shades.map(|(of, name)| (name.into(), colour(of, 1.0))).collect();
                let at =
                    Caption::SIZES.iter().position(|size| text.is_some_and(|text| (text.size - size).abs() < 1e-6));
                let sizes = [words.small(), words.medium(), words.large()].map(str::to_owned).to_vec();
                let set = move |edit: &mut Edit, to: usize| edit.texts[i].size = Caption::SIZES[to];
                let mut rows = Vec::new();
                rows.extend(
                    self.letters.as_ref().map(|letters| Field::new(&letters.field, words.text()).into_any_element()),
                );
                rows.push(Self::section(words.colour(), Swatches::new(shades, known.unwrap_or(usize::MAX), paint), cx));
                rows.push(Self::choice("text-size", words.size_of_it(), sizes, at, set, cx));
                rows.push(hint(words.drag_the_text(), cx).into_any_element());
                rows.push(remove(words.remove_this_text()));
                (words.text(), rows)
            }
        }
    }

    fn zoom_rows(&self, i: usize, zoom: &Zoom, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let near = SCALES.iter().position(|scale| (scale - zoom.scale).abs() < 0.01);
        let scales = SCALES.map(|scale| format!("{scale}×")).to_vec();
        let set = move |edit: &mut Edit, to: usize| edit.zooms[i].scale = SCALES[to];
        let mut rows = vec![Self::choice("scale", words.how_close(), scales, near, set, cx)];
        let follows = self.knows_mouse();
        if follows {
            let names = [words.the_mouse(), words.one_place()].map(str::to_owned).to_vec();
            let set = move |edit: &mut Edit, to: usize| edit.zooms[i].middle = (to == 1).then_some((0.5, 0.5));
            rows.push(Self::choice(
                "follow",
                words.follows(),
                names,
                Some(usize::from(zoom.middle.is_some())),
                set,
                cx,
            ));
        }
        if zoom.middle.is_some() || !follows {
            rows.push(hint(words.press_to_look_there(), cx).into_any_element());
        }
        #[allow(clippy::cast_precision_loss, reason = "some hundred milliseconds")]
        let ways = (Zoom::WAYS.0 as f64, Zoom::WAYS.1 as f64);
        #[allow(clippy::cast_precision_loss, reason = "some hundred milliseconds")]
        let (way, seconds) = (zoom.way as f64, zoom.way as f64 / 1000.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "some hundred milliseconds")]
        let set = move |edit: &mut Edit, to: f32| edit.zooms[i].way = unslid(to, ways).round() as u64;
        rows.push(Self::slider("way", words.smoothness(), format!("{seconds:.1} s"), slid(way, ways), set, cx));
        let (pressed, make) = (self.knows_presses(), act(cx, |screen: &mut Self, _, cx| screen.zoom_at_clicks(cx)));
        let all = Button::new("zoom-clicks", words.zoom_at_clicks()).tone(Tone::Secondary).icon(Icon::Click);
        let all = all.disabled(!pressed).on_click(make);
        let column = div().flex().flex_col().gap(Look::of(cx).density.inline_gap).child(all);
        rows.push(column.children((!pressed).then(|| hint(words.nobody_clicked(), cx))).into_any_element());
        rows
    }

    fn back_group(edit: &Edit, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let names = [words.none(), words.colour()].map(str::to_owned).to_vec();
        let set = |edit: &mut Edit, to: usize| {
            let new = Backing { colour: colours()[0].0, padding: GROUND.0, corners: GROUND.1 };
            edit.backing = (to == 1).then(|| edit.backing.unwrap_or(new));
        };
        let chosen = Some(usize::from(edit.backing.is_some()));
        // the head of the panel names it already
        let pick = change(cx, move |screen: &mut Self, to: &usize, _, cx| {
            let to = *to;
            screen.change(|edit| set(edit, to), cx);
        });
        let mut rows = vec![Segmented::new("ground", names, chosen, pick).fill().into_any_element()];
        let Some(now) = edit.backing else {
            rows.push(hint(words.fills_the_video(), cx).into_any_element());
            return rows;
        };
        let backed = |set: fn(&mut Backing, f32)| {
            move |edit: &mut Edit, to: f32| {
                if let Some(backing) = edit.backing.as_mut() {
                    set(backing, to);
                }
            }
        };
        let paint = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let Colour(new) = colours()[*to];
            screen.change(|edit| edit.backing = edit.backing.map(|backing| Backing { colour: new, ..backing }), cx);
        });
        let shades = colours().into_iter().zip(words.colours()).take(SHADES);
        let shades = shades.map(|(of, name)| (name.into(), colour(of, 1.0))).collect();
        let known = colours().iter().position(|colour| colour.0 == now.colour).unwrap_or(usize::MAX);
        rows.push(Self::section(words.colour(), Swatches::new(shades, known, paint), cx));
        let room = (0.0, Backing::MOST);
        rows.push(Self::slider(
            "padding",
            words.padding(),
            format!("{:.0} %", now.padding * 100.0),
            slid(now.padding, room),
            backed(|backing, to| backing.padding = unslid(to, (0.0, Backing::MOST))),
            cx,
        ));
        rows.push(Self::slider(
            "corners",
            words.rounded_corners(),
            format!("{:.0} %", now.corners * 100.0),
            slid(now.corners, (0.0, 1.0)),
            backed(|backing, to| backing.corners = f64::from(to)),
            cx,
        ));
        rows
    }

    /// The place, the shape and the size of the face: of one stretch, or of all when `one` is `None`.
    fn face_rows(
        face: &FacePart,
        one: Option<usize>,
        shape: FaceShape,
        words: Words,
        cx: &Context<'_, Self>,
    ) -> Vec<AnyElement> {
        const SHAPES: [FaceShape; 3] = [FaceShape::Round, FaceShape::Square, FaceShape::Wide];
        let each = move |edit: &mut Edit, set: &dyn Fn(&mut FacePart)| match one {
            Some(i) => edit.faces.get_mut(i).into_iter().for_each(set),
            None => edit.faces.iter_mut().for_each(set),
        };
        let place = change(cx, move |screen: &mut Self, to: &usize, _, cx| {
            let middle = (PLACES[*to % 3], PLACES[(*to / 3).min(2)]);
            screen.change(|edit| each(edit, &|face| face.middle = middle), cx);
        });
        let names = [words.round(), words.square(), words.wide()].map(str::to_owned).to_vec();
        let at = SHAPES.iter().position(|other| *other == shape);
        vec![
            Self::section(words.place(), PlacePicker::new("face-place", stands(face.middle), place), cx),
            Self::choice("face-shape", words.shape(), names, at, |edit, to| edit.face_look.shape = SHAPES[to], cx),
            Self::slider(
                "face-size",
                words.size_of_it(),
                format!("{:.0} %", face.width * 100.0),
                slid(face.width, WIDTHS),
                move |edit, to| each(edit, &|face| face.width = unslid(to, WIDTHS)),
                cx,
            ),
        ]
    }

    fn camera_group(&self, edit: &Edit, has: bool, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let source = self.source();
        let here = edit.faces.iter().find(|face| face.when.holds(source)).or(edit.faces.first());
        let Some(face) = here.filter(|_| has) else {
            let state = EmptyState::new(words.no_camera(), words.no_camera_recorded());
            return vec![state.into_any_element()];
        };
        let mut rows = Self::face_rows(face, None, edit.face_look.shape, words, cx);
        rows.push(
            OptionList::new([
                Self::flag(
                    "mirrored",
                    words.mirrored(),
                    edit.face_look.mirrored,
                    |edit, on| {
                        edit.face_look.mirrored = on;
                    },
                    cx,
                ),
                Self::flag(
                    "shrinks",
                    words.smaller_while_near(),
                    edit.face_shrinks,
                    |edit, on| edit.face_shrinks = on,
                    cx,
                ),
            ])
            .into_any_element(),
        );
        rows.push(hint(words.a_block_can_differ(), cx).into_any_element());
        rows
    }

    fn mouse_group(edit: &Edit, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        const LOOKS: [KeysLook; 3] = [KeysLook::Filled, KeysLook::Caps, KeysLook::Plate];
        const SIZES: [KeysSize; 3] = [KeysSize::Small, KeysSize::Medium, KeysSize::Large];
        let place = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let (column, row) = (*to % 3, (*to / 3).min(2));
            screen.change(
                |edit| {
                    // along the lower edge they keep their distance from it, whatever their size is
                    edit.keys_place = [KeysPlace::Left, KeysPlace::Center, KeysPlace::Right][column];
                    edit.keys_at = (row < 2).then(|| (KEYS_AT[column], KEYS_AT[row]));
                },
                cx,
            );
        });
        let near = |at: u32| (0..3).min_by_key(|i: &usize| KEYS_AT[*i].abs_diff(at)).unwrap_or_default();
        let column = match edit.keys_place {
            KeysPlace::Left => 0,
            KeysPlace::Center => 1,
            KeysPlace::Right => 2,
        };
        let stands = edit.keys_at.map_or(6 + column, |(x, y)| near(y) * 3 + near(x));
        let looks = [words.keys_filled(), words.keys_caps(), words.keys_plate()].map(str::to_owned).to_vec();
        let look = LOOKS.iter().position(|look| *look == edit.keys_look);
        let sizes = [words.small(), words.medium(), words.large()].map(str::to_owned).to_vec();
        // a size that was made by hand while it was recorded is none of the three
        let size = SIZES.iter().position(|size| *size == edit.keys_size && edit.keys_percent.is_none());
        vec![
            OptionList::new([
                Self::flag("halo", words.halo(), edit.halo, |edit, on| edit.halo = on, cx),
                Self::flag("clicks", words.clicks_short(), edit.clicks, |edit, on| edit.clicks = on, cx),
                Self::flag("keys", words.pressed_keys(), edit.keys, |edit, on| edit.keys = on, cx),
            ])
            .into_any_element(),
            Self::choice("keys-look", words.look(), looks, look, |edit, to| edit.keys_look = LOOKS[to], cx),
            Self::choice(
                "keys-size",
                words.keys_size(),
                sizes,
                size,
                |edit, to| {
                    (edit.keys_size, edit.keys_percent) = (SIZES[to], None);
                },
                cx,
            ),
            Self::section(words.place(), PlacePicker::new("keys-place", stands, place), cx),
        ]
    }

    fn sound_group(&self, edit: &Edit, plain: bool, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let film = self.film.as_ref();
        let (voice, machine) =
            film.map_or((false, false), |film| (!film.microphone.is_empty(), !film.system.is_empty()));
        let mut rows = Vec::new();
        if voice {
            rows.push(Self::volume("mic", words.microphone(), edit.microphone, |edit, to| edit.microphone = to, cx));
        }
        if machine {
            let name = if plain { words.sound() } else { words.system_sound() };
            rows.push(Self::volume("system", name, edit.system, |edit, to| edit.system = to, cx));
        }
        if rows.is_empty() {
            rows.push(EmptyState::new(words.no_sound(), words.no_sound_hint()).into_any_element());
        }
        rows
    }

    fn volume(
        id: &'static str,
        name: &'static str,
        now: u32,
        set: fn(&mut Edit, u32),
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        #[allow(clippy::cast_precision_loss, reason = "hundredths")]
        let part = now as f32 / 100.0;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "hundredths")]
        let set = move |edit: &mut Edit, to: f32| set(edit, (to * 100.0).round() as u32);
        Self::slider(id, name, format!("{now} %"), part, set, cx)
    }

    // ---- new blocks, and what is done with one ----

    /// The stretch a new block gets that begins at the red line; one of a kind that may not lie over each other ends where the
    /// next begins. The block that is there already comes back instead.
    fn room_for(&self, others: &[Stretch]) -> Result<Stretch, usize> {
        let (source, length) = (self.source(), self.film.as_ref().map_or(0, |film| film.project.length));
        if let Some(here) = others.iter().position(|when| when.holds(source)) {
            return Err(here);
        }
        let next = others.iter().map(|when| when.from).filter(|from| *from > source).min().unwrap_or(length);
        Ok(Stretch { from: source, to: (source + NEW).min(next) })
    }

    pub(super) fn add_zoom(&mut self, cx: &mut Context<'_, Self>) {
        self.added.set(Some(Icon::Zoom));
        let Some(film) = &self.film else { return };
        let others: Vec<Stretch> = film.project.edit.zooms.iter().map(|zoom| zoom.when).collect();
        let chosen = match self.room_for(&others) {
            Ok(when) => {
                self.change(|edit| edit.zooms.push(Zoom::new(when, 2.0)), cx);
                others.len()
            }
            Err(here) => here,
        };
        self.choose(Chosen::Zoom(chosen), cx);
    }

    /// In the middle of the picture, to be dragged to where it is needed.
    pub(super) fn add_veil(&mut self, cx: &mut Context<'_, Self>) {
        self.added.set(Some(Icon::Blur));
        let Ok(when) = self.room_for(&[]) else { return };
        let name = self.studio.read(cx).words().hidden_place().to_owned();
        let veil = Veil { name, when, look: VeilLook::default(), left: 0.35, top: 0.4, width: 0.3, height: 0.2 };
        self.change(|edit| edit.veils.push(veil), cx);
        let last = self.film.as_ref().map_or(0, |film| film.project.edit.veils.len());
        self.choose(Chosen::Veil(last.saturating_sub(1)), cx);
    }

    pub(super) fn add_text(&mut self, cx: &mut Context<'_, Self>) {
        self.added.set(Some(Icon::Text));
        let Ok(when) = self.room_for(&[]) else { return };
        let text = self.studio.read(cx).words().text().to_owned();
        let caption = Caption { when, text, middle: (0.5, 0.15), size: Caption::SIZES[1], colour: colours()[0].0 };
        self.change(|edit| edit.texts.push(caption), cx);
        self.writes = true;
        let last = self.film.as_ref().map_or(0, |film| film.project.edit.texts.len());
        self.choose(Chosen::Text(last.saturating_sub(1)), cx);
    }

    pub(super) fn zoom_at_clicks(&mut self, cx: &mut Context<'_, Self>) {
        let Some(film) = &self.film else { return };
        let presses = film.events.iter().filter(|e| matches!(e.what, Happening::Press { .. })).map(|event| event.at);
        let zooms = at_every_click(presses, film.project.length);
        // those that are there stay when nothing was pressed
        if zooms.is_empty() {
            return;
        }
        self.change(|edit| edit.zooms = zooms, cx);
        self.choose_none(cx);
    }

    fn chosen_face(&self) -> Option<usize> {
        let faces = &self.film.as_ref()?.project.edit.faces;
        if let Some(Chosen::Face(i)) = self.chosen {
            Some(i).filter(|i| *i < faces.len())
        } else {
            None
        }
    }

    /// From the red line on the face can stand elsewhere.
    fn split_face(&mut self, cx: &mut Context<'_, Self>) {
        let Some(here) = self.chosen_face() else { return };
        let source = self.source();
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
        self.choose(Chosen::Face(here + 1), cx);
    }

    fn same_face_everywhere(&mut self, cx: &mut Context<'_, Self>) {
        let Some(here) = self.chosen_face() else { return };
        self.change(
            |edit| {
                let face = edit.faces[here];
                edit.faces.iter_mut().for_each(|other| *other = FacePart { when: other.when, ..face });
            },
            cx,
        );
    }

    fn flip_face(&mut self, cx: &mut Context<'_, Self>) {
        let Some(here) = self.chosen_face() else { return };
        self.change(|edit| edit.faces[here].shown = !edit.faces[here].shown, cx);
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

    #[test]
    fn a_slider_comes_back_to_its_value() {
        for value in [0.05, 0.2, 0.5] {
            assert!((unslid(slid(value, WIDTHS), WIDTHS) - value).abs() < 1e-6);
        }
    }
}

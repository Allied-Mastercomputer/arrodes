//! The timeline: the parts of the recording over the length of the video, to be chosen, cut and pulled.

use allied_gpui::{Icon, Look, NoteTone, PanelSide, Timeline, TimelineBlock, TimelineRow, TimelineWave, WindowPanel};
use arrodes_core::project::{Edit, Happening, Stretch};
use gpui_kit::{
    canvas, div, img, prelude::FluentBuilder, App, Bounds, Context, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ObjectFit, ParentElement, Pixels, Styled, StyledImage, Window,
};

use super::{Chosen, EditorScreen, Hold};
use crate::screens::support::act;
use crate::words::Words;

/// No block becomes shorter than this, in milliseconds.
const LEAST: u64 = 200;
/// So long keys and clicks are shown on the timeline, in milliseconds.
const SHOWN: u64 = 1200;
/// In a video that is more than so many times as long, their blocks are too narrow for words.
const NARROW: u64 = 14;

#[allow(clippy::cast_precision_loss, reason = "milliseconds of a video")]
fn along(at: u64, length: u64) -> f32 {
    at as f32 / length.max(1) as f32
}

impl EditorScreen {
    /// The moment of the video under a place in the window.
    pub(super) fn time_at(&self, x: Pixels, cx: &App) -> u64 {
        let start = self.lanes.origin.x + Look::of(cx).part.timeline_label;
        let width = f32::from(self.lanes.right() - start).max(1.0);
        let part = (f32::from(x - start) / width).clamp(0.0, 1.0);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "milliseconds of a video"
        )]
        let at = (part * self.length() as f32) as u64;
        at
    }

    /// Where the chosen block begins and ends in the video.
    fn chosen_span(&self) -> Option<(u64, u64)> {
        let edit = &self.film.as_ref()?.project.edit;
        let when = match self.chosen? {
            Chosen::Clip(i) => return edit.clip_span(i),
            Chosen::Zoom(i) => edit.zooms.get(i)?.when,
            Chosen::Veil(i) => edit.veils.get(i)?.when,
            Chosen::Face(i) => edit.faces.get(i)?.when,
        };
        let spans = edit.shown_spans(when);
        Some((spans.first()?.0, spans.last()?.1))
    }

    fn press_lanes(&mut self, event: &MouseDownEvent, cx: &mut Context<'_, Self>) {
        let start = self.lanes.origin.x + Look::of(cx).part.timeline_label;
        if event.position.x < start {
            return;
        }
        let at = self.time_at(event.position.x, cx);
        let reach = self.time_at(start + Look::of(cx).density.inset_wide, cx);
        self.hold = Some(match self.chosen_span() {
            Some((from, _)) if at.abs_diff(from) <= reach => Hold::End { start: true },
            Some((_, to)) if at.abs_diff(to) <= reach => Hold::End { start: false },
            _ => Hold::Line,
        });
        match self.hold {
            Some(Hold::End { .. }) => self.step(),
            _ => self.seek(at, cx),
        }
    }

    pub(super) fn pull_end(&mut self, start: bool, at: u64, cx: &mut Context<'_, Self>) {
        let Some(chosen) = self.chosen else { return };
        let Some(length) = self.film.as_ref().map(|film| film.project.length) else { return };
        self.change_on(
            |edit| {
                if let Chosen::Clip(i) = chosen {
                    // the place of the clip in the video moves with its beginning, so the way counts and not the place
                    let Some((from, to)) = edit.clip_span(i) else { return };
                    let clip = edit.clips[i];
                    let edge = if start { from } else { to };
                    #[allow(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        clippy::cast_precision_loss,
                        reason = "milliseconds of a video"
                    )]
                    let way = (at.abs_diff(edge) as f64 * clip.speed) as u64;
                    let now = if start { clip.source.from } else { clip.source.to };
                    let to = if at < edge { now.saturating_sub(way) } else { now + way };
                    edit.pull(i, start, to, LEAST, length);
                    return;
                }
                let source = edit.source_at(at).map_or(length, |(_, source)| source);
                let when = match chosen {
                    Chosen::Zoom(i) => edit.zooms.get_mut(i).map(|zoom| &mut zoom.when),
                    Chosen::Veil(i) => edit.veils.get_mut(i).map(|veil| &mut veil.when),
                    Chosen::Face(i) => edit.faces.get_mut(i).map(|face| &mut face.when),
                    Chosen::Clip(_) => None,
                };
                if let Some(when) = when {
                    if start {
                        when.from = source.min(when.to.saturating_sub(LEAST));
                    } else {
                        when.to = source.max(when.from + LEAST).min(length);
                    }
                }
            },
            cx,
        );
    }

    /// The blocks of one kind. A stretch that was cut apart is shown in as many pieces.
    fn blocks(
        &self,
        edit: &Edit,
        tone: NoteTone,
        all: impl Iterator<Item = (Stretch, String, Chosen)>,
        cx: &Context<'_, Self>,
    ) -> Vec<TimelineBlock> {
        let length = edit.length();
        let mut blocks = Vec::new();
        for (when, label, chosen) in all {
            for (from, to) in edit.shown_spans(when) {
                let choose = act(cx, move |screen: &mut Self, _, cx| screen.choose(chosen, cx));
                let id = format!("{chosen:?}-{from}");
                blocks.push(
                    TimelineBlock::new(
                        gpui_kit::SharedString::from(id),
                        label.clone(),
                        (along(from, length), along(to, length)),
                        choose,
                    )
                    .tone(tone)
                    .selected(self.chosen == Some(chosen)),
                );
            }
        }
        blocks
    }

    #[allow(clippy::too_many_lines, reason = "one place says what stands where")]
    pub(super) fn timeline(&self, words: Words, cx: &Context<'_, Self>) -> WindowPanel {
        let panel = WindowPanel::new(PanelSide::Bottom);
        let Some(film) = &self.film else { return panel };
        let edit = &film.project.edit;
        let length = edit.length();
        let clips = (0..edit.clips.len()).filter_map(|i| {
            let (from, to) = edit.clip_span(i)?;
            let choose = act(cx, move |screen: &mut Self, _, cx| screen.choose(Chosen::Clip(i), cx));
            // the small pictures that lie in this clip
            let count = film.strip.len();
            #[allow(clippy::cast_possible_truncation, reason = "there are a dozen pictures")]
            let index = |at: u64| (at * count as u64 / length.max(1)) as usize;
            let pictures = film.strip.get(index(from)..(index(to) + 1).min(count)).unwrap_or_default().to_vec();
            let span = (along(from, length), along(to, length));
            let label = words.part_number(i + 1);
            let block =
                TimelineBlock::new(("clip", i), label, span, choose).selected(self.chosen == Some(Chosen::Clip(i)));
            Some(if pictures.is_empty() {
                block
            } else {
                block.media(move |corner| {
                    let last = pictures.len() - 1;
                    let pictures = pictures.into_iter().enumerate().map(|(i, picture)| {
                        let picture = img(picture).size_full().object_fit(ObjectFit::Cover);
                        // the frame around the clip has round corners, and a picture keeps to its own only
                        let picture =
                            picture.when(i == 0, |s| s.rounded_l(corner)).when(i == last, |s| s.rounded_r(corner));
                        div().flex_1().min_w_0().h_full().child(picture)
                    });
                    div().flex().size_full().children(pictures).into_any_element()
                })
            })
        });
        let zooms = edit.zooms.iter().enumerate().map(|(i, z)| (z.when, format!("{}×", z.scale), Chosen::Zoom(i)));
        let veils = edit.veils.iter().enumerate().map(|(i, veil)| (veil.when, veil.name.clone(), Chosen::Veil(i)));
        let faces = edit.faces.iter().enumerate().map(|(i, face)| {
            let name = if face.shown { words.nine_places()[super::side::stands(face.middle)] } else { words.off() };
            (face.when, name.to_owned(), Chosen::Face(i))
        });
        let mut rows = vec![TimelineRow::new(Icon::Screen, words.monitor()).tall().children(clips)];
        // a row with nothing on it would only take the room of the picture
        let zooms = self.blocks(edit, NoteTone::Info, zooms, cx);
        if !zooms.is_empty() {
            rows.push(TimelineRow::new(Icon::Zoom, words.zoom()).children(zooms));
        }
        if film.has_camera {
            rows.push(TimelineRow::new(Icon::VideoCamera, words.webcam()).children(self.blocks(
                edit,
                NoteTone::Success,
                faces,
                cx,
            )));
        }
        let point = |at: u64, label: String, id: String, tone: NoteTone| {
            let from = edit.shown_at(at)?;
            let seek = act(cx, move |screen: &mut Self, _, cx| screen.seek(from, cx));
            let span = (along(from, length), along((from + SHOWN).min(length), length));
            Some(TimelineBlock::new(gpui_kit::SharedString::from(id), label, span, seek).tone(tone))
        };
        // a narrow one has no room for words
        let named = SHOWN * NARROW >= length;
        let pressed = film.events.iter().enumerate().filter_map(|(i, event)| {
            let label = match &event.what {
                Happening::Keys { shown } if edit.keys => shown.clone(),
                Happening::Press { .. } if edit.clicks => words.click().to_owned(),
                _ => return None,
            };
            let label = if named { label } else { String::new() };
            point(event.at, label, format!("event-{i}"), NoteTone::Warning)
        });
        let pressed: Vec<TimelineBlock> = pressed.collect();
        if !pressed.is_empty() {
            rows.push(TimelineRow::new(Icon::Keys, words.keys_and_clicks()).children(pressed));
        }
        let veils = self.blocks(edit, NoteTone::Info, veils, cx);
        if !veils.is_empty() {
            rows.push(TimelineRow::new(Icon::Blur, words.hidden()).children(veils));
        }
        let marks = film.events.iter().filter(|event| event.what == Happening::Mark).enumerate();
        let marks = marks
            .filter_map(|(i, event)| point(event.at, words.mark_number(i + 1), format!("mark-{i}"), NoteTone::Success));
        let marks: Vec<TimelineBlock> = marks.collect();
        if !marks.is_empty() {
            rows.push(TimelineRow::new(Icon::Flag, words.marks()).children(marks));
        }
        for (icon, name, levels, volume) in [
            (Icon::Microphone, words.microphone(), &film.microphone, edit.microphone),
            (Icon::Sound, words.system_short(), &film.system, edit.system),
        ] {
            if !levels.is_empty() {
                let wave = TimelineWave::new(Self::levels(edit, levels, film.project.length)).muted(volume == 0);
                rows.push(TimelineRow::new(icon, name).child(wave));
            }
        }
        let screen = cx.weak_entity();
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let _ = screen.update(cx, |screen: &mut Self, _| screen.lanes = bounds);
        };
        let press = cx.listener(|screen: &mut Self, event: &MouseDownEvent, _, cx| screen.press_lanes(event, cx));
        panel.child(
            div()
                .relative()
                .on_mouse_down(MouseButton::Left, press)
                .child(canvas(measure, |_, (), _, _| {}).absolute().top_0().left_0().size_full())
                .child(Timeline::new(along(self.at, length)).children(rows)),
        )
    }

    /// How loud it is along the video: what was cut out is not shown.
    fn levels(edit: &Edit, levels: &[f32], recorded: u64) -> Vec<f32> {
        let (count, length) = (levels.len() as u64, edit.length());
        (0..count)
            .map(|i| {
                let source = edit.source_at(length * i / count).map_or(0, |(_, source)| source);
                let at = usize::try_from(source * count / recorded.max(1)).unwrap_or_default();
                levels.get(at).copied().unwrap_or_default()
            })
            .collect()
    }
}

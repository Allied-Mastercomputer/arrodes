//! The timeline: the parts of the recording over the length of the video, to be chosen, cut and pulled.

use allied_gpui::{
    Button, Icon, Look, NoteTone, PanelSide, Skeleton, Timeline, TimelineBlock, TimelineGrip, TimelineGuide,
    TimelineMark, TimelineMove, TimelineRow, TimelineRuler, TimelineSeek, TimelineWave, Tone, WindowPanel,
};
use arrodes_core::project::{Edit, Happening, Stretch};
use arrodes_core::timeline::{catch, drag, parting, stacks, step, Caught, Grip, Room, CLOSEST};
use gpui_kit::{
    canvas, div, img, prelude::FluentBuilder, AnyElement, App, Bounds, Context, Div, InteractiveElement, IntoElement,
    ObjectFit, ParentElement, Pixels, Point, ScrollEvent, StatefulInteractiveElement, Styled, StyledImage, Window,
};

use super::{Carried, Chosen, EditorScreen, Group, Hold};
use crate::screens::support::{act, exact, hint};
use crate::words::Words;

/// So long keys and clicks are shown on the timeline, in milliseconds.
const SHOWN: u64 = 1200;
/// So many small pictures stand along the recording.
const PICTURES: u64 = 12;
/// The timeline never takes more of what is below the head than this.
const MOST: f32 = 0.46;
/// So many rows under the recording have room without scrolling: as many as a usual recording has.
const ROWS: f32 = 5.0;
/// The steps between two times over the rows, in milliseconds; the first that leaves room for the words is taken.
const TICKS: [u64; 14] =
    [100, 200, 500, 1000, 2000, 5000, 10_000, 15_000, 30_000, 60_000, 120_000, 300_000, 600_000, 1_800_000];
/// Pressing marks that lie on each other shows them so far apart, as a part of the width.
const APART: f64 = 0.04;

/// The times that stand over `span` milliseconds from `from` on, when each needs at least `room` of them.
fn ticks(from: u64, span: u64, room: u64) -> (u64, Vec<u64>) {
    let apart = TICKS.into_iter().find(|apart| *apart >= room).unwrap_or(TICKS[TICKS.len() - 1].max(room));
    (apart, (from.div_ceil(apart)..=(from + span) / apart).map(|i| i * apart).collect())
}

/// Keys that a part of the timeline answered are not for the window as well.
fn answered(free: bool, window: &Window, cx: &mut App) {
    if free && !window.modifiers().alt {
        cx.stop_propagation();
    }
}

impl EditorScreen {
    /// How wide the rows are, without their names.
    fn lanes_width(&self, cx: &App) -> f32 {
        f32::from(self.lanes.size.width - Look::of(cx).part.timeline_label).max(1.0)
    }

    /// How much time so many pixels are.
    fn time_of(&self, way: Pixels, cx: &App) -> u64 {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "milliseconds of a video"
        )]
        let time = (f32::from(way) / self.lanes_width(cx) * self.sight.span as f32) as u64;
        time
    }

    /// So near something has to be to catch what is dragged. It is a way on the screen, so a closer look makes it finer.
    pub(super) fn reach(&self, cx: &App) -> u64 {
        self.time_of(Look::of(cx).density.inset, cx)
    }

    /// The length of one picture.
    fn picture_length(&self) -> u64 {
        1000_u64.div_ceil(u64::from(self.film.as_ref().map_or(1, |film| film.project.fps).max(1)))
    }

    /// The stretch of the recording that belongs to a block.
    fn stretch_of(edit: &Edit, chosen: Chosen) -> Option<Stretch> {
        Some(match chosen {
            Chosen::Clip(i) => edit.clips.get(i)?.source,
            Chosen::Zoom(i) => edit.zooms.get(i)?.when,
            Chosen::Veil(i) => edit.veils.get(i)?.when,
            Chosen::Face(i) => edit.faces.get(i)?.when,
            Chosen::Text(i) => edit.texts.get(i)?.when,
        })
    }

    /// Where a block begins and ends in the video.
    fn span_of(edit: &Edit, chosen: Chosen) -> Option<(u64, u64)> {
        if let Chosen::Clip(i) = chosen {
            return edit.clip_span(i);
        }
        let spans = edit.shown_spans(Self::stretch_of(edit, chosen)?);
        Some((spans.first()?.0, spans.last()?.1))
    }

    /// Every block, whatever it is.
    fn blocks_of(edit: &Edit) -> impl Iterator<Item = Chosen> {
        (0..edit.clips.len())
            .map(Chosen::Clip)
            .chain((0..edit.zooms.len()).map(Chosen::Zoom))
            .chain((0..edit.veils.len()).map(Chosen::Veil))
            .chain((0..edit.faces.len()).map(Chosen::Face))
            .chain((0..edit.texts.len()).map(Chosen::Text))
    }

    /// The moments of the video something catches on: the marks, the ends of the other blocks and of the video, the red line.
    fn near(&self, held: Option<Chosen>) -> Vec<u64> {
        let Some(film) = &self.film else { return Vec::new() };
        let edit = &film.project.edit;
        let marks = film.events.iter().filter(|event| event.what == Happening::Mark);
        let mut near: Vec<u64> = marks.filter_map(|event| edit.shown_at(event.at)).collect();
        let others = Self::blocks_of(edit).filter(|block| Some(*block) != held);
        near.extend(others.filter_map(|block| Self::span_of(edit, block)).flat_map(|(from, to)| [from, to]));
        near.extend([0, edit.length()]);
        near.extend(held.map(|_| self.at));
        near
    }

    /// The same as moments of the recording, for a clip: pulling it moves everything behind it in the video.
    fn near_in_recording(&self, clip: usize) -> Vec<u64> {
        let Some(film) = &self.film else { return Vec::new() };
        let edit = &film.project.edit;
        let marks = film.events.iter().filter(|event| event.what == Happening::Mark).map(|event| event.at);
        let others = Self::blocks_of(edit).filter(|block| *block != Chosen::Clip(clip));
        let ends = others.filter_map(|block| Self::stretch_of(edit, block)).flat_map(|when| [when.from, when.to]);
        marks.chain(ends).chain([0, film.project.length, self.source()]).collect()
    }

    /// The red line goes where the timeline says, or to what is near it.
    fn seek_to(&mut self, to: TimelineSeek, keyed: bool, cx: &mut Context<'_, Self>) {
        if !keyed {
            self.hold = Some(Hold::Line);
        }
        let reach = if to.free { 0 } else { self.reach(cx) };
        let at = catch(self.sight.moment(to.at), &self.near(None), reach).at;
        self.seek(at, cx);
    }

    /// A block is pulled. How far it went from where it was taken hold of counts and not where the pointer is, so nothing jumps
    /// under the pointer, and a short way is a short way.
    fn pull(&mut self, chosen: Chosen, was: (f32, f32), to: TimelineMove, pointer: u64, cx: &mut Context<'_, Self>) {
        if self.put_back {
            return;
        }
        let grip = match to.grip {
            TimelineGrip::Start => Grip::Start,
            TimelineGrip::End => Grip::End,
            TimelineGrip::Whole => Grip::Whole,
        };
        let held = match self.hold {
            Some(Hold::Block { chosen: held, grip: by, origin, from }) if held == chosen && by == grip => {
                (origin, from)
            }
            _ => {
                let edit = self.film.as_ref().map(|film| &film.project.edit);
                let Some(origin) = edit.and_then(|edit| Self::stretch_of(edit, chosen)) else { return };
                self.step();
                self.hold = Some(Hold::Block { chosen, grip, origin, from: was });
                (origin, was)
            }
        };
        let (origin, from) = held;
        let way = if grip == Grip::End { to.span.1 - from.1 } else { to.span.0 - from.0 };
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss, reason = "milliseconds of a video")]
        let way = (f64::from(way) * self.sight.span as f64).round() as i64;
        let reach = if to.free { 0 } else { self.reach(cx) };
        if let (Chosen::Clip(i), Grip::Whole) = (chosen, grip) {
            self.carry(i, way, pointer, cx);
        } else if let Chosen::Clip(i) = chosen {
            self.pull_clip(i, grip == Grip::Start, origin, (way, reach), cx);
        } else {
            self.pull_other(chosen, grip, origin, (way, reach), cx);
        }
    }

    /// Lets a block be pulled: its ends, and all of it unless it is a part of the video itself.
    fn movable(&self, block: TimelineBlock, chosen: Chosen, seen: (f32, f32), cx: &Context<'_, Self>) -> TimelineBlock {
        let (pulled, let_go) = (cx.weak_entity(), cx.weak_entity());
        block
            .on_move(self.one_picture(), move |to: &TimelineMove, window, cx| {
                answered(to.free, window, cx);
                // the keys move a part by another way: it has no place between two others
                let carries = matches!(chosen, Chosen::Clip(_)) && to.grip == TimelineGrip::Whole;
                if carries && !cx.has_active_drag() {
                    return;
                }
                let _ = pulled.update(cx, |screen: &mut Self, cx| {
                    let at = screen.under_pointer(window, cx);
                    screen.pull(chosen, seen, *to, at, cx);
                });
            })
            .on_end(move |_, cx| drop(let_go.update(cx, Self::release)))
    }

    /// One picture of the video as a part of what the timeline shows.
    fn one_picture(&self) -> f32 {
        #[allow(clippy::cast_precision_loss, reason = "milliseconds of a video")]
        let part = self.picture_length() as f32 / self.sight.span.max(1) as f32;
        part
    }

    /// A part of the video is carried over the others. They make room, and stay so when it is let go.
    fn carry(&mut self, clip: usize, way: i64, pointer: u64, cx: &mut Context<'_, Self>) {
        let Some(edit) = self.film.as_ref().map(|film| &film.project.edit) else { return };
        let Some((from, to)) = edit.clip_span(clip) else { return };
        let last = edit.length().saturating_sub(to - from);
        let before = self.carried.filter(|carried| carried.clip == clip).map_or(clip, |carried| carried.place);
        let place = edit.place_under(clip, before, pointer);
        let begins = edit.spans_in(&edit.order_with(clip, place))[clip].0;
        self.carried = Some(Carried { clip, from: from.saturating_add_signed(way).min(last), place });
        // it stands there for certain once it is let go
        self.guide = Some(Caught { at: begins, caught: true });
        cx.notify();
    }

    /// One end of a part of the recording: what is behind it in the video moves along.
    fn pull_clip(&mut self, i: usize, start: bool, origin: Stretch, by: (i64, u64), cx: &mut Context<'_, Self>) {
        let least = self.picture_length();
        let Some(film) = &self.film else { return };
        let (length, clip) = (film.project.length, film.project.edit.clips.get(i).copied());
        let Some(clip) = clip else { return };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "milliseconds of a video"
        )]
        let (way, reach) = ((by.0 as f64 * clip.speed) as i64, (by.1 as f64 * clip.speed) as u64);
        let edge = if start { origin.from } else { origin.to };
        let held = catch(edge.saturating_add_signed(way), &self.near_in_recording(i), reach);
        self.change_on(|edit| edit.pull(i, start, held.at, least, length), cx);
        let now = self.film.as_ref().and_then(|film| film.project.edit.clips.get(i)).map(|clip| clip.source.from);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "milliseconds of a video"
        )]
        let gone = now.map_or(0, |now| (now.saturating_sub(origin.from) as f64 / clip.speed).round() as u64);
        self.sight.lead = if start { gone } else { 0 };
        self.guide = self.film.as_ref().and_then(|film| {
            let edit = &film.project.edit;
            let (source, span) = (edit.clips.get(i)?.source, edit.clip_span(i)?);
            let (edge, at) = if start { (source.from, span.0) } else { (source.to, span.1) };
            Some(Caught { at, caught: held.caught && edge == held.at })
        });
    }

    /// A zoom, a hidden place or a stretch of the face.
    fn pull_other(
        &mut self,
        chosen: Chosen,
        grip: Grip,
        origin: Stretch,
        (way, reach): (i64, u64),
        cx: &mut Context<'_, Self>,
    ) {
        let (least, near) = (self.picture_length(), self.near(Some(chosen)));
        let Some(film) = &self.film else { return };
        let (edit, length) = (&film.project.edit, film.project.length);
        let spans = edit.shown_spans(origin);
        let Some(before) = spans.first().zip(spans.last()).map(|(first, last)| (first.0, last.1)) else { return };
        let moved = |at: u64| at.saturating_add_signed(way);
        let wanted = match grip {
            Grip::Start => (moved(before.0), before.1),
            Grip::End => (before.0, moved(before.1)),
            Grip::Whole => (moved(before.0), moved(before.0) + (before.1 - before.0)),
        };
        // two of a kind never lie over each other: only one of them would be seen
        let mut room = Room { from: 0, to: edit.length(), least };
        let alike = |block: &Chosen| match chosen {
            Chosen::Zoom(_) => matches!(block, Chosen::Zoom(_)),
            Chosen::Face(_) => matches!(block, Chosen::Face(_)),
            Chosen::Veil(_) | Chosen::Text(_) | Chosen::Clip(_) => false,
        };
        for block in Self::blocks_of(edit).filter(|block| *block != chosen && alike(block)) {
            match Self::span_of(edit, block) {
                Some((_, to)) if to <= before.0 => room.from = room.from.max(to),
                Some((from, _)) if from >= before.1 => room.to = room.to.min(from),
                _ => {}
            }
        }
        let ((from, to), guide) = drag(grip, wanted, &near, reach, room);
        let from = edit.source_at(from).map_or(length, |(_, source)| source);
        // the end belongs to the picture before it: behind a cut the next one is from elsewhere
        let to = edit.source_at(to.saturating_sub(1)).map_or(length, |(_, source)| source + 1);
        let now = Stretch {
            from: if grip == Grip::End { origin.from } else { from },
            to: if grip == Grip::Start { origin.to } else { to },
        };
        self.change_on(
            |edit| {
                let when = match chosen {
                    Chosen::Zoom(i) => edit.zooms.get_mut(i).map(|zoom| &mut zoom.when),
                    Chosen::Veil(i) => edit.veils.get_mut(i).map(|veil| &mut veil.when),
                    Chosen::Face(i) => edit.faces.get_mut(i).map(|face| &mut face.when),
                    Chosen::Text(i) => edit.texts.get_mut(i).map(|text| &mut text.when),
                    Chosen::Clip(_) => None,
                };
                if let Some(when) = when {
                    *when = now;
                }
            },
            cx,
        );
        self.guide = Some(guide);
    }

    /// The red line goes so many pictures further or back.
    pub(super) fn nudge(&mut self, pictures: i64, cx: &mut Context<'_, Self>) {
        let fps = self.film.as_ref().map_or(1, |film| film.project.fps);
        self.seek(step(self.at, pictures, fps, self.length()), cx);
    }

    /// Shows an earlier or later stretch of the same length.
    fn look_along(&mut self, by: i64, cx: &mut Context<'_, Self>) {
        self.sight = self.sight.moved(by, self.length());
        cx.notify();
    }

    /// One mark is gone to; of some that lie on each other so short a stretch is shown that they stand apart.
    fn press_marks(&mut self, marks: &[u64], cx: &mut Context<'_, Self>) {
        let Some(first) = marks.first().copied() else { return };
        self.seek(first, cx);
        if marks.len() > 1 {
            let length = self.length();
            let closeness = parting(marks, APART, length).unwrap_or(CLOSEST);
            self.sight = self.sight.closer(closeness, first, length).follow(first, length);
            self.whole = self.sight.span >= length;
            cx.notify();
        }
    }

    /// Shows a shorter or longer piece of the video around the red line; 0 shows all of it.
    pub(super) fn look_closer(&mut self, by: f64, cx: &mut Context<'_, Self>) {
        let length = self.length();
        self.sight = self.sight.closer(self.sight.closeness(length) * by, self.at, length);
        self.whole = self.sight.span >= length;
        cx.notify();
    }

    /// The wheel with Ctrl comes closer to what lies under the pointer, and with Shift it goes along the video.
    fn wheel(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<'_, Self>) {
        let way = event.delta.pixel_delta(window.line_height());
        let along = if way.y == Pixels::ZERO { way.x } else { way.y };
        if along == Pixels::ZERO {
            return;
        }
        if event.modifiers.control || event.modifiers.platform {
            const CLOSER: f64 = 1.25;
            let (length, at) = (self.length(), self.under_pointer(window, cx));
            let by = if along > Pixels::ZERO { CLOSER } else { CLOSER.recip() };
            self.sight = self.sight.closer(self.sight.closeness(length) * by, at, length);
            self.whole = self.sight.span >= length;
        } else if event.modifiers.shift {
            let by = self.time_of(along.abs(), cx).cast_signed();
            self.look_along(if along > Pixels::ZERO { -by } else { by }, cx);
        } else {
            return;
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The moment the pointer is over.
    fn under_pointer(&self, window: &Window, cx: &App) -> u64 {
        let left = self.lanes.left() + Look::of(cx).part.timeline_label;
        self.sight.from + self.time_of((window.mouse_position().x - left).max(Pixels::ZERO), cx)
    }

    /// The blocks of one kind. A stretch that was cut apart is shown in as many pieces.
    fn blocks(
        &self,
        edit: &Edit,
        (icon, tone): (Icon, NoteTone),
        all: impl Iterator<Item = (Stretch, String, Chosen)>,
        cx: &Context<'_, Self>,
    ) -> Vec<TimelineBlock> {
        let mut blocks = Vec::new();
        for (when, label, chosen) in all {
            for (piece, span) in edit.shown_spans(when).into_iter().enumerate() {
                let Some(seen) = self.sight.seen(span) else { continue };
                let choose = act(cx, move |screen: &mut Self, _, cx| {
                    // what it does is seen only while it lasts
                    if !(span.0..span.1).contains(&screen.at) {
                        screen.seek(span.0, cx);
                    }
                    screen.choose(chosen, cx);
                });
                // the name of a piece stays while it is pulled, else it would slip out of the hand
                let block = TimelineBlock::new(format!("{chosen:?}-{piece}"), label.clone(), seen, choose)
                    .icon(icon)
                    .detail(format!("{} s", (span.1 - span.0).div_ceil(1000)))
                    .tone(tone)
                    .selected(self.chosen == Some(chosen));
                blocks.push(self.movable(block, chosen, seen, cx));
            }
        }
        blocks
    }

    /// The parts of the recording the video is made of, with small pictures of what is in them.
    fn clips(&self, film: &super::Film, words: Words, cx: &Context<'_, Self>) -> Vec<TimelineBlock> {
        let edit = &film.project.edit;
        let (carried, several) = (self.carried, edit.clips.len() > 1);
        let order = carried.map(|carried| edit.order_with(carried.clip, carried.place));
        let places = order.map(|order| edit.spans_in(&order));
        // the one that is carried lies over the others
        let mut all: Vec<usize> = (0..edit.clips.len()).collect();
        all.sort_by_key(|i| carried.is_some_and(|carried| carried.clip == *i));
        let clips = all.into_iter().filter_map(|i| {
            let (from, to) = edit.clip_span(i)?;
            let seen = match (carried.filter(|carried| carried.clip == i), &places) {
                (Some(carried), _) => (carried.from, carried.from + (to - from)),
                (None, Some(places)) => places[i],
                _ => (from, to),
            };
            let span = self.sight.seen(seen)?;
            let (begin, end) = self.sight.stretch();
            let (from, to) = (from.max(begin), to.min(end));
            let choose = act(cx, move |screen: &mut Self, window, cx| {
                screen.go_to_pointer((from, to), window, cx);
                screen.choose(Chosen::Clip(i), cx);
            });
            // as many small pictures as have room, each from the moment of the recording that stands there
            let count = ((to - from) * PICTURES).div_ceil(self.sight.span.max(1)).max(1);
            let moments = (0..count).map(|part| from + (to - from) * (2 * part + 1) / (2 * count));
            let pictures: Vec<_> = moments
                .filter_map(|at| {
                    let (_, source) = edit.source_at(at)?;
                    film.strip.iter().min_by_key(|(at, _)| at.abs_diff(source)).map(|(_, picture)| picture.clone())
                })
                .collect();
            let selected = self.chosen == Some(Chosen::Clip(i));
            let block =
                TimelineBlock::new(format!("clip-{i}"), words.part_number(i + 1), span, choose).selected(selected);
            // alone it has no other place to go to
            let block = if several { block } else { block.fixed() };
            // the accent is for the one that is chosen
            let block = if selected { block } else { block.tone(NoteTone::Neutral) };
            let block = self.movable(block, Chosen::Clip(i), span, cx);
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
        clips.collect()
    }

    /// The keys and clicks that are shown. How they look is set for the whole video, so pressing one turns to that.
    fn pressed(&self, film: &super::Film, words: Words, cx: &Context<'_, Self>) -> Vec<TimelineBlock> {
        let edit = &film.project.edit;
        // a narrow one has no room for words
        let least = self.time_of(Look::of(cx).part.field_narrow, cx);
        let mut shown: Vec<(usize, Icon, String, (u64, u64))> = Vec::new();
        for (i, event) in film.events.iter().enumerate() {
            let (icon, label) = match &event.what {
                Happening::Keys { shown } if edit.keys => (Icon::Keys, shown.clone()),
                Happening::Press { .. } if edit.clicks => (Icon::Click, words.click().to_owned()),
                _ => continue,
            };
            let Some(from) = edit.shown_at(event.at) else { continue };
            let to = (from + SHOWN).min(edit.length());
            if let Some((_, before, said, span)) = shown.last_mut().filter(|(.., span)| span.0 <= from && from < span.1)
            {
                if *before == Icon::Keys && icon == Icon::Keys && label.starts_with(said.as_str()) {
                    // a word that is being typed is one block, and not one for each letter
                    (*said, span.1) = (label, to);
                    continue;
                }
                span.1 = from;
            }
            shown.push((i, icon, label, (from, to)));
        }
        let pressed = shown.into_iter().filter_map(|(i, icon, label, (from, to))| {
            let span = self.sight.seen((from, to))?;
            let go = act(cx, move |screen: &mut Self, _, cx| {
                screen.choose_none(cx);
                screen.group = Group::Mouse;
                screen.seek(from, cx);
            });
            let label = if to - from >= least { label } else { String::new() };
            Some(TimelineBlock::new(format!("event-{i}"), label, span, go).icon(icon).tone(NoteTone::Warning))
        });
        pressed.collect()
    }

    /// The times over the rows, with the ways to an earlier and a later stretch while not all of the video is shown.
    fn ruler(&self, words: Words, cx: &Context<'_, Self>) -> TimelineRuler {
        let (sight, length) = (self.sight, self.length());
        let (apart, times) = ticks(sight.from, sight.span, self.time_of(Look::of(cx).part.column_label, cx));
        let label = |at: u64| if apart < 1000 { exact(at) } else { super::time(at) };
        let times = times.into_iter().map(|at| (sight.place(at), label(at)));
        let screen = cx.weak_entity();
        let ruler = TimelineRuler::new(
            words.moment_shown(),
            sight.place(self.at),
            self.one_picture(),
            times,
            move |to: &TimelineSeek, window, cx| {
                let keyed = to.free && !window.modifiers().alt;
                answered(to.free, window, cx);
                let _ = screen.update(cx, |screen: &mut Self, cx| screen.seek_to(*to, keyed, cx));
            },
        );
        if sight.span >= length {
            return ruler;
        }
        // a little of what was seen stays in sight
        let by = (sight.span * 3 / 5).cast_signed();
        let along = |id: &'static str, icon, name: &'static str, by: i64| {
            let go = act(cx, move |screen: &mut Self, _, cx| screen.look_along(by, cx));
            Button::new(id, name).icon_only(icon).tone(Tone::Ghost).on_click(go)
        };
        ruler.aside(
            div()
                .flex()
                .child(along("earlier", Icon::ChevronLeft, words.earlier(), -by).disabled(sight.from == 0))
                .child(
                    along("later", Icon::ChevronRight, words.later(), by).disabled(sight.from + sight.span >= length),
                ),
        )
    }

    /// What goes through all rows: the marks, and the line of an end that is pulled.
    fn over(&self, film: &super::Film, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let edit = &film.project.edit;
        let marks = film.events.iter().filter(|event| event.what == Happening::Mark);
        let marks: Vec<u64> = marks.filter_map(|event| edit.shown_at(event.at)).collect();
        let (begin, end) = self.sight.stretch();
        let mut over: Vec<AnyElement> = Vec::new();
        // those that would lie on each other stand as one with their number
        for stack in stacks(&marks, self.time_of(Look::of(cx).density.icon_lg, cx)) {
            let (first, all) = (stack.start, marks[stack].to_vec());
            if all[0] < begin || all[0] > end {
                continue;
            }
            let label = if all.len() > 1 { words.marks_here(all.len()) } else { words.mark_number(first + 1) };
            let (at, count, here) = (self.sight.place(all[0]), all.len(), all[0] == self.at);
            let press = act(cx, move |screen: &mut Self, _, cx| screen.press_marks(&all, cx));
            let mark = TimelineMark::new(format!("mark-{first}"), label, at, press).count(count).selected(here);
            over.push(mark.into_any_element());
        }
        let guide = self.guide.filter(|guide| (begin..=end).contains(&guide.at));
        over.extend(guide.map(|guide| {
            TimelineGuide::new(self.sight.place(guide.at), exact(guide.at)).caught(guide.caught).into_any_element()
        }));
        over
    }

    /// The red line goes to where a part was pressed. Its ends are for pulling, and leave the line where it is.
    fn go_to_pointer(&mut self, (from, to): (u64, u64), window: &Window, cx: &mut Context<'_, Self>) {
        let at = self.under_pointer(window, cx);
        let edge = self.reach(cx);
        if (from + edge..to.saturating_sub(edge)).contains(&at) {
            self.seek(at, cx);
        }
    }

    /// The same whatever is on the rows: what is added finds its place without moving the picture and the tools away from the hand.
    fn lanes_height(&self, window: &Window, cx: &App) -> Pixels {
        let look = Look::of(cx);
        let (d, part) = (&look.density, &look.part);
        let below = if self.column.size.height > Pixels::ZERO {
            self.column.size.height
        } else {
            window.viewport_size().height
        };
        let rows = d.control_lg + part.timeline_clip + part.timeline_row * ROWS + d.inline_gap * (ROWS + 1.0);
        rows.min(below * MOST - d.panel_padding * 2.0)
    }

    /// Scrolls to the row in which something was just put, when it is not seen.
    fn show_row(&self, rows: &[Icon], window: &Window, cx: &App) {
        let Some(wanted) = self.added.take() else { return };
        // the first one is that of the recording, which is higher
        let Some(index) = rows.iter().position(|icon| *icon == wanted).filter(|index| *index > 0) else { return };
        let look = Look::of(cx);
        let (gap, row) = (look.density.inline_gap, look.part.timeline_row);
        #[allow(clippy::cast_precision_loss, reason = "a few rows")]
        let above = (index - 1) as f32;
        let top = look.density.control_lg + look.part.timeline_clip + gap * 2.0 + (row + gap) * above;
        let (height, at) = (self.lanes_height(window, cx), self.rows.offset());
        if top + row > height - at.y {
            self.rows.set_offset(Point::new(at.x, height - top - row));
        } else if top < -at.y {
            self.rows.set_offset(Point::new(at.x, -top));
        }
    }

    /// What stands on the row of the zooms while there is none. Where the clicks are known, all of them can be made at once.
    fn zoom_offer(&self, words: Words, cx: &Context<'_, Self>) -> Div {
        let gap = Look::of(cx).density.row_gap;
        let offer = div().absolute().size_full().flex().items_center().justify_center().gap(gap);
        if !self.knows_presses() {
            return offer.child(hint(words.press_zoom(), cx));
        }
        let make = act(cx, |screen: &mut Self, _, cx| screen.zoom_at_clicks(cx));
        let all = Button::new("zoom-clicks", words.zoom_at_clicks()).icon(Icon::Click).tone(Tone::Ghost);
        offer.child(hint(words.closer_at_clicks(), cx)).child(all.on_click(make))
    }

    pub(super) fn timeline(&self, words: Words, window: &Window, cx: &Context<'_, Self>) -> WindowPanel {
        let panel = WindowPanel::new(PanelSide::Bottom);
        let Some(film) = &self.film else {
            let calm = !self.studio.read(cx).system().own_windows.wants_motion();
            let rows = [
                (Icon::Screen, words.video()),
                (Icon::Zoom, words.zoom()),
                (Icon::VideoCamera, words.webcam()),
                (Icon::Microphone, words.microphone()),
            ];
            let rows = rows.map(|(icon, name)| TimelineRow::new(icon, name).child(Skeleton::new().calm(calm)));
            let column = div().flex().flex_col().gap(Look::of(cx).density.section_gap).children(rows);
            // as high as it will be, so that nothing jumps when the video is read
            return panel.child(column.h(self.lanes_height(window, cx)).overflow_hidden());
        };
        let edit = &film.project.edit;
        let mut rows =
            vec![TimelineRow::new(Icon::Screen, words.monitor()).tall().children(self.clips(film, words, cx))];
        let mut order = vec![Icon::Screen];
        // a row with nothing on it would only take the room of the others
        let mut row = |icon, name: &'static str, blocks: Vec<TimelineBlock>| {
            if !blocks.is_empty() {
                order.push(icon);
                rows.push(TimelineRow::new(icon, name).children(blocks));
            }
        };
        let zooms = edit.zooms.iter().enumerate().map(|(i, z)| (z.when, format!("{}×", z.scale), Chosen::Zoom(i)));
        row(Icon::Zoom, words.zoom(), self.blocks(edit, (Icon::Zoom, NoteTone::Info), zooms, cx));
        if film.has_camera {
            let faces = edit.faces.iter().enumerate().map(|(i, face)| {
                let name = if face.shown { words.nine_places()[super::side::stands(face.middle)] } else { words.off() };
                (face.when, name.to_owned(), Chosen::Face(i))
            });
            let faces = self.blocks(edit, (Icon::VideoCamera, NoteTone::Success), faces, cx);
            row(Icon::VideoCamera, words.webcam(), faces);
        }
        row(Icon::Keys, words.keys_and_clicks(), self.pressed(film, words, cx));
        let veils = edit.veils.iter().enumerate().map(|(i, veil)| (veil.when, veil.name.clone(), Chosen::Veil(i)));
        row(Icon::Blur, words.hidden(), self.blocks(edit, (Icon::Blur, NoteTone::Danger), veils, cx));
        let texts = edit.texts.iter().enumerate().map(|(i, text)| (text.when, text.text.clone(), Chosen::Text(i)));
        row(Icon::Text, words.text(), self.blocks(edit, (Icon::Text, NoteTone::Info), texts, cx));
        if edit.zooms.is_empty() {
            order.insert(1, Icon::Zoom);
            rows.insert(1, TimelineRow::new(Icon::Zoom, words.zoom()).child(self.zoom_offer(words, cx)));
        }
        self.show_row(&order, window, cx);
        let plain = film.project.source.is_some();
        let system = if plain { words.sound() } else { words.system_short() };
        for (icon, name, levels, volume) in [
            (Icon::Microphone, words.microphone(), &film.microphone, edit.microphone),
            (Icon::Sound, system, &film.system, edit.system),
        ] {
            if !levels.is_empty() {
                let wave = TimelineWave::new(self.levels(edit, levels, film.project.length)).muted(volume == 0);
                rows.push(TimelineRow::new(icon, name).child(wave));
            }
        }
        let screen = cx.weak_entity();
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                if screen.lanes.size.width != bounds.size.width {
                    // how many times fit over the rows goes by their width
                    let screen = cx.weak_entity();
                    cx.defer(move |cx| drop(screen.update(cx, |_, cx| cx.notify())));
                }
                screen.lanes = bounds;
            });
        };
        let lanes = Timeline::new(self.sight.place(self.at))
            .child(self.ruler(words, cx))
            .children(rows)
            .over(self.over(film, words, cx));
        let content = div()
            .relative()
            .child(canvas(measure, |_, (), _, _| {}).absolute().top_0().left_0().size_full())
            .child(lanes);
        panel.child(
            div()
                .id("lanes")
                .on_scroll(cx.listener(|screen: &mut Self, event, window, cx| screen.wheel(event, window, cx)))
                .track_scroll(&self.rows)
                .h(self.lanes_height(window, cx))
                .overflow_y_scroll()
                .pr(Look::of(cx).density.inset)
                .child(content),
        )
    }

    /// How loud it is along the video: what was cut out is not shown.
    fn levels(&self, edit: &Edit, levels: &[f32], recorded: u64) -> Vec<f32> {
        let count = levels.len() as u64;
        (0..count)
            .map(|i| {
                // nothing is heard before the video begins or after its end
                let at = (self.sight.from + self.sight.span * i / count).checked_sub(self.sight.lead);
                let Some((_, source)) = at.and_then(|at| edit.source_at(at)) else { return 0.0 };
                let at = usize::try_from(source * count / recorded.max(1)).unwrap_or_default();
                levels.get(at).copied().unwrap_or_default()
            })
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_stand_at_round_moments_with_room_between_them() {
        assert_eq!(ticks(0, 60_000, 8000), (10_000, (0..=6).map(|i| i * 10_000).collect()));
        assert_eq!(ticks(1500, 2000, 400), (500, vec![1500, 2000, 2500, 3000, 3500]));
        assert_eq!(exact(61_230), "1:01.23");
    }
}

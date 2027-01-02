//! A finished recording: watch it, trim it, make it fit, send it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use allied_gpui::{
    Button, Icon, Look, PanelSide, Styling, Toast, Tone, TrimMove, TrimStrip, WindowBar, WindowFrame, WindowPanel,
    WindowStage,
};
use arrodes_core::export::{Choice, Cut, ExportPlan, Format, RATES};
use arrodes_core::project::{millis, time, Project, Stretch};
use arrodes_core::timeline::{catch, Caught};
use gpui_kit::{
    canvas, div, img, prelude::FluentBuilder, App, AppContext, Bounds, Context, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ObjectFit, ParentElement, Pixels,
    Render, RenderImage, Styled, StyledImage, Window,
};

use super::file_side::{file_side, making, Makes};
use super::play::Player;
use super::support::{act, change, exact, hint, is_typing, title_bar, to_image, Titled};
use super::trial::{try_size, Trial, Tries};
use crate::studio::{Export, Studio, StudioEvent};

/// Pictures on the strip, and how high they are read.
const STRIP: u32 = 9;
const HEIGHT: u32 = 180;

/// A length as people write it: `2:24`.
pub fn clock(length: Duration) -> String {
    let seconds = length.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// The strip counts pictures of the video, so that an arrow key goes from one to the next.
fn to_step(time: Duration, fps: u32) -> u32 {
    u32::try_from((time.as_millis() * u128::from(fps) + 500) / 1000).unwrap_or(u32::MAX)
}

fn to_time(step: u32, fps: u32) -> Duration {
    Duration::from_secs(u64::from(step)) / fps.max(1)
}

pub enum DoneEvent {
    RecordAnother,
    /// The video is to be cut and changed.
    Edit(PathBuf),
    /// The file that was made of it is to be watched.
    Watch(PathBuf),
}

#[allow(clippy::struct_excessive_bools, reason = "each is a state of its own in the window")]
pub struct DoneScreen {
    studio: Entity<Studio>,
    path: PathBuf,
    player: Entity<Player>,
    focus: FocusHandle,
    choice: Option<Choice>,
    trial: Option<Trial>,
    size: (u32, u32),
    /// Pictures a second, for the steps of the strip.
    fps: u32,
    strip: Vec<Arc<RenderImage>>,
    /// Where the strip is in the window, and where the end stands that is moved.
    lane: Bounds<Pixels>,
    guide: Option<Caught>,
    /// Another folder than the usual one, for the file that is made.
    into: Option<PathBuf>,
    /// Whether what is on the clipboard is what the window shows.
    copied: bool,
    /// The mouse was used last, and not the Tab key.
    by_mouse: bool,
    /// Whether the video can be sent as it is, without being written again.
    as_it_is: bool,
    /// Whether something was changed that is not written yet.
    touched: bool,
    /// The file that is being made is copied when it is there.
    writing: bool,
    unreadable: bool,
}

impl EventEmitter<DoneEvent> for DoneScreen {}

impl DoneScreen {
    pub fn new(studio: Entity<Studio>, path: PathBuf, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let screen = cx.weak_entity();
        let reading = path.clone();
        let size = studio.read(cx).system().library.size(&path);
        cx.subscribe(&studio, |screen: &mut Self, _, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::ExportChanged | StudioEvent::SettingsChanged) {
                screen.follow_export(cx);
                cx.notify();
            }
        })
        .detach();
        let player = cx.new(|cx| Player::new(studio.clone(), path.clone(), cx));
        studio.update(cx, |studio, cx| {
            let gif = studio.settings().gif;
            let (limit, fit, fps) = (studio.settings().limit(), studio.settings().fit_limit, studio.settings().fps);
            studio.read_film(reading.clone(), STRIP, HEIGHT, cx, move |studio, read, cx| {
                let known = screen.clone();
                // it can take a moment for a long video, and nothing waits for it
                studio.read_rate(reading, cx, move |rate, cx| {
                    let _ = known.update(cx, |screen, cx| {
                        if let Some(choice) = screen.choice.as_mut() {
                            choice.cap_rate(rate);
                            screen.fps = rate;
                            screen.learn_size(cx);
                            cx.notify();
                        }
                    });
                });
                let _ = screen.update(cx, |screen, cx| {
                    if let Some((film, pictures)) = read {
                        // the video as it is would be refused, so it has to be made smaller first
                        screen.as_it_is = !fit || size <= limit;
                        screen.size = (film.width, film.height);
                        let mut choice = Choice::new(film.length, screen.size, limit, fit, fps);
                        choice.weighs(size);
                        if gif {
                            choice.format = Format::Gif;
                            screen.as_it_is = false;
                        }
                        screen.choice = Some(choice);
                        screen.learn_size(cx);
                        screen.strip = pictures.iter().map(to_image).collect();
                        // the studio tells this, and the player asks it for its first picture
                        let player = screen.player.clone();
                        cx.defer(move |cx| {
                            player.update(cx, |player, cx| {
                                player.open((film.width, film.height), fps, film.length, cx);
                            });
                        });
                    } else {
                        screen.unreadable = true;
                    }
                    cx.notify();
                });
            });
        });
        Self {
            studio,
            path,
            player,
            focus,
            choice: None,
            trial: None,
            size: (1, 1),
            fps: RATES[1],
            strip: Vec::new(),
            lane: Bounds::default(),
            guide: None,
            into: None,
            copied: false,
            by_mouse: false,
            as_it_is: true,
            touched: false,
            writing: false,
            unreadable: false,
        }
    }

    /// The keys of every player. The arrows are for the strip while one of its ends has them.
    fn key(&mut self, event: &KeyDownEvent, window: &Window, cx: &mut Context<'_, Self>) {
        let (key, keys) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        if self.choice.is_none() {
            return;
        }
        if key == "c" && (keys.control || keys.platform) {
            if !self.writing {
                self.make(cx);
            }
            return;
        }
        // after a press with the mouse the space bar plays, as in every player; whoever goes by Tab presses what is marked with it
        let plays = matches!(key, "space" | "k") && self.by_mouse && !is_typing(window);
        if !plays && !self.focus.is_focused(window) {
            return;
        }
        if plays {
            cx.stop_propagation();
        }
        let (fps, pictures) = (self.fps, if keys.shift { 10 } else { 1 });
        self.player.update(cx, |player, cx| match key {
            "space" | "k" => player.toggle(cx),
            "left" => player.step(-pictures, fps, cx),
            "right" => player.step(pictures, fps, cx),
            "home" => player.seek(0, cx),
            "end" => player.seek(u64::MAX, cx),
            _ => {}
        });
    }

    /// The size of a video that is sent as it is needs no trial.
    fn learn_size(&self, cx: &mut Context<'_, Self>) {
        if !self.as_it_is {
            // the studio may be the one that calls, and is asked for what it does
            let screen = cx.weak_entity();
            cx.defer(move |cx| drop(screen.update(cx, try_size)));
        }
    }

    fn set_choice(&mut self, set: &dyn Fn(&mut Choice), cx: &mut Context<'_, Self>) {
        let Some(choice) = self.choice.as_mut() else { return };
        let fit = choice.fit;
        set(choice);
        let (now, cut) = (choice.fit, choice.cut());
        (self.copied, self.as_it_is, self.touched) = (false, false, true);
        self.player.update(cx, |player, cx| player.keep(cut.from, cut.to, cx));
        self.studio.update(cx, |studio, cx| {
            // how the last one ended says nothing about what is chosen now
            studio.forget_export(cx);
            if now != fit {
                studio.change_settings(|settings| settings.fit_limit = now, cx);
            }
        });
        self.learn_size(cx);
        cx.notify();
    }

    /// The file is there, so it is what goes to the clipboard.
    fn follow_export(&mut self, cx: &mut Context<'_, Self>) {
        let export = self.studio.read(cx).exporting(&self.path).cloned();
        match export {
            Some(Export::Done { path, .. }) if self.writing => {
                (self.writing, self.touched) = (false, false);
                self.copy(path, cx);
            }
            Some(Export::Running { .. }) => {}
            _ => self.writing = false,
        }
    }

    fn copy(&self, path: PathBuf, cx: &mut Context<'_, Self>) {
        let (screen, touched) = (cx.weak_entity(), self.touched);
        self.studio.update(cx, |studio, cx| {
            studio.copy_files(vec![path], cx, move |copied, cx| {
                let _ = screen.update(cx, |screen, cx| {
                    // it may have been changed meanwhile
                    screen.copied = copied && screen.touched == touched;
                    cx.notify();
                });
            });
        });
    }

    /// An end of the strip was moved, and holds at a mark that is near or at the end of the video.
    fn trim(&mut self, to: TrimMove, cx: &mut Context<'_, Self>) {
        let Some(choice) = self.choice else { return };
        let (cut, fps) = (choice.cut(), self.fps);
        let start = to.value.0 != to_step(cut.from, fps);
        let moved = to_time(if start { to.value.0 } else { to.value.1 }, fps).min(choice.length);
        let length = millis(choice.length);
        let mut near: Vec<u64> = self.studio.read(cx).marked_in(&self.path).iter().map(|at| millis(*at)).collect();
        near.extend([0, length]);
        // the bars stand beside the pictures
        let look = Look::of(cx);
        let frames = self.lane.size.width - look.density.inset_wide * 2.0;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "milliseconds of a video"
        )]
        let reach = (f32::from(look.density.inset) / f32::from(frames).max(1.0) * length as f32) as u64;
        let held = catch(millis(moved), &near, if to.free { 0 } else { reach });
        let at = time(held.at);
        self.set_choice(&|choice| if start { choice.cut_from(at) } else { choice.cut_to(at) }, cx);
        self.guide = Some(held);
    }

    /// A press on the pictures shows that moment. The bars at the ends are for pulling.
    fn go_to(&mut self, place: Pixels, cx: &mut Context<'_, Self>) {
        let Some(choice) = self.choice else { return };
        let bar = Look::of(cx).density.inset_wide;
        let (from, frames) = (self.lane.left() + bar, self.lane.size.width - bar * 2.0);
        let (share, length) = (f32::from(place - from) / f32::from(frames).max(1.0), millis(choice.length));
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "milliseconds of a video"
        )]
        let (at, reach) = (
            (share * length as f32) as u64,
            (f32::from(bar * 1.5) / f32::from(frames).max(1.0) * length as f32) as u64,
        );
        let ends = [millis(choice.cut().from), millis(choice.cut().to)];
        if (0.0..=1.0).contains(&share) && ends.iter().all(|end| end.abs_diff(at) > reach) {
            self.player.update(cx, |player, cx| player.seek(at, cx));
        }
    }

    fn strip(&self, choice: &Choice, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let words = self.studio.read(cx).words();
        let (cut, length, fps) = (choice.cut(), choice.length, self.fps);
        let (pictures, height) = (self.strip.clone(), look.part.timeline_clip);
        let media = move |corner| {
            let last = pictures.len().saturating_sub(1);
            let pictures = pictures.into_iter().enumerate().map(|(i, picture)| {
                let picture = img(picture).size_full().object_fit(ObjectFit::Cover);
                let picture = picture.when(i == 0, |p| p.rounded_l(corner)).when(i == last, |p| p.rounded_r(corner));
                div().flex_1().min_w_0().h_full().child(picture)
            });
            div().flex().flex_none().w_full().h(height).overflow_hidden().children(pictures).into_any_element()
        };
        let let_go = act(cx, |screen: &mut Self, _, cx| {
            screen.guide = None;
            cx.notify();
        });
        let kept = (to_step(cut.from, fps), to_step(cut.to, fps));
        let trim = change(cx, |screen: &mut Self, to: &TrimMove, _, cx| screen.trim(*to, cx));
        let mut strip = TrimStrip::new("trim", media, to_step(length, fps).max(1), kept, trim)
            .marks(self.studio.read(cx).marked_in(&self.path).iter().map(|at| to_step(*at, fps)))
            .on_end(let_go);
        if let Some(guide) = self.guide {
            strip = strip.guide(to_step(time(guide.at), fps), exact(guide.at), guide.caught);
        }
        let screen = cx.weak_entity();
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let _ = screen.update(cx, |screen: &mut Self, _| screen.lane = bounds);
        };
        let kept = words.between(&exact(millis(cut.from)), &exact(millis(cut.to)));
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(d.row_gap)
            .p(d.panel_padding)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text(&look.text.label_13_strong).child(words.trim_hint()))
                    .child(hint(kept, cx)),
            )
            // as high as its pictures: a column would press it together
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|screen, event: &MouseDownEvent, _, cx| screen.go_to(event.position.x, cx)),
                    )
                    .child(canvas(measure, |_, (), _, _| {}).absolute().top_0().left_0().size_full())
                    .child(strip),
            )
    }

    fn side(&self, choice: &Choice, cx: &Context<'_, Self>) -> WindowPanel {
        let (look, studio) = (Look::of(cx), self.studio.read(cx));
        let words = studio.words();
        let export = studio.exporting(&self.path);
        let mut rows = export.map_or_else(
            || file_side(choice, self.trial.is_some(), Self::set_choice, words, cx),
            |export| making(export, words, cx),
        );
        if matches!(export, Some(Export::Done { .. })) {
            // the choices are still there, for one of another size or kind
            let again = act(cx, |screen: &mut Self, _, cx| screen.studio.update(cx, Studio::forget_export));
            let button = Button::new("another-file", words.another_file()).icon(Icon::RotateCcw).tone(Tone::Ghost);
            rows.push(button.on_click(again).into_any_element());
        }
        WindowPanel::new(PanelSide::End)
            .child(div().text(&look.text.heading_16).child(words.the_file()))
            .child(div().flex().flex_col().gap(look.density.section_gap).children(rows))
    }

    fn foot(&self, cx: &Context<'_, Self>) -> WindowBar {
        let studio = self.studio.read(cx);
        let words = studio.words();
        let making = matches!(studio.exporting(&self.path), Some(Export::Running { .. }));
        // another video is made just now, and two at once would each take twice as long
        let waits = !self.as_it_is && studio.is_exporting();
        let ready = self.choice.as_ref().is_some_and(|choice| choice.plan().is_some()) && !waits;
        let gif = self.choice.as_ref().is_some_and(|choice| choice.format == Format::Gif);
        let copy = if self.copied {
            words.copied()
        } else if gif {
            words.copy_the_gif()
        } else {
            words.copy_the_video()
        };
        let another = act(cx, |_: &mut Self, _, cx| cx.emit(DoneEvent::RecordAnother));
        let edit = act(cx, |screen: &mut Self, _, cx| {
            screen.player.update(cx, Player::pause);
            cx.emit(DoneEvent::Edit(screen.path.clone()));
        });
        let folder = act(cx, |screen: &mut Self, _, cx| {
            screen.studio.update(cx, |studio, cx| {
                // the file that was made last is the one that is looked for
                let made = match studio.exporting(&screen.path) {
                    Some(Export::Done { path, .. }) => path.clone(),
                    _ => screen.path.clone(),
                };
                studio.reveal(&made, cx);
            });
        });
        let copied = act(cx, |screen: &mut Self, _, cx| screen.make(cx));
        let button = |id: &'static str, icon, name: &'static str| {
            Button::new(id, name).icon(icon).tone(Tone::Secondary).disabled(making)
        };
        WindowBar::bottom()
            .child(button("another", Icon::Record, words.record_another()).tone(Tone::Ghost).on_click(another))
            .end(button("edit", Icon::Cut, words.edit_it()).disabled(making || self.choice.is_none()).on_click(edit))
            .end(button("folder", Icon::Folder, words.folder()).on_click(folder))
            .end(button("copy", Icon::Copy, copy).tone(Tone::Accent).disabled(!ready).on_click(copied))
    }
}

impl Makes for DoneScreen {
    fn studio(&self) -> &Entity<Studio> {
        &self.studio
    }

    /// Writes the video the way it is set, and copies it. One that was not changed is only copied.
    fn make(&mut self, cx: &mut Context<'_, Self>) {
        if self.as_it_is {
            self.copy(self.path.clone(), cx);
            return;
        }
        let plan = self.choice.as_ref().and_then(Choice::plan);
        let Some((path, project, plan)) = plan.and_then(|plan| self.work(plan)) else { return };
        self.writing = true;
        // both would only make each other slower
        self.trial = None;
        self.player.update(cx, Player::pause);
        let into = self.into.clone();
        self.studio.update(cx, |studio, cx| studio.export_edited(path, project, plan, into.as_deref(), cx));
        cx.notify();
    }

    fn set_folder(&mut self, folder: PathBuf, cx: &mut Context<'_, Self>) {
        self.into = Some(folder);
        cx.notify();
    }

    fn watch(&mut self, file: PathBuf, cx: &mut Context<'_, Self>) {
        cx.emit(DoneEvent::Watch(file));
    }
}

impl Tries for DoneScreen {
    fn choice(&mut self) -> Option<&mut Choice> {
        self.choice.as_mut()
    }

    fn trial(&mut self) -> &mut Option<Trial> {
        &mut self.trial
    }

    /// The ends that are cut off are cut out of the recording, so the file is all of what is left.
    fn work(&self, plan: ExportPlan) -> Option<(PathBuf, Project, ExportPlan)> {
        let length = self.choice.as_ref()?.length;
        let mut project = Project::of_video(self.path.clone(), self.size, self.fps, millis(length));
        for clip in &mut project.edit.clips {
            clip.source = Stretch { from: millis(plan.cut.from), to: millis(plan.cut.to) };
        }
        let plan = ExportPlan { cut: Cut { from: Duration::ZERO, to: plan.cut.length() }, ..plan };
        Some((self.path.clone(), project, plan))
    }
}

impl Titled for DoneScreen {
    fn title(&self, _: &App) -> String {
        self.path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
    }

    fn closing(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        // another size or rate is one press to choose again, but the ends of a cut take care to find
        let whole = |choice: Choice| choice.cut() == Cut { from: Duration::ZERO, to: choice.length };
        let cut = self.choice.is_some_and(|choice| !whole(choice));
        // what is being made goes on without the window
        if self.touched && cut && !self.writing {
            let words = self.studio.read(cx).words();
            let toast = Toast::new(Icon::Alert, words.drop_changes());
            toast.action(words.close_anyway(), |window, _| window.remove_window()).show(window, cx);
        } else {
            window.remove_window();
        }
    }
}

impl Render for DoneScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let words = self.studio.read(cx).words();
        let title = title_bar(self, window, cx);
        let body = self.choice.map(|choice| {
            let film = div().flex().flex_col().flex_1().min_w_0().child(WindowStage::new(self.player.clone()));
            div().flex().flex_1().min_h_0().child(film.child(self.strip(&choice, cx))).child(self.side(&choice, cx))
        });
        let waiting = if self.unreadable { words.unreadable_video() } else { words.reading_video() };
        let frame = WindowFrame::new()
            .children(title)
            .map(|frame| match body {
                Some(body) => frame.child(body),
                None => frame.child(div().flex().flex_1().items_center().justify_center().child(hint(waiting, cx))),
            })
            .child(self.foot(cx));
        let keys = cx.listener(|screen: &mut Self, event: &KeyDownEvent, window, cx| screen.key(event, window, cx));
        let early =
            cx.listener(|screen: &mut Self, event: &KeyDownEvent, window, cx| match event.keystroke.key.as_str() {
                "tab" => screen.by_mouse = false,
                // before the button that was pressed last takes it for itself
                "space" | "k" if screen.by_mouse && !screen.focus.is_focused(window) => screen.key(event, window, cx),
                _ => {}
            });
        div()
            .size_full()
            .track_focus(&self.focus)
            .capture_any_mouse_down(cx.listener(|screen, _, _, _| screen.by_mouse = true))
            .capture_key_down(early)
            .on_key_down(keys)
            .child(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_reads_as_minutes_and_seconds() {
        assert_eq!(clock(Duration::from_secs(144)), "2:24");
        assert_eq!(clock(Duration::from_secs(9)), "0:09");
    }

    #[test]
    fn the_strip_counts_pictures() {
        assert_eq!(to_step(Duration::from_millis(12_500), 30), 375);
        assert_eq!(to_time(375, 30), Duration::from_millis(12_500));
        assert_eq!(to_step(to_time(1001, 24), 24), 1001);
    }
}

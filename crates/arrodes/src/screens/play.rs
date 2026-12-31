//! A finished video, played where it is shown. It is made and heard the way the editor does it, so nothing else is needed for it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use allied_gpui::{Icon, ToolButton, Toolbar};
use arrodes_core::port::POLL;
use arrodes_core::project::{millis, time, Project};
use arrodes_core::timeline::step;
use gpui_kit::{
    div, img, prelude::FluentBuilder, App, Context, Entity, InteractiveElement, IntoElement, ObjectFit, ParentElement,
    Render, RenderImage, StatefulInteractiveElement, Styled, StyledImage, Task, Window,
};

use super::support::{act, to_image};
use crate::studio::Studio;

/// How high its pictures are made.
const HEIGHT: u32 = 720;

pub struct Player {
    studio: Entity<Studio>,
    path: PathBuf,
    /// Nothing until the video was read.
    project: Option<Project>,
    /// The part that is kept, in milliseconds: only this is played.
    kept: (u64, u64),
    at: u64,
    playing: Option<(Instant, u64)>,
    /// What is heard; it ends when this goes.
    sound: Option<Box<dyn Send>>,
    picture: Option<Arc<RenderImage>>,
    gone: Vec<Arc<RenderImage>>,
    /// A picture is being made; whether another one is wanted after it.
    making: Option<bool>,
    /// It cannot be shown here, so the player of the system takes it.
    foreign: bool,
    _turn: Task<()>,
}

impl Player {
    pub fn new(studio: Entity<Studio>, path: PathBuf, cx: &mut Context<'_, Self>) -> Self {
        let turn = cx.spawn(async move |player, cx| loop {
            cx.background_executor().timer(POLL).await;
            if player.update(cx, Self::play_on).is_err() {
                break;
            }
        });
        Self {
            studio,
            path,
            project: None,
            kept: (0, 0),
            at: 0,
            playing: None,
            sound: None,
            picture: None,
            gone: Vec::new(),
            making: None,
            foreign: false,
            _turn: turn,
        }
    }

    /// The video was read: it is so large, has so many pictures a second and is so long.
    pub fn open(&mut self, size: (u32, u32), fps: u32, length: Duration, cx: &mut Context<'_, Self>) {
        let length = millis(length);
        self.project = Some(Project::of_video(self.path.clone(), size, fps, length));
        self.kept = (0, length);
        self.show(cx);
    }

    /// Only this part is kept. What is seen is the end that was moved.
    pub fn keep(&mut self, from: Duration, to: Duration, cx: &mut Context<'_, Self>) {
        let kept = (millis(from), millis(to));
        if kept == self.kept {
            return;
        }
        (self.playing, self.sound) = (None, None);
        self.at = if kept.0 == self.kept.0 { kept.1.saturating_sub(1) } else { kept.0 };
        self.kept = kept;
        self.show(cx);
    }

    pub fn pause(&mut self, cx: &mut Context<'_, Self>) {
        (self.playing, self.sound) = (None, None);
        cx.notify();
    }

    /// So many pictures on or back.
    pub fn step(&mut self, pictures: i64, fps: u32, cx: &mut Context<'_, Self>) {
        self.seek(step(self.at, pictures, fps, self.kept.1.saturating_sub(1)), cx);
    }

    /// Shows this moment of the part that is kept.
    pub fn seek(&mut self, at: u64, cx: &mut Context<'_, Self>) {
        (self.playing, self.sound) = (None, None);
        self.at = at.clamp(self.kept.0, self.kept.1.saturating_sub(1).max(self.kept.0));
        self.show(cx);
    }

    pub fn toggle(&mut self, cx: &mut Context<'_, Self>) {
        if self.foreign {
            let path = self.path.clone();
            self.studio.update(cx, |studio, cx| studio.show(&path, cx));
            return;
        }
        if self.playing.is_some() {
            self.pause(cx);
            return;
        }
        let Some(project) = &self.project else { return };
        // at its end it begins again
        if self.at < self.kept.0 || self.at + 100 >= self.kept.1 {
            self.at = self.kept.0;
        }
        self.playing = Some((Instant::now(), self.at));
        self.sound = Some(self.studio.read(cx).system().films.play(&self.path, project, time(self.at)));
        cx.notify();
    }

    fn play_on(&mut self, cx: &mut Context<'_, Self>) {
        let Some((since, from)) = self.playing else { return };
        self.at = from + millis(since.elapsed());
        if self.at >= self.kept.1 {
            self.at = self.kept.1.saturating_sub(1);
            (self.playing, self.sound) = (None, None);
        }
        self.show(cx);
    }

    /// Makes the picture of this moment, one at a time.
    fn show(&mut self, cx: &mut Context<'_, Self>) {
        cx.notify();
        if let Some(again) = self.making.as_mut() {
            *again = true;
            return;
        }
        let Some(project) = self.project.clone().filter(|_| !self.foreign) else { return };
        let films = self.studio.read(cx).system().films.clone();
        let (path, at) = (self.path.clone(), time(self.at));
        self.making = Some(false);
        let job = cx.background_executor().spawn(async move { films.edited_picture(&path, &project, at, HEIGHT) });
        cx.spawn(async move |player, cx| {
            let picture = job.await;
            let _ = player.update(cx, |player: &mut Self, cx| {
                let again = player.making.take();
                match picture {
                    Ok(picture) => player.gone.extend(player.picture.replace(to_image(&picture))),
                    Err(error) => {
                        // one that was seen before has only come to its end: the sound may be a little longer than the pictures
                        if player.picture.is_none() {
                            tracing::warn!("a video is not played here: {error}");
                            (player.playing, player.sound, player.foreign) = (None, None, true);
                        }
                    }
                }
                if again == Some(true) {
                    player.show(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        for old in self.gone.drain(..) {
            let _ = window.drop_image(old);
        }
        let words = self.studio.read(cx).words();
        let playing = self.playing.is_some();
        let press = act(cx, |player: &mut Self, _, cx| player.toggle(cx));
        let pause = act(cx, |player: &mut Self, _, cx| player.pause(cx));
        let name: &'static str = if playing { words.pause() } else { words.play() };
        div()
            .id("player")
            .relative()
            .size_full()
            .overflow_hidden()
            .children(self.picture.clone().map(|picture| img(picture).size_full().object_fit(ObjectFit::Contain)))
            // while it plays nothing stands in the way of it, and a press anywhere holds it
            .when(playing, |s| {
                s.debug_selector(move || name.to_owned())
                    .cursor_pointer()
                    .on_click(move |_, window: &mut Window, cx: &mut App| pause(window, cx))
            })
            .when(!playing, |s| {
                let play = Toolbar::new().child(ToolButton::new("play", Icon::Play, name, press));
                s.child(
                    div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(play),
                )
            })
    }
}

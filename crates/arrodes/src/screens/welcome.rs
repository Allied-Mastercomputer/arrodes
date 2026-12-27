//! The first start: what is needed for a recording is looked at once, before it is needed.

use allied_gpui::{
    Badge, BadgeTone, Button, Icon, Look, OptionList, OptionRow, ShortcutList, ShortcutRow, Styling, Switch, Tone,
    WindowBar, WindowFrame,
};
use arrodes_core::settings::{hotkey_text, Deed};
use gpui_kit::{
    div, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Render,
    StatefulInteractiveElement, Styled, Window,
};

use super::support::{act, change, title_bar};
use crate::studio::Studio;

/// The person has seen it.
pub struct Welcomed;

pub struct WelcomeScreen {
    studio: Entity<Studio>,
    /// The name of the first camera; `None` while it is looked for, and then when there is none.
    camera: Option<String>,
}

impl EventEmitter<Welcomed> for WelcomeScreen {}

impl WelcomeScreen {
    pub fn new(studio: Entity<Studio>, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |_, _, _, cx| cx.notify()).detach();
        studio.update(cx, Studio::check_microphone);
        let cameras = studio.read(cx).system().cameras.clone();
        let job = cx.background_executor().spawn(async move { cameras.all() });
        cx.spawn(async move |screen, cx| {
            let first = job.await.first().map(|camera| camera.name.clone());
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                screen.camera = first;
                cx.notify();
            });
        })
        .detach();
        Self { studio, camera: None }
    }
}

impl Render for WelcomeScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let studio = self.studio.read(cx);
        let (words, settings) = (studio.words(), studio.settings());
        let done = || act(cx, |_: &mut Self, _, cx| cx.emit(Welcomed));
        let camera = Switch::new(
            "camera",
            settings.webcam,
            change(cx, |screen: &mut Self, on: &bool, _, cx| {
                let on = *on;
                screen.studio.update(cx, |studio, cx| studio.change_settings(|s| s.webcam = on, cx));
            }),
        );
        let microphone = OptionRow::new(
            words.microphone(),
            if studio.is_mute() {
                Badge::new(words.not_heard()).tone(BadgeTone::Warning)
            } else {
                Badge::new(words.ready()).tone(BadgeTone::Success)
            },
        )
        .icon(Icon::Microphone);
        let microphone = if studio.is_mute() {
            microphone.warning(words.no_microphone())
        } else {
            microphone.detail(words.default_microphone())
        };
        let choose = act(cx, |_: &mut Self, _, cx| {
            let options = PathPromptOptions { files: false, directories: true, multiple: false, prompt: None };
            let answer = cx.prompt_for_paths(options);
            cx.spawn(async move |screen, cx| {
                let Ok(Ok(Some(mut paths))) = answer.await else { return };
                let Some(path) = paths.pop() else { return };
                let _ = screen.update(cx, |screen: &mut Self, cx| {
                    screen.studio.update(cx, |studio, cx| studio.change_settings(|s| s.video_folder = path, cx));
                });
            })
            .detach();
        });
        let folder = Button::new("folder", words.change_it()).tone(Tone::Secondary).on_click(choose);
        let rows = [
            OptionRow::new(words.webcam(), camera)
                .icon(Icon::Webcam)
                .detail(self.camera.clone().unwrap_or_else(|| words.no_camera().to_owned())),
            microphone,
            OptionRow::new(words.video_folder(), folder)
                .icon(Icon::Folder)
                .detail(studio.video_folder().to_string_lossy().into_owned()),
        ];
        let keys = [Deed::Picture, Deed::Video].map(|deed| {
            let keys = hotkey_text(settings.hotkeys.get(deed));
            ShortcutRow::new(words.deed_long(deed)).keys(keys.split(" + ").map(str::to_owned).collect::<Vec<_>>())
        });
        WindowFrame::new()
            .child(title_bar(words.welcome(), done(), cx))
            .child(
                div()
                    .id("welcome")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(d.region_gap)
                    .p(d.card_padding)
                    .child(div().text(&look.text.heading_20).child(words.check_once()))
                    .child(OptionList::new(rows))
                    .child(ShortcutList::new(words.two_keys(), keys)),
            )
            .child(
                WindowBar::bottom().end(
                    Button::new("all-good", words.all_good()).icon(Icon::Check).tone(Tone::Accent).on_click(done()),
                ),
            )
    }
}

//! The first start: what is needed for a recording is looked at once, before it is needed.

use allied_gpui::{
    Badge, BadgeTone, Button, ButtonSize, Icon, Look, OptionList, OptionRow, Progress, ProgressTone, ShortcutList,
    ShortcutRow, Styling, Switch, Tone, WindowBar, WindowFrame,
};
use arrodes_core::port::{Loudness, POLL};
use arrodes_core::settings::{hotkey_text, Deed};
use gpui_kit::{
    div, App, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, Render,
    StatefulInteractiveElement, Styled, Task, Window,
};

use super::support::{act, change, title_bar, Titled};
use crate::studio::Studio;

/// The person has seen it.
pub struct Welcomed;

pub struct WelcomeScreen {
    studio: Entity<Studio>,
    /// The name of the first camera; `None` while it is looked for, and then when there is none.
    camera: Option<String>,
    /// How loud the microphone is now; `None` when the system does not tell.
    loud: Option<f32>,
    _turn: Task<()>,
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
        let microphone = studio.read(cx).system().microphone.clone();
        let chosen = Some(studio.read(cx).settings().microphone_id.clone()).filter(|id| !id.is_empty());
        let turn = cx.spawn(async move |screen, cx| {
            let ear = cx.background_executor().spawn(async move { microphone.listen(chosen.as_deref()) }).await;
            let Some(ear): Option<Box<dyn Loudness>> = ear else { return };
            loop {
                cx.background_executor().timer(POLL).await;
                let now = ear.now();
                let shown = screen.update(cx, |screen: &mut Self, cx| {
                    // it falls slowly, so that a short word can be seen
                    let last = screen.loud.unwrap_or_default();
                    let next = now.max(last * 0.85);
                    if (next - last).abs() > 0.002 || screen.loud.is_none() {
                        screen.loud = Some(next);
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
        });
        Self { studio, camera: None, loud: None, _turn: turn }
    }
}

impl Titled for WelcomeScreen {
    fn title(&self, cx: &App) -> String {
        self.studio.read(cx).words().welcome().to_owned()
    }

    fn closing(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        cx.emit(Welcomed);
    }
}

impl Render for WelcomeScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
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
                Badge::new(words.not_heard()).tone(BadgeTone::Warning).into_any_element()
            } else if let Some(loud) = self.loud {
                // a voice is far from the loudest a microphone can take
                let part = (loud * 3.0).min(1.0);
                div().w(look.part.camera_small).child(Progress(part, ProgressTone::Success)).into_any_element()
            } else {
                Badge::new(words.ready()).tone(BadgeTone::Success).into_any_element()
            },
        )
        .icon(Icon::Microphone);
        let microphone = if studio.is_mute() {
            microphone.warning(words.no_microphone())
        } else {
            microphone.detail(if self.loud.is_some() { words.say_something() } else { words.default_microphone() })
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
        let folder =
            Button::new("folder", words.change_it()).tone(Tone::Secondary).size(ButtonSize::Small).on_click(choose);
        let camera_detail = match &self.camera {
            Some(name) => words.you_will_see_yourself(name),
            None => words.no_camera().to_owned(),
        };
        let rows = [
            OptionRow::new(words.webcam(), camera).icon(Icon::VideoCamera).detail(camera_detail),
            microphone,
            OptionRow::new(words.save_to(), folder)
                .icon(Icon::Folder)
                .detail(studio.video_folder().to_string_lossy().into_owned()),
        ];
        let keys = [Deed::Picture, Deed::Video].map(|deed| {
            let keys = hotkey_text(settings.hotkeys.get(deed));
            ShortcutRow::new(words.deed_long(deed)).keys(keys.split(" + ").map(str::to_owned).collect::<Vec<_>>())
        });
        WindowFrame::new()
            .children(title_bar(self, window, cx))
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
                    .child(div().text(&look.text.heading_24).child(words.check_once()))
                    .child(OptionList::new(rows))
                    .child(ShortcutList::new(words.two_keys(), keys)),
            )
            .child(
                WindowBar::bottom()
                    .child(
                        Button::new("not-now", words.not_now())
                            .tone(Tone::Ghost)
                            .size(ButtonSize::Large)
                            .on_click(done()),
                    )
                    .end(
                        Button::new("all-good", words.all_good())
                            .icon(Icon::Check)
                            .tone(Tone::Accent)
                            .size(ButtonSize::Large)
                            .on_click(done()),
                    ),
            )
    }
}

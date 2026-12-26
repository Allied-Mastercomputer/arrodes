//! The settings.

use std::path::{Path, PathBuf};

use allied_gpui::{Button, Icon, Look, OptionList, OptionRow, Select, Styling, Switch, Tone, WindowFrame, WindowNav};
use arrodes_core::settings::{hotkey_from, hotkey_text, Appearance, Deed, Held, KeysPlace, Language, Naming, Settings};
use gpui_kit::{
    div, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, PathPromptOptions,
    Render, StatefulInteractiveElement, Styled, Window,
};

use super::support::{act, change, hint, title_bar};
use crate::studio::{Studio, StudioEvent};
use crate::words::Words;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Hotkeys,
    Recording,
    Files,
    General,
}

const PAGES: [Page; 4] = [Page::Hotkeys, Page::Recording, Page::Files, Page::General];

pub struct PreferencesScreen {
    studio: Entity<Studio>,
    page: Page,
    /// The deed whose new keys are awaited.
    typing: Option<Deed>,
    /// The deed that already has the keys which were just typed for another one.
    taken: Option<(Deed, Deed)>,
    focus: FocusHandle,
}

impl PreferencesScreen {
    pub fn new(studio: Entity<Studio>, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |_, _, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::SettingsChanged) {
                cx.notify();
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.on_release(|screen, cx| screen.studio.update(cx, |studio, _| studio.set_typing_hotkey(false))).detach();
        Self { studio, page: Page::Hotkeys, typing: None, taken: None, focus }
    }

    fn set(&self, change: impl FnOnce(&mut Settings), cx: &mut Context<'_, Self>) {
        self.studio.update(cx, |studio, cx| studio.change_settings(change, cx));
    }

    fn await_keys(&mut self, deed: Option<Deed>, cx: &mut Context<'_, Self>) {
        self.typing = deed;
        self.studio.update(cx, |studio, _| studio.set_typing_hotkey(deed.is_some()));
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<'_, Self>) {
        let Some(deed) = self.typing else { return };
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        if key == "escape" {
            self.await_keys(None, cx);
            return;
        }
        let held = Held { control: held.control, alt: held.alt, shift: held.shift, system: held.platform };
        let Some(keys) = hotkey_from(held, key) else { return };
        let set = self.studio.update(cx, |studio, cx| studio.set_hotkey(deed, keys, cx));
        self.taken = set.err().map(|other| (deed, other));
        self.await_keys(None, cx);
    }

    /// A row that offers the values of one setting.
    fn choice<T: Copy + PartialEq + 'static>(
        id: &'static str,
        label: &'static str,
        options: &[(T, String)],
        now: T,
        set: fn(&mut Settings, T),
        cx: &Context<'_, Self>,
    ) -> OptionRow {
        let look = Look::of(cx);
        let values: Vec<T> = options.iter().map(|(value, _)| *value).collect();
        let chosen = values.iter().position(|value| *value == now).unwrap_or_default();
        let select = Select::new(
            id,
            options.iter().map(|(_, name)| name.clone()),
            chosen,
            change(cx, move |screen: &mut Self, chosen: &usize, _, cx| {
                let value = values[*chosen];
                screen.set(|settings| set(settings, value), cx);
            }),
        );
        OptionRow::new(label, div().w(look.part.column_label).child(select))
    }

    fn folder(
        id: &'static str,
        label: &'static str,
        now: &Path,
        set: fn(&mut Settings, PathBuf),
        cx: &Context<'_, Self>,
    ) -> OptionRow {
        let name = now.file_name().unwrap_or(now.as_os_str()).to_string_lossy().into_owned();
        let choose = act(cx, move |_: &mut Self, _, cx| {
            let options = PathPromptOptions { files: false, directories: true, multiple: false, prompt: None };
            let answer = cx.prompt_for_paths(options);
            cx.spawn(async move |screen, cx| {
                let Ok(Ok(Some(mut paths))) = answer.await else { return };
                let Some(path) = paths.pop() else { return };
                let _ = screen.update(cx, |screen, cx| screen.set(|settings| set(settings, path), cx));
            })
            .detach();
        });
        let button = Button::new(id, name).icon(Icon::Folder).tone(Tone::Secondary).on_click(choose);
        OptionRow::new(label, button).detail(now.to_string_lossy().into_owned())
    }

    fn hotkeys(&self, words: Words, cx: &Context<'_, Self>) -> Vec<OptionRow> {
        let studio = self.studio.read(cx);
        let refused = studio.refused_hotkeys();
        Deed::ALL
            .into_iter()
            .map(|deed| {
                let typing = self.typing == Some(deed);
                let keys = hotkey_text(studio.settings().hotkeys.get(deed));
                let await_keys = act(cx, move |screen: &mut Self, window, cx| {
                    screen.taken = None;
                    screen.await_keys((!typing).then_some(deed), cx);
                    window.focus(&screen.focus, cx);
                });
                let label = if typing { words.press_new_keys().to_owned() } else { keys };
                let button = Button::new(words.deed(deed), label).tone(Tone::Secondary).on_click(await_keys);
                let row = OptionRow::new(words.deed_long(deed), button);
                match self.taken {
                    Some((wanted, other)) if wanted == deed => row.warning(words.keys_belong_to(other)),
                    _ if refused.contains(&deed) => row.warning(words.hotkey_taken()),
                    _ if deed == Deed::Picture => row.detail(words.capture_detail()),
                    _ => row,
                }
            })
            .collect()
    }

    #[allow(clippy::too_many_lines, reason = "one place says what stands where")]
    fn rows(&self, words: Words, cx: &Context<'_, Self>) -> Vec<OptionRow> {
        let studio = self.studio.read(cx);
        let s = studio.settings();
        let megabytes = [20, 50, 10].map(|n| (n, format!("{n} MB")));
        match self.page {
            Page::Hotkeys => self.hotkeys(words, cx),
            Page::Recording => vec![
                Self::choice("limit", words.limit_of_fit(), &megabytes, s.limit_mb, |s, v| s.limit_mb = v, cx)
                    .detail(words.limit_hint()),
                Self::choice(
                    "fps",
                    words.frames_per_second(),
                    &[30, 60, 15].map(|n: u32| (n, n.to_string())),
                    s.fps,
                    |s, v| s.fps = v,
                    cx,
                )
                .detail(words.without_fit()),
                Self::choice(
                    "countdown",
                    words.countdown(),
                    &[(3, words.seconds(3)), (5, words.seconds(5)), (0, words.no_countdown().to_owned())],
                    s.countdown,
                    |s, v| s.countdown = v,
                    cx,
                ),
                Self::choice(
                    "keys-place",
                    words.keys_place(),
                    &[
                        (KeysPlace::Center, words.bottom_center().to_owned()),
                        (KeysPlace::Left, words.bottom_left().to_owned()),
                        (KeysPlace::Right, words.bottom_right().to_owned()),
                    ],
                    s.keys_place,
                    |s, v| s.keys_place = v,
                    cx,
                ),
            ],
            Page::Files => vec![
                Self::folder(
                    "picture-folder",
                    words.picture_folder(),
                    studio.picture_folder(),
                    |s, path| s.picture_folder = path,
                    cx,
                ),
                Self::folder(
                    "video-folder",
                    words.video_folder(),
                    studio.video_folder(),
                    |s, path| s.video_folder = path,
                    cx,
                ),
                Self::choice(
                    "naming",
                    words.file_name(),
                    &[
                        (Naming::Time, words.name_time().to_owned()),
                        (Naming::WindowAndTime, words.name_window().to_owned()),
                    ],
                    s.naming,
                    |s, v| s.naming = v,
                    cx,
                ),
                Self::choice(
                    "keep",
                    words.throw_away(),
                    &[(0, words.never().to_owned()), (30, words.after_days(30)), (90, words.after_days(90))],
                    s.keep_days,
                    |s, v| s.keep_days = v,
                    cx,
                )
                .detail(words.throw_away_hint()),
            ],
            Page::General => vec![
                Self::choice(
                    "language",
                    words.language(),
                    &[(Language::English, "English".to_owned()), (Language::Vietnamese, "Tiếng Việt".to_owned())],
                    s.language,
                    |s, v| s.language = v,
                    cx,
                ),
                Self::choice(
                    "appearance",
                    words.appearance(),
                    &[
                        (Appearance::Dark, words.dark().to_owned()),
                        (Appearance::Light, words.light().to_owned()),
                        (Appearance::System, words.follow_system().to_owned()),
                    ],
                    s.appearance,
                    |s, v| s.appearance = v,
                    cx,
                ),
                OptionRow::new(
                    words.open_at_login(),
                    Switch::new(
                        "open-at-login",
                        s.open_at_login,
                        change(cx, |screen: &mut Self, on: &bool, _, cx| {
                            let on = *on;
                            screen.set(|settings| settings.open_at_login = on, cx);
                        }),
                    ),
                )
                .detail(words.open_at_login_hint()),
                Self::choice(
                    "card",
                    words.quick_card(),
                    &[(8, words.seconds(8)), (15, words.seconds(15)), (0, words.until_closed().to_owned())],
                    s.card_seconds,
                    |s, v| s.card_seconds = v,
                    cx,
                ),
            ],
        }
    }
}

impl Render for PreferencesScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let words = self.studio.read(cx).words();
        let names = [words.hotkeys(), words.recording_and_export(), words.files(), words.general()];
        let page = PAGES.iter().position(|page| *page == self.page).unwrap_or_default();
        let foot = if self.page == Page::Hotkeys { words.click_hotkey() } else { words.applies_at_once() };
        WindowFrame::new().child(title_bar(words.settings(), |window, _| window.remove_window(), cx)).child(
            div()
                .id("preferences")
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|screen, event: &KeyDownEvent, _, cx| screen.key(event, cx)))
                .flex()
                .flex_1()
                .min_h_0()
                .child(WindowNav::new(
                    names,
                    page,
                    change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                        screen.page = PAGES[*chosen];
                        screen.await_keys(None, cx);
                    }),
                ))
                .child(
                    div()
                        .id("page")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .overflow_y_scroll()
                        .gap(d.section_gap)
                        .p(d.region_gap)
                        .child(div().text(&look.text.heading_20).child(names[page]))
                        .child(OptionList::new(self.rows(words, cx)))
                        .child(hint(foot, cx)),
                ),
        )
    }
}

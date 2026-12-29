//! The last moments: whether they are always kept, how long and of what, and the button that saves them.

use allied_gpui::{Button, Icon, Kbd, Look, OptionList, OptionRow, Segmented, Styling, Switch, Tone, WindowBar};
use arrodes_core::settings::{hotkey_text, Deed};
use gpui_kit::{
    div, AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window,
};

use super::support::{act, change, hint, place};
use crate::studio::{Purpose, Studio};

/// The lengths that are offered, in seconds.
const LENGTHS: [u64; 3] = [15, 30, 60];

pub struct MomentsScreen {
    studio: Entity<Studio>,
}

impl MomentsScreen {
    pub fn new(studio: Entity<Studio>, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |_, _, _, cx| cx.notify()).detach();
        Self { studio }
    }

    fn section(title: &'static str, content: impl IntoElement, cx: &Context<'_, Self>) -> AnyElement {
        let look = Look::of(cx);
        div()
            .flex()
            .flex_col()
            .gap(look.density.row_gap)
            .child(div().text(&look.text.label_13_strong).child(title))
            .child(div().flex().child(content))
            .into_any_element()
    }

    /// What there is to be saved now. It grows until as much is kept as was asked for.
    fn kept(&self, cx: &Context<'_, Self>) -> String {
        let studio = self.studio.read(cx);
        let (words, seconds) = (studio.words(), studio.settings().replay_seconds);
        if !studio.settings().replay {
            return words.keeping_is_off().to_owned();
        }
        let kept = studio.kept().unwrap_or(seconds);
        if kept < seconds {
            words.kept_so_far(kept)
        } else {
            words.keeping_moments(seconds)
        }
    }
}

impl Render for MomentsScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let studio = self.studio.read(cx);
        let (words, on, seconds) = (studio.words(), studio.settings().replay, studio.settings().replay_seconds);
        let keep = Switch::new(
            "keep-moments",
            on,
            change(cx, |screen: &mut Self, on: &bool, _, cx| {
                let on = *on;
                screen.studio.update(cx, |studio, cx| studio.change_settings(|s| s.replay = on, cx));
            }),
        );
        let keep = OptionRow::new(words.always_keep(), keep).icon(Icon::History).detail(words.always_keep_hint());
        let lengths = Segmented::new(
            "length",
            LENGTHS.map(|length| words.seconds(length)),
            LENGTHS.iter().position(|length| *length == seconds),
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                let length = LENGTHS[*chosen];
                screen.studio.update(cx, |studio, cx| studio.change_settings(|s| s.replay_seconds = length, cx));
            }),
        );
        let monitors = studio.system().screen.monitors();
        let kept = studio.replay_place().map(|(_, area)| area);
        let names = (1..=monitors.len()).map(|n| words.monitor_number(n)).chain([words.region().to_owned()]);
        let places = Segmented::new(
            "place",
            names.collect::<Vec<_>>(),
            monitors.iter().position(|monitor| Some(monitor.area) == kept).unwrap_or(monitors.len()),
            change(cx, move |screen: &mut Self, chosen: &usize, _, cx| {
                let area = monitors.get(*chosen).map(|monitor| monitor.area);
                screen.studio.update(cx, |studio, cx| match area {
                    Some(area) => studio.change_settings(|settings| settings.replay_area = Some(area.into()), cx),
                    None => studio.begin(Purpose::Moments, cx),
                });
            }),
        );
        let save = Button::new("save", words.save_moments(seconds))
            .icon(Icon::Download)
            .tone(Tone::Accent)
            .disabled(!studio.keeps_replay())
            .on_click(act(cx, |screen: &mut Self, _, cx| screen.studio.update(cx, Studio::save_replay)));
        let keys = hotkey_text(studio.settings().hotkeys.get(Deed::Replay));
        let keys = keys.split(" + ").filter(|key| !key.is_empty()).map(|key| Kbd(key.to_owned().into()));
        let keys = div().flex().gap(d.inset_tight).children(keys.collect::<Vec<_>>());
        place()
            .child(
                div()
                    .id("moments")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(d.section_gap)
                    .p(d.card_padding)
                    .child(div().text(&look.text.heading_20).child(words.last_moments()))
                    .child(OptionList::new([keep]))
                    .child(Self::section(words.keep_so_long(), lengths, cx))
                    .child(Self::section(words.kept_from(), places, cx)),
            )
            .child(WindowBar::bottom().child(hint(self.kept(cx), cx)).end(keys).end(save))
    }
}

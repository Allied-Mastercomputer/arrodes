//! The last moments: whether they are always kept, how long and of what, and the button that saves them.

use allied_gpui::{
    Button, ButtonSize, ChipGroup, Icon, Look, OptionList, OptionRow, Switch, TimelineBlock, TimelineRow, Tone,
    WindowFrame,
};
use gpui_kit::{
    div, prelude::FluentBuilder, AnyElement, App, Context, Entity, EventEmitter, InteractiveElement, IntoElement,
    ParentElement, Render, StatefulInteractiveElement, Styled, Window,
};

use super::support::{act, change, title_bar, Titled};
use crate::studio::{Purpose, Studio};

/// The lengths that are offered, in seconds.
const LENGTHS: [u64; 3] = [15, 30, 60];

pub struct MomentsClosed;

pub struct MomentsScreen {
    studio: Entity<Studio>,
}

impl EventEmitter<MomentsClosed> for MomentsScreen {}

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
            .child(allied_gpui::Styling::text(div(), &look.text.label_13_strong).child(title))
            .child(content)
            .into_any_element()
    }

    /// What there is to be saved now. It grows until as much is kept as was asked for.
    fn strip(&self, cx: &Context<'_, Self>) -> TimelineRow {
        let studio = self.studio.read(cx);
        let (words, seconds, on) = (studio.words(), studio.settings().replay_seconds, studio.settings().replay);
        let kept = studio.kept().unwrap_or(if on { seconds } else { 0 });
        #[allow(clippy::cast_precision_loss, reason = "a minute at most")]
        let begin = 1.0 - kept.min(seconds) as f32 / seconds.max(1) as f32;
        let label = if !on {
            words.keeping_is_off().to_owned()
        } else if kept < seconds {
            words.kept_so_far(kept)
        } else {
            words.keeping_moments(seconds)
        };
        let row = TimelineRow::new(Icon::History, words.last_so_long(seconds)).tall();
        row.when(on, |row| row.child(TimelineBlock::new("kept", label, (begin.min(0.95), 1.0), |_, _| {})))
    }
}

impl Titled for MomentsScreen {
    fn title(&self, cx: &App) -> String {
        self.studio.read(cx).words().last_moments().to_owned()
    }

    fn closing(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        cx.emit(MomentsClosed);
    }
}

impl Render for MomentsScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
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
        let lengths = ChipGroup::new(
            "length",
            LENGTHS.map(|length| words.seconds(length)),
            LENGTHS.iter().position(|length| *length == seconds).unwrap_or(1),
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                let length = LENGTHS[*chosen];
                screen.studio.update(cx, |studio, cx| studio.change_settings(|s| s.replay_seconds = length, cx));
            }),
        );
        let monitors = studio.system().screen.monitors();
        let kept = studio.replay_place().map(|(_, area)| area);
        let names = (1..=monitors.len()).map(|n| words.monitor_number(n)).chain([words.region().to_owned()]);
        let places = ChipGroup::new(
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
            .size(ButtonSize::ExtraLarge)
            .tone(Tone::Accent)
            .wide()
            .disabled(!studio.keeps_replay())
            .on_click(act(cx, |screen: &mut Self, _, cx| screen.studio.update(cx, Studio::save_replay)));
        WindowFrame::new()
            .children(title_bar(self, window, cx))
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
                    .child(OptionList::new([keep]))
                    .child(self.strip(cx))
                    .child(Self::section(words.keep_so_long(), lengths, cx))
                    .child(Self::section(words.kept_from(), places, cx)),
            )
            .child(div().flex().flex_none().p(d.card_padding).child(save))
    }
}

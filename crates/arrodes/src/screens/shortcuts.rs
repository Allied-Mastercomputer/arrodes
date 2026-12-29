//! All keys and what the mouse does, on one sheet. F1 opens it from every window.

use allied_gpui::{Button, Icon, Look, ShortcutList, ShortcutRow, Tone, WindowBar, WindowFrame};
use arrodes_core::settings::{hotkey_text, Deed};
use gpui_kit::{
    div, App, Context, Entity, EventEmitter, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Render, StatefulInteractiveElement, Styled, Window,
};

use super::support::{act, hint, title_bar, Titled};
use crate::studio::Studio;
use crate::words::Words;

pub enum ShortcutsEvent {
    Closed,
    /// The page of the settings where the keys are changed.
    Change,
}

pub struct ShortcutsScreen {
    studio: Entity<Studio>,
    focus: FocusHandle,
}

impl EventEmitter<ShortcutsEvent> for ShortcutsScreen {}

impl ShortcutsScreen {
    pub fn new(studio: Entity<Studio>, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |_, _, _, cx| cx.notify()).detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self { studio, focus }
    }

    fn deeds(&self, title: &'static str, deeds: &[Deed], words: Words, cx: &Context<'_, Self>) -> ShortcutList {
        let hotkeys = &self.studio.read(cx).settings().hotkeys;
        let rows = deeds.iter().map(|deed| {
            let keys = hotkeys.get(*deed);
            let row = ShortcutRow::new(words.deed_long(*deed));
            if keys.is_empty() {
                row.unset(words.not_set())
            } else {
                row.keys(hotkey_text(keys).split(" + ").map(str::to_owned).collect::<Vec<_>>())
            }
        });
        ShortcutList::new(title, rows.collect::<Vec<_>>())
    }

    fn keys(title: &'static str, rows: &[(&'static str, &[&'static str])]) -> ShortcutList {
        let rows = rows.iter().map(|(name, keys)| ShortcutRow::new(*name).keys(keys.iter().copied()));
        ShortcutList::new(title, rows.collect::<Vec<_>>())
    }

    fn mouse(words: Words) -> ShortcutList {
        let rows = [
            (words.over_a_mark(), words.four_arrows(), words.over_a_mark_does()),
            (words.over_a_corner(), words.two_arrows(), words.over_a_corner_does()),
            (words.over_an_end(), words.cross(), words.over_an_end_does()),
            (words.over_the_turn(), words.a_hand(), words.over_the_turn_does()),
            (words.in_words(), words.text_cursor(), words.in_words_does()),
        ];
        let rows = rows.map(|(name, gesture, detail)| ShortcutRow::new(name).gesture(gesture).detail(detail));
        ShortcutList::new(words.marks_with_mouse(), rows)
    }
}

impl ShortcutsScreen {
    /// What the mouse does on the timeline of a video.
    fn timeline(words: Words) -> ShortcutList {
        let rows = [
            ShortcutRow::new(words.move_a_block()).gesture(words.drag_it()),
            ShortcutRow::new(words.longer_or_shorter()).gesture(words.drag_an_end()),
            ShortcutRow::new(words.hold_at_what_is_near()).gesture(words.by_itself()).detail(words.what_is_near()),
            ShortcutRow::new(words.move_freely_past()).keys(["Alt"]).detail(words.held_while_dragging()),
            ShortcutRow::new(words.see_close_marks()).gesture(words.press_their_number()),
        ];
        ShortcutList::new(words.on_the_timeline(), rows)
    }
}

impl Titled for ShortcutsScreen {
    fn title(&self, cx: &App) -> String {
        self.studio.read(cx).words().hotkeys().to_owned()
    }

    fn closing(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        cx.emit(ShortcutsEvent::Closed);
    }
}

impl Render for ShortcutsScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let words = self.studio.read(cx).words();
        let column = || div().flex().flex_1().flex_col().min_w_0().gap(d.region_gap);
        let everywhere = [Deed::Picture, Deed::Video, Deed::Replay, Deed::LastRegion, Deed::Steps];
        let recording = [Deed::Pause, Deed::Draw, Deed::Mark, Deed::HideKeys];
        let left = column()
            .child(self.deeds(words.everywhere(), &everywhere, words, cx))
            .child(Self::keys(
                words.while_picking(),
                &[(words.whole_screen(), &["Enter"]), (words.same_region(), &["R"]), (words.cancel(), &["Esc"])],
            ))
            .child(Self::mouse(words))
            .child(Self::timeline(words));
        let right = column()
            .child(self.deeds(words.while_recording(), &recording, words, cx))
            .child(Self::keys(
                words.on_a_picture(),
                &[
                    (words.choose_and_move(), &["V"]),
                    (words.shape(), &["R"]),
                    (words.arrow(), &["A"]),
                    (words.pen(), &["P"]),
                    (words.text(), &["T"]),
                    (words.number_bubble_emoji(), &["N"]),
                    (words.hide_what_is_private(), &["B"]),
                    (words.point_it_out(), &["S"]),
                    (words.crop(), &["C"]),
                    (words.undo(), &["Ctrl", "Z"]),
                    (words.redo(), &["Ctrl", "Y"]),
                    (words.one_more_of_it(), &["Ctrl", "D"]),
                    (words.remove(), &["Del"]),
                    (words.move_by_one(), &["↑", "↓", "←", "→"]),
                    (words.move_by_ten(), &["Shift", "↑"]),
                ],
            ))
            .child(Self::keys(
                words.while_dragging(),
                &[(words.keep_the_shape(), &["Shift"]), (words.around_the_middle(), &["Alt"])],
            ))
            .child(Self::keys(
                words.in_the_editor(),
                &[
                    (words.play(), &["Space"]),
                    (words.split_here(), &["S"]),
                    (words.mark_this_moment(), &["M"]),
                    (words.remove_this_part(), &["Del"]),
                    (words.one_frame(), &["←", "→"]),
                    (words.ten_frames(), &["Shift", "←"]),
                    (words.save_a_copy(), &["Ctrl", "Shift", "S"]),
                    (words.export(), &["Ctrl", "E"]),
                ],
            ));
        let change = act(cx, |_: &mut Self, _, cx| cx.emit(ShortcutsEvent::Change));
        WindowFrame::new()
            .children(title_bar(self, window, cx))
            .child(
                div()
                    .id("shortcuts")
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                        if event.keystroke.key == "escape" {
                            cx.emit(ShortcutsEvent::Closed);
                        }
                    }))
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .overflow_y_scroll()
                    .gap(d.region_gap)
                    .p(d.card_padding)
                    .child(left)
                    .child(right),
            )
            .child(
                WindowBar::bottom().child(hint(words.press_f1(), cx)).end(
                    Button::new("change", words.change_shortcuts())
                        .tone(Tone::Secondary)
                        .icon(Icon::Keys)
                        .on_click(change),
                ),
            )
    }
}

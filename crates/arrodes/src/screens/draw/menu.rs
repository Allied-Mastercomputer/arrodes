//! What can be done with a mark, where the right button was pressed on it.

use allied_gpui::{Icon, Look, Menu, MenuItem, MenuSeparator};
use arrodes_core::drawing::hand::Hand;
use gpui_kit::{anchored, deferred, div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Styled};

use super::DrawScreen;
use crate::screens::support::act;
use crate::screens::tools::{hold_fast, Drawn, Open};
use crate::words::Words;

impl DrawScreen {
    /// The menu at the pointer. Near an edge it opens to the other side.
    pub(super) fn mark_menu(&self, words: Words, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let at = self.asked_at?;
        let sheet = &self.work.hand.sheet;
        if sheet.chosen().is_empty() {
            return None;
        }
        let entry = |id: &'static str, name: &'static str, icon, edit: fn(&mut Hand)| {
            let run = act(cx, move |screen: &mut Self, _, cx| {
                screen.asked_at = None;
                screen.edit(edit, cx);
            });
            MenuItem::new(id, name, run).icon(icon)
        };
        let copy = act(cx, |screen: &mut Self, _, cx| {
            screen.asked_at = None;
            screen.keep_marks(cx);
            cx.notify();
        });
        let about = act(cx, |screen: &mut Self, _, cx| {
            (screen.asked_at, screen.open) = (None, Some(Open::More));
            cx.notify();
        });
        let (icon, name) = if self.has_details() {
            (Icon::Gear, words.everything_about())
        } else {
            (Icon::Ellipsis, words.more_about())
        };
        let about = MenuItem::new("mark-about", name, about).icon(icon);
        let about = if sheet.only_chosen().is_some() { about } else { about.disabled() };
        let menu = Menu::new()
            .child(MenuItem::new("mark-copy", words.copy(), copy).icon(Icon::Copy).keys(["Ctrl", "C"]))
            .child(
                entry("mark-twin", words.one_more_of_it(), Icon::CopyPlus, |hand| hand.sheet.duplicate_chosen())
                    .keys(["Ctrl", "D"]),
            )
            .child(MenuSeparator)
            .child(entry("mark-front", words.in_front(), Icon::BringToFront, |hand| hand.sheet.order_chosen(true)))
            .child(entry("mark-behind", words.behind(), Icon::SendToBack, |hand| hand.sheet.order_chosen(false)))
            .child(entry("mark-fast", words.hold_fast(), Icon::Lock, hold_fast))
            .child(MenuSeparator)
            .child(about)
            .child(MenuSeparator)
            .child(
                entry("mark-remove", words.remove(), Icon::Trash, |hand| hand.sheet.remove_chosen())
                    .danger()
                    .keys(["Del"]),
            );
        let away = cx.listener(|screen: &mut Self, _, _, cx| {
            screen.asked_at = None;
            cx.notify();
        });
        let shell = div().occlude().w(Look::of(cx).part.popover_width).on_mouse_down_out(away).child(menu);
        Some(deferred(anchored().position(at).child(shell)).into_any_element())
    }
}

//! What stands in the ring, seen as it will be, and how it is called.

use std::sync::Arc;

use allied_gpui::{
    ActionRing, Button, ButtonSize, Icon, Kbd, Look, Menu, MenuItem, OptionList, OptionRow, OrderList, RingAction,
    Segmented, Styling, Switch, Tone,
};
use arrodes_core::port::{Monitor, Seen};
use arrodes_core::ring::{RingDeed, RingSettings, LEAST, MOST};
use arrodes_core::settings::{hotkey_text, Deed, Hotkeys};
use gpui_kit::{
    deferred, div, img, prelude::FluentBuilder, AnyElement, Context, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, RenderImage, Styled, StyledImage, Window,
};

use super::{PreferencesEvent, PreferencesScreen};
use crate::screens::ring::{deed_face, side_of};
use crate::screens::support::{act, change, to_image};
use crate::words::Words;

/// The picture of the desktop behind the ring, at most as large as this.
const GROUND: (u32, u32) = (960, 540);

/// What is looked at on the page; none of it is a setting.
#[derive(Default)]
pub(super) struct RingPage {
    /// Half a ring on the edge, and not the whole one.
    edge: bool,
    chosen: Option<RingDeed>,
    /// The list of what can be added is open.
    adding: bool,
    ground: Option<Arc<RenderImage>>,
    /// Why the keys that were just pressed do not do.
    pub(super) wrong: Option<String>,
}

impl PreferencesScreen {
    /// The ring is shown over the desktop of the person.
    pub(super) fn look_at_desktop(&self, cx: &Context<'_, Self>) {
        let screen = self.studio.read(cx).system().screen.clone();
        let job = cx.background_executor().spawn(async move {
            let monitors = screen.monitors();
            let main = monitors.iter().find(|monitor: &&Monitor| monitor.primary).or(monitors.first())?;
            screen.preview(Seen::Monitor(main.id), GROUND)
        });
        cx.spawn(async move |screen, cx| {
            let picture = job.await;
            let _ = screen.update(cx, |screen, cx| {
                screen.ring.ground = picture.as_ref().map(to_image);
                cx.notify();
            });
        })
        .detach();
    }

    fn change_ring(&self, change: impl FnOnce(&mut RingSettings), cx: &mut Context<'_, Self>) {
        self.set(|settings| change(&mut settings.ring), cx);
    }

    pub(super) fn ring_page(&self, words: Words, window: &Window, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let look = Look::of(cx);
        let d = &look.density;
        let deeds = self.studio.read(cx).settings().ring.shown();
        let seen = change(cx, |screen: &mut Self, at: &usize, _, cx| {
            screen.ring.edge = *at == 1;
            cx.notify();
        });
        let show = act(cx, |_: &mut Self, _, cx| cx.emit(PreferencesEvent::Lesson));
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .child(Segmented::new("seen", [words.the_ring(), words.on_the_edge()], usize::from(self.ring.edge), seen))
            .child(Button::new("show-me", words.show_me_how()).icon(Icon::Play).tone(Tone::Secondary).on_click(show));
        let body = div()
            .flex()
            .gap(d.card_padding)
            .child(self.stage(&deeds, words, window, cx))
            .child(div().flex_none().w(look.part.menu_width).child(self.order(&deeds, words, cx)));
        let both = div().flex().flex_col().flex_none().gap(d.section_gap).child(head).child(body);
        vec![both.into_any_element(), self.ways_to_call(words, cx).into_any_element()]
    }

    /// The ring as it will be, over the desktop.
    fn stage(&self, deeds: &[RingDeed], words: Words, window: &Window, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let chosen = self.ring.chosen.and_then(|chosen| deeds.iter().position(|deed| *deed == chosen)).unwrap_or(0);
        let choose = |at: &Option<usize>, screen: &mut Self, cx: &mut Context<'_, Self>| {
            if let Some(deed) = at.and_then(|at| screen.studio.read(cx).settings().ring.shown().get(at).copied()) {
                screen.ring.chosen = Some(deed);
                cx.notify();
            }
        };
        let mut ring = ActionRing::new(
            "sample",
            words.open_arrodes(),
            crate::brand::logo(d.region_gap * 2.0, window),
            Some(chosen),
            |_, _, _| {},
            change(cx, move |screen: &mut Self, at: &Option<usize>, _, cx| choose(at, screen, cx)),
        )
        .follows(false)
        .calm(!self.studio.read(cx).system().own_windows.wants_motion());
        for deed in deeds {
            let (icon, label) = deed_face(*deed, words);
            let action = RingAction::new(icon, label);
            let records = matches!(deed, RingDeed::Video | RingDeed::Again);
            ring = ring.action(if records { action.danger() } else { action });
        }
        let ground = self.ring.ground.clone().map(|picture| {
            img(picture).absolute().top_0().left_0().size_full().object_fit(ObjectFit::Cover).rounded(look.radius.card)
        });
        let place = div().absolute().top_0().left_0().bottom_0().flex().items_center();
        let place = if self.ring.edge {
            place.child(ring.edge(side_of(self.studio.read(cx).settings().ring.edge.side)))
        } else {
            place.right_0().justify_center().pb(d.region_gap).child(ring)
        };
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h(look.part.action_ring_half + d.region_gap * 2.0)
            .overflow_hidden()
            .rounded(look.radius.card)
            .bg(look.color.surface_sunken)
            .children(ground)
            .child(place)
    }

    /// What is in it, in the order of the numbers.
    fn order(&self, deeds: &[RingDeed], words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let d = &look.density;
        let chosen = self.ring.chosen.and_then(|chosen| deeds.iter().position(|deed| *deed == chosen)).unwrap_or(0);
        let choose = change(cx, |screen: &mut Self, at: &usize, _, cx| {
            screen.ring.chosen = screen.studio.read(cx).settings().ring.shown().get(*at).copied();
            cx.notify();
        });
        let order = change(cx, |screen: &mut Self, (from, to): &(usize, usize), _, cx| {
            let (from, to) = (*from, *to);
            screen.change_ring(
                |ring| {
                    let mut deeds = ring.shown();
                    if from < deeds.len() && to < deeds.len() {
                        let held = deeds.remove(from);
                        deeds.insert(to, held);
                        ring.deeds = deeds;
                    }
                },
                cx,
            );
        });
        let list = OrderList::new(
            "in-the-ring",
            deeds.iter().map(|deed| deed_face(*deed, words)),
            Some(chosen),
            choose,
            order,
        );
        let list = list.numbered().when(deeds.len() > LEAST, |list| {
            list.on_remove(
                words.take_out(),
                change(cx, |screen: &mut Self, at: &usize, _, cx| {
                    let at = *at;
                    screen.change_ring(
                        |ring| {
                            let mut deeds = ring.shown();
                            if at < deeds.len() {
                                deeds.remove(at);
                            }
                            ring.deeds = deeds;
                        },
                        cx,
                    );
                }),
            )
        });
        let left: Vec<RingDeed> = RingDeed::ALL.into_iter().filter(|deed| !deeds.contains(deed)).collect();
        let open = act(cx, |screen: &mut Self, _, cx| {
            screen.ring.adding = !screen.ring.adding;
            cx.notify();
        });
        let full = deeds.len() >= MOST || left.is_empty();
        let add = Button::new("add-to-ring", words.add())
            .icon(Icon::Plus)
            .tone(Tone::Secondary)
            .wide()
            .disabled(full)
            .on_click(open);
        let more = (self.ring.adding && !full).then(|| {
            let items = left.into_iter().map(|deed| {
                let (icon, label) = deed_face(deed, words);
                let add = act(cx, move |screen: &mut Self, _, cx| {
                    (screen.ring.adding, screen.ring.chosen) = (false, Some(deed));
                    screen.change_ring(
                        |ring| {
                            ring.deeds = ring.shown();
                            ring.deeds.push(deed);
                        },
                        cx,
                    );
                });
                MenuItem::new(("add", deed as usize), label, add).icon(icon)
            });
            let close = cx.listener(|screen: &mut Self, _, _, cx| {
                screen.ring.adding = false;
                cx.notify();
            });
            let menu = div().on_mouse_down_out(close).child(items.fold(Menu::new(), Menu::child));
            deferred(div().absolute().bottom_full().right_0().pb(d.inline_gap).child(menu))
        });
        let title = div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text(&look.text.label_13_strong).child(words.in_the_ring()))
            .child(
                div()
                    .text(&look.text.label_13)
                    .text_color(look.color.text_secondary)
                    .child(words.of_most(deeds.len(), MOST)),
            );
        div()
            .flex()
            .flex_col()
            .h_full()
            .gap(d.section_gap)
            .child(title)
            .child(list)
            .child(div().flex_1())
            .child(div().relative().flex().child(add).children(more))
    }

    /// The keys, the side button of the mouse, and the line on the edge.
    fn ways_to_call(&self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let studio = self.studio.read(cx);
        let (ring, hears) = (&studio.settings().ring, studio.system().ring.hears());
        let flag = |id: &'static str, on: bool, set: fn(&mut RingSettings, bool)| {
            Switch::new(
                id,
                on,
                change(cx, move |screen: &mut Self, on: &bool, _, cx| {
                    let on = *on;
                    screen.change_ring(|ring| set(ring, on), cx);
                }),
            )
        };
        let side = flag("side-button", ring.side_button && hears, |ring, on| ring.side_button = on).disabled(!hears);
        let side = OptionRow::new(words.side_button(), side).icon(Icon::Pointer).disabled(!hears);
        let side = side.detail(if hears { words.side_button_hint() } else { words.not_here_yet() });
        let opens = change(cx, |screen: &mut Self, at: &usize, _, cx| {
            let presses = *at == 1;
            screen.change_ring(|ring| ring.edge.presses = presses, cx);
        });
        let edge = div()
            .flex()
            .items_center()
            .gap(Look::of(cx).density.section_gap)
            .child(Segmented::new(
                "opens-by",
                [words.pointing(), words.pressing()],
                usize::from(ring.edge.presses),
                opens,
            ))
            .child(flag("on-the-edge", ring.edge.on, |ring, on| ring.edge.on = on));
        let edge = OptionRow::new(words.edge_of_the_screen(), edge).icon(Icon::PanelRight);
        let edge = if studio.system().own_windows.waits_unseen() {
            edge.detail(words.edge_hint())
        } else {
            edge.detail(words.not_here_yet()).disabled(true)
        };
        div().flex_none().child(OptionList::new([self.keys_row(words, cx), side, edge]))
    }

    /// The keys: what they are, and what is wrong with them.
    fn keys_row(&self, words: Words, cx: &Context<'_, Self>) -> OptionRow {
        let d = &Look::of(cx).density;
        let studio = self.studio.read(cx);
        let (keys, ring) = (studio.settings().hotkeys.ring.clone(), &studio.settings().ring);
        let named = |control: AnyElement| OptionRow::new(words.around_the_pointer(), control).icon(Icon::Round);
        let on = |on: bool| {
            Switch::new(
                "by-keys",
                on,
                change(cx, |screen: &mut Self, on: &bool, _, cx| {
                    let on = *on;
                    screen.studio.update(cx, |studio, cx| studio.call_ring_by_keys(on, cx));
                }),
            )
        };
        if !studio.system().ring.hears() {
            return named(on(false).disabled(true).into_any_element()).detail(words.no_keys_from_afar()).disabled(true);
        }
        let small =
            |id: &'static str, name: &'static str, tone| Button::new(id, name).size(ButtonSize::Small).tone(tone);
        if self.typing == Some(Deed::Ring) {
            let first = act(cx, |screen: &mut Self, _, cx| {
                let keys = Hotkeys::default().ring;
                let _ = screen.studio.update(cx, |studio, cx| studio.set_hotkey(Deed::Ring, keys, cx));
                screen.await_keys(None, cx);
            });
            let cancel = act(cx, |screen: &mut Self, _, cx| screen.await_keys(None, cx));
            let buttons = div()
                .flex()
                .gap(d.row_gap)
                .child(small("ring-at-first", words.as_at_first(), Tone::Ghost).on_click(first))
                .child(small("ring-cancel", words.cancel(), Tone::Secondary).on_click(cancel));
            let row = named(buttons.into_any_element());
            return match &self.ring.wrong {
                Some(wrong) => row.warning(wrong.clone()),
                None => row.detail(words.press_the_new_keys()),
            };
        }
        let ask = act(cx, |screen: &mut Self, window, cx| {
            screen.await_keys(Some(Deed::Ring), cx);
            window.focus(&screen.focus, cx);
        });
        if keys.is_empty() {
            let choose = small("ring-keys", words.choose_the_keys(), Tone::Secondary).icon(Icon::Keys).on_click(ask);
            return named(choose.into_any_element()).detail(words.it_needs_keys());
        }
        let text = hotkey_text(&keys);
        let caps = text.split(" + ").map(|key| Kbd(key.to_owned().into()));
        let caps = div().flex().gap(d.inset_tight).children(caps.collect::<Vec<_>>());
        let row = div().flex().items_center().gap(d.section_gap).child(caps);
        let row = row.child(small("ring-keys", words.change_it(), Tone::Secondary).on_click(ask));
        if studio.refused_hotkeys().contains(&Deed::Ring) {
            return named(row.into_any_element()).warning(words.ring_keys_are_taken(&text));
        }
        named(row.child(on(ring.on)).into_any_element()).detail(words.hold_flick_let_go())
    }
}

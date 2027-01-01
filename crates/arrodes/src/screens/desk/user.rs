//! A person at the app: sees windows, reads what is written on buttons, presses them, drags and types. A button that is not
//! there, lies outside of its window or cannot be pressed stops the walk.

use std::collections::BTreeSet;
use std::sync::Arc;

use arrodes_core::port::Call;
use arrodes_core::ring::Beck;
use arrodes_core::settings::{AfterPicture, Settings, Source};
use gpui_kit::component::WindowExt;
use gpui_kit::{Bounds, Decorations, Modifiers, MouseButton, TestAppContext, Tiling, VisualTestContext};

use super::*;
use crate::screens::machine::{Machine, Tray};
use crate::screens::place::View;
use crate::screens::tests::MONITOR;
use crate::studio::tests::places;
use crate::studio::{Places, Target};

pub struct User<'a> {
    pub cx: &'a mut TestAppContext,
    pub desk: Entity<Desk>,
    pub studio: Entity<Studio>,
    pub machine: Arc<Machine>,
    pub tray: Tray,
}

impl<'a> User<'a> {
    /// Starts the app on a machine that `prepare` may have broken.
    pub fn starts(name: &str, cx: &'a mut TestAppContext, prepare: impl FnOnce(&Machine, &Tray)) -> Self {
        let mut user = Self::starts_in(places(name), cx, prepare);
        user.studio.update(user.cx, |studio, cx| {
            studio.change_settings(|settings| settings.knows_tray = true, cx);
            studio.set_source(Purpose::Video, Source::Region, cx);
        });
        user.settle();
        user.machine.did();
        user
    }

    /// Starts the app with what is in these folders already.
    pub fn starts_in(places: Places, cx: &'a mut TestAppContext, prepare: impl FnOnce(&Machine, &Tray)) -> Self {
        let (machine, tray) = (Arc::new(Machine::default()), Tray::default());
        prepare(&machine, &tray);
        let (system, shell) = (machine.system(), Box::new(tray.clone()));
        let (desk, studio) = cx.update(|cx| {
            allied_gpui::init(cx).unwrap();
            let studio = cx.new(|cx| Studio::new(system, shell, places, cx));
            (cx.new(|cx| Desk::new(studio.clone(), cx)), studio)
        });
        let mut user = Self { cx, desk, studio, machine, tray };
        user.desk.update(user.cx, Desk::open_home);
        user.settle();
        user.machine.did();
        user
    }

    pub fn settings(&mut self, change: impl FnOnce(&mut Settings)) {
        self.studio.update(self.cx, |studio, cx| studio.change_settings(change, cx));
        self.settle();
    }

    /// Lets everything that was begun come to rest.
    pub fn settle(&mut self) {
        for turn in 0..60 {
            self.cx.run_until_parked();
            for window in self.cx.windows() {
                let _ = self.cx.update_window(window, |_, window, cx| {
                    let drawn = window.draw(cx);
                    drawn.clear(cx);
                });
            }
            // windows that make room for each other, and a picture on its way, take a moment
            let moving = self.desk.read_with(self.cx, |desk, _| {
                !desk.leaving.is_empty() || !desk.veiled.is_empty() || desk.fly.is_some()
            });
            if turn > 2 && !moving {
                break;
            }
            self.cx.executor().advance_clock(DRAWN / 2);
        }
        self.cx.run_until_parked();
    }

    pub fn waits(&mut self, seconds: u64) {
        for _ in 0..seconds * 4 {
            self.cx.executor().advance_clock(Duration::from_secs(1) / 4);
            self.settle();
        }
    }

    /// The hand does something with the ring.
    pub fn beckons(&mut self, beck: Beck) {
        self.machine.beckons(beck);
        self.settle();
    }

    /// The ring as it is called from a place, some time ago.
    pub fn calls_the_ring(&mut self, at: (i32, i32), since: Instant) {
        self.waits(2);
        self.beckons(Beck::Called { at, since, beyond: false });
    }

    /// A hotkey or the tray menu.
    pub fn calls(&mut self, call: Call) {
        self.tray.call(call);
        self.waits(1);
    }

    /// The windows, and in place of the one for all files each file that is open in it.
    pub fn windows(&mut self) -> BTreeSet<String> {
        self.desk.read_with(self.cx, |desk, cx| {
            // the ring has its windows all the time; it is there when it is seen
            let called = desk.ring.read(cx).shown.map(|shown| Slot::Ring(shown.monitor.id));
            let seen = |slot: &&Slot| !matches!(slot, Slot::Ring(_) | Slot::Edge) || called == Some(**slot);
            let slots = desk.windows.keys().filter(|slot| **slot != Slot::Files).filter(seen).copied();
            slots.chain(desk.tabs(cx)).map(|slot| format!("{slot:?}")).collect()
        })
    }

    /// Exactly these windows are open, and none that the desk has lost.
    #[track_caller]
    pub fn sees(&mut self, wanted: &[&str]) {
        let (open, there) = (self.windows(), self.cx.windows().len());
        let known = self.desk.read_with(self.cx, |desk, _| desk.windows.len());
        let mut wanted: BTreeSet<String> = wanted.iter().map(|&name| name.to_owned()).collect();
        // the pressed keys are shown beside every recording
        if wanted.contains("Bar") && open.contains("Keys") {
            wanted.insert("Keys".to_owned());
        }
        assert_eq!(open, wanted);
        assert_eq!(there, known, "a window is open that nothing closes any more");
    }

    /// Presses the tab of a file, unless it is seen already.
    fn turns_to(&mut self, slot: Slot) {
        let files = self.desk.read_with(self.cx, |desk, _| desk.files.as_ref().and_then(WeakEntity::upgrade));
        let index = self.desk.read_with(self.cx, |desk, cx| desk.tabs(cx).iter().position(|tab| *tab == slot));
        if let Some((files, index)) = files.zip(index) {
            let turned = files.update(self.cx, |files, cx| files.is_turned_to(index, cx));
            if turned {
                self.cx.run_until_parked();
            }
        }
    }

    #[track_caller]
    fn window(&mut self, slot: Slot) -> AnyWindowHandle {
        if matches!(slot, Slot::Drawing(_) | Slot::Editor) {
            self.turns_to(slot);
        }
        let window = self.desk.read_with(self.cx, |desk, _| desk.windows.get(&Desk::window_of(slot)).copied());
        window.unwrap_or_else(|| panic!("{slot:?} is not open; there is {:?}", self.windows()))
    }

    pub fn finds(&mut self, slot: Slot, label: &str) -> Option<Bounds<Pixels>> {
        let window = self.window(slot);
        // the selectors of a test live as long as the test
        let label: &'static str = Box::leak(label.to_owned().into_boxed_str());
        VisualTestContext::from_window(window, self.cx).debug_bounds(label)
    }

    /// Whether the button is there and can be pressed.
    pub fn can_press(&mut self, slot: Slot, label: &str) -> bool {
        self.finds(slot, label).is_some()
    }

    /// Whether it is there and not scrolled away.
    pub fn has_in_sight(&mut self, slot: Slot, label: &str) -> bool {
        let Some(bounds) = self.finds(slot, label) else { return false };
        let window = self.window(slot);
        let room = self.cx.update_window(window, |_, window, _| window.viewport_size()).unwrap();
        Bounds { origin: Point::default(), size: room }.contains(&bounds.center())
    }

    /// Whether something is being answered in the window.
    pub fn is_answered(&mut self, slot: Slot) -> bool {
        let window = self.window(slot);
        self.cx.update_window(window, |_, window, cx| !window.notifications(cx).is_empty()).unwrap()
    }

    /// Waits until the answer has gone: it lies over a part of the window.
    pub fn lets_the_answer_go(&mut self, slot: Slot) {
        self.leaves(slot);
        self.waits(12);
        assert!(!self.is_answered(slot), "it goes by itself");
    }

    /// Turns the wheel until something that lies below or above is seen, as a person does.
    fn scrolls_to(&mut self, slot: Slot, label: &str) {
        for _ in 0..20 {
            let Some(bounds) = self.finds(slot, label) else { return };
            let window = self.window(slot);
            let room = self.cx.update_window(window, |_, window, _| window.viewport_size()).unwrap();
            let (at, edge) = (bounds.center().y, cx_edge(self.cx) * 8.0);
            // what is seen of a page ends above the bar at the foot of its window
            let side = self.cx.update(|cx| Look::of(cx).density.card_padding);
            let (along, x) = (bounds.right() > room.width - side, bounds.center().x);
            let way = if along {
                gpui_kit::point(-edge, Pixels::ZERO)
            } else if at > room.height - edge {
                gpui_kit::point(Pixels::ZERO, -edge)
            } else if at < Pixels::ZERO {
                gpui_kit::point(Pixels::ZERO, edge)
            } else {
                return;
            };
            let across = if along { at } else { room.height / 2.0 };
            let position = gpui_kit::point(bounds.center().x.min(room.width - edge), across);
            let delta = gpui_kit::ScrollDelta::Pixels(way);
            VisualTestContext::from_window(window, self.cx).simulate_event(gpui_kit::ScrollEvent {
                position,
                delta,
                ..Default::default()
            });
            self.settle();
            if self.finds(slot, label).is_some_and(|now| now.center().y == at && now.center().x == x) {
                return;
            }
        }
    }

    #[track_caller]
    fn middle_of(&mut self, slot: Slot, label: &str) -> Point<Pixels> {
        self.scrolls_to(slot, label);
        let off = self.finds(slot, &format!("{label} (disabled)")).is_some();
        assert!(!off, "“{label}” in {slot:?} cannot be pressed now");
        let Some(bounds) = self.finds(slot, label) else { panic!("there is no “{label}” in {slot:?}") };
        let window = self.window(slot);
        let room = self.cx.update_window(window, |_, window, _| window.viewport_size()).unwrap();
        let middle = bounds.center();
        let inside =
            middle.x <= room.width && middle.y <= room.height && middle.x >= Pixels::ZERO && middle.y >= Pixels::ZERO;
        assert!(inside, "“{label}” in {slot:?} lies at {middle:?}, outside of the window of {room:?}");
        middle
    }

    /// Presses the button that closes the window, in the title bar of the system.
    #[track_caller]
    pub fn closes(&mut self, slot: Slot) {
        let window = self.window(slot);
        assert!(!VisualTestContext::from_window(window, self.cx).simulate_close(), "{slot:?} would go without a word");
        self.settle();
    }

    /// What the system calls the window.
    pub fn title(&mut self, slot: Slot) -> Option<String> {
        let window = self.window(slot);
        VisualTestContext::from_window(window, self.cx).window_title().filter(|title| !title.is_empty())
    }

    /// The system draws no title bar around this window, as on some desktops.
    pub fn loses_its_bar(&mut self, slot: Slot) {
        let window = self.window(slot);
        self.cx.simulate_window_decorations_change(window, Decorations::Client { tiling: Tiling::default() });
        self.settle();
    }

    #[track_caller]
    pub fn presses(&mut self, slot: Slot, label: &str) {
        self.presses_with(slot, label, Modifiers::default());
    }

    /// With keys held down, as for choosing one more.
    #[track_caller]
    pub fn presses_with(&mut self, slot: Slot, label: &str, keys: Modifiers) {
        // it is in the title bar of the system, unless there is none
        if label == "window-close" && self.finds(slot, label).is_none() {
            self.closes(slot);
            return;
        }
        let at = self.middle_of(slot, label);
        let window = self.window(slot);
        let shake = self.cx.update(|cx| Look::of(cx).border.focus);
        // pressing a window brings it to the front
        let _ = self.cx.update_window(window, |_, window, _| window.activate_window());
        let mut cx = VisualTestContext::from_window(window, self.cx);
        if keys != Modifiers::default() {
            cx.simulate_modifiers_change(keys);
        }
        cx.simulate_mouse_move(at, None, keys);
        cx.simulate_mouse_down(at, MouseButton::Left, keys);
        // a hand is never quite still
        let shaken = at + gpui_kit::point(shake, shake);
        cx.simulate_mouse_move(shaken, MouseButton::Left, keys);
        cx.simulate_mouse_up(shaken, MouseButton::Left, keys);
        self.settle();
    }

    #[track_caller]
    pub fn double_presses(&mut self, slot: Slot, label: &str) {
        let position = self.middle_of(slot, label);
        self.double_clicks_at(slot, position);
    }

    /// Presses a place of the desktop twice.
    #[track_caller]
    pub fn double_clicks(&mut self, slot: Slot, at: (f32, f32)) {
        self.double_clicks_at(slot, View::of_monitor(&MONITOR, (0, 0)).to_window(at));
    }

    #[track_caller]
    fn double_clicks_at(&mut self, slot: Slot, position: Point<Pixels>) {
        let window = self.window(slot);
        let mut cx = VisualTestContext::from_window(window, self.cx);
        for click_count in [1, 2] {
            let (button, modifiers) = (MouseButton::Left, Modifiers::default());
            cx.simulate_event(gpui_kit::MouseDownEvent {
                position,
                modifiers,
                button,
                click_count,
                first_mouse: false,
            });
            cx.simulate_event(gpui_kit::MouseUpEvent { position, modifiers, button, click_count });
        }
        self.settle();
    }

    /// Drags from one place of the desktop to another one.
    #[track_caller]
    pub fn drags(&mut self, slot: Slot, from: (f32, f32), to: (f32, f32)) {
        let view = View::of_monitor(&MONITOR, (0, 0));
        self.drags_between(slot, view.to_window(from), view.to_window(to));
    }

    #[track_caller]
    pub fn drags_onto(&mut self, slot: Slot, label: &str, onto: &str) {
        let (from, to) = (self.middle_of(slot, label), self.middle_of(slot, onto));
        self.drags_between(slot, from, to);
    }

    #[track_caller]
    pub fn drags_between(&mut self, slot: Slot, from: Point<Pixels>, to: Point<Pixels>) {
        let window = self.window(slot);
        let (left, none) = (MouseButton::Left, Modifiers::default());
        let steps: [&dyn Fn(&mut VisualTestContext); 5] = [
            &|cx| cx.simulate_mouse_move(from, None, none),
            &|cx| cx.simulate_mouse_down(from, left, none),
            &|cx| cx.simulate_mouse_move(from + (to - from) / 2.0, left, none),
            &|cx| cx.simulate_mouse_move(to, left, none),
            &|cx| cx.simulate_mouse_up(to, left, none),
        ];
        for step in steps {
            // a card goes as soon as its picture was taken
            if self.cx.windows().contains(&window) {
                step(&mut VisualTestContext::from_window(window, self.cx));
            }
        }
        self.settle();
    }

    /// Takes hold of something in a small window over the desktop and pulls it so far, in pixels of the desktop.
    #[track_caller]
    pub fn pulls(&mut self, slot: Slot, label: &str, from: (i32, i32), by: (i32, i32)) {
        let window = self.window(slot);
        let at = self.finds(slot, label).unwrap().center();
        let (left, none) = (MouseButton::Left, Modifiers::default());
        *self.machine.pointed.lock().unwrap() = Some(from);
        VisualTestContext::from_window(window, self.cx).simulate_mouse_down(at, left, none);
        // the hand rests on the way, which is not the end of it
        for part in [2, 1] {
            *self.machine.pointed.lock().unwrap() = Some((from.0 + by.0 / part, from.1 + by.1 / part));
            VisualTestContext::from_window(window, self.cx).simulate_mouse_move(at, left, none);
            self.waits(1);
        }
        VisualTestContext::from_window(window, self.cx).simulate_mouse_up(at, left, none);
        self.settle();
    }

    /// The pointer stays on a button for a while.
    #[track_caller]
    pub fn rests_on(&mut self, slot: Slot, label: &str) {
        let (window, at) = (self.window(slot), self.middle_of(slot, label));
        VisualTestContext::from_window(window, self.cx).simulate_mouse_move(at, None, Modifiers::default());
        self.waits(1);
    }

    /// The pointer comes to the content of a small window, near its corner.
    pub fn enters(&mut self, slot: Slot) {
        let window = self.window(slot);
        let inside = self.cx.update(|cx| Look::of(cx).density.control_height);
        let at = gpui_kit::point(inside, inside);
        VisualTestContext::from_window(window, self.cx).simulate_mouse_move(at, None, Modifiers::default());
        self.settle();
    }

    /// The pointer goes far away from everything in the window.
    #[track_caller]
    pub fn leaves(&mut self, slot: Slot) {
        let (window, far) = (self.window(slot), View::of_monitor(&MONITOR, (0, 0)).to_window((1270.0, 790.0)));
        VisualTestContext::from_window(window, self.cx).simulate_mouse_move(far, None, Modifiers::default());
        self.settle();
    }

    /// Drags from just outside of one thing to just inside of another one.
    #[track_caller]
    pub fn draws_around(&mut self, slot: Slot, first: &str, last: &str) {
        let (first, last) = (self.finds(slot, first).unwrap(), self.finds(slot, last).unwrap());
        let edge = cx_edge(self.cx);
        self.drags_between(slot, first.origin - gpui_kit::point(edge, edge), last.center());
    }

    /// The button goes up over a window without having gone down there.
    #[track_caller]
    pub fn lets_go(&mut self, slot: Slot, place: (f32, f32)) {
        let (window, at) = (self.window(slot), View::of_monitor(&MONITOR, (0, 0)).to_window(place));
        let mut cx = VisualTestContext::from_window(window, self.cx);
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        self.settle();
    }

    /// Presses a control with the other button.
    #[track_caller]
    pub fn presses_right(&mut self, slot: Slot, label: &str) {
        let at = self.finds(slot, label).unwrap_or_else(|| panic!("no {label} in {slot:?}")).center();
        let window = self.window(slot);
        let mut cx = VisualTestContext::from_window(window, self.cx);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        self.settle();
    }

    /// Draws from one place to another and holds what is pressed meanwhile; `between` happens before the button goes up.
    #[track_caller]
    pub fn draws_with(
        &mut self,
        slot: Slot,
        from: (f32, f32),
        to: (f32, f32),
        keys: Modifiers,
        space: Option<(f32, f32)>,
    ) {
        let view = View::of_monitor(&MONITOR, (0, 0));
        let (from, to, window) = (view.to_window(from), view.to_window(to), self.window(slot));
        let cx = &mut VisualTestContext::from_window(window, self.cx);
        cx.simulate_mouse_move(from, None, keys);
        cx.simulate_mouse_down(from, MouseButton::Left, keys);
        cx.simulate_mouse_move(to, MouseButton::Left, keys);
        let mut last = to;
        if let Some(carried) = space {
            cx.simulate_event(gpui_kit::KeyDownEvent {
                keystroke: gpui_kit::Keystroke::parse("space").unwrap(),
                is_held: false,
                prefer_character_input: false,
            });
            last = view.to_window(carried);
            cx.simulate_mouse_move(last, MouseButton::Left, keys);
        }
        cx.simulate_mouse_up(last, MouseButton::Left, keys);
        self.settle();
    }

    #[track_caller]
    pub fn clicks_right(&mut self, slot: Slot, place: (f32, f32)) {
        let (window, at) = (self.window(slot), View::of_monitor(&MONITOR, (0, 0)).to_window(place));
        let mut cx = VisualTestContext::from_window(window, self.cx);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
        cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
        self.settle();
    }

    #[track_caller]
    pub fn clicks(&mut self, slot: Slot, place: (f32, f32)) {
        self.drags(slot, place, place);
    }

    #[track_caller]
    pub fn types(&mut self, slot: Slot, keys: &str) {
        let window = self.window(slot);
        // keys go to the window in front
        let _ = self.cx.update_window(window, |_, window, _| window.activate_window());
        self.cx.simulate_keystrokes(window, keys);
        self.settle();
    }

    #[track_caller]
    pub fn writes(&mut self, slot: Slot, text: &str) {
        let window = self.window(slot);
        self.cx.simulate_input(window, text);
        self.settle();
    }

    /// The machine was asked for all of this since the last look.
    #[track_caller]
    pub fn got(&mut self, wanted: &[&str]) {
        let did = self.machine.did();
        for wanted in wanted {
            assert!(did.iter().any(|did| did.contains(wanted)), "“{wanted}” is missing in {did:?}");
        }
    }

    #[track_caller]
    pub fn got_nothing_like(&mut self, unwanted: &str) {
        let did = self.machine.did();
        assert!(!did.iter().any(|did| did.contains(unwanted)), "{did:?}");
    }

    /// The part of the video that is kept, while its frame is pulled.
    pub fn cropped(&mut self) -> kurbo::Rect {
        let files = self.desk.read_with(self.cx, |desk, _| desk.files.as_ref().and_then(WeakEntity::upgrade)).unwrap();
        let video = files.read_with(self.cx, |files, _| files.video()).unwrap();
        video.read_with(self.cx, |video, _| video.cropped())
    }

    /// Begins a picture at the main window.
    #[track_caller]
    pub fn takes_a_picture(&mut self) {
        self.presses(Slot::Home, "Take a picture");
        self.presses(Slot::Home, "Take the picture");
    }

    /// Begins a recording at the main window.
    #[track_caller]
    pub fn records(&mut self) {
        self.presses(Slot::Home, "Record video");
        self.presses(Slot::Home, "Start recording");
    }

    /// Chooses what is taken of the source, which the main window does not ask.
    pub fn targets(&mut self, target: Target) {
        self.studio.update(self.cx, |studio, cx| studio.set_target(target, cx));
        self.settle();
    }

    /// Opens something out of the library.
    #[track_caller]
    pub fn opens(&mut self, name: &str) {
        self.presses(Slot::Home, "Library");
        self.double_presses(Slot::Home, name);
    }

    /// Takes a picture of a region with the hotkey, which is saved at once and shown on its card.
    #[track_caller]
    pub fn has_a_picture(&mut self) {
        self.settings(|settings| settings.after_picture = AfterPicture::Save);
        self.calls(Call::Deed(Deed::Picture));
        self.drags(Slot::Pick(1), (240.0, 160.0), (640.0, 460.0));
        self.settings(|settings| settings.after_picture = AfterPicture::Tools);
    }
}

/// A little less than the room around the tiles.
fn cx_edge(cx: &mut TestAppContext) -> Pixels {
    cx.update(|cx| Look::of(cx).density.inset)
}

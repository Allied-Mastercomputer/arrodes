//! Walks through the app the way a person does, and looks after every step which windows are there.

use std::collections::BTreeSet;

use arrodes_core::settings::Source;
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};

use super::*;
use crate::screens::place::View;
use crate::screens::tests::{Desktop, MONITOR, REGION};
use crate::studio::tests::{places, system, Asked, PretendShell};

struct Walk<'a> {
    cx: &'a mut TestAppContext,
    desk: Entity<Desk>,
    studio: Entity<Studio>,
}

impl<'a> Walk<'a> {
    fn new(name: &str, cx: &'a mut TestAppContext) -> Self {
        let (desk, studio) = cx.update(|cx| {
            allied_gpui::init(cx).unwrap();
            let (mut system, places) = (system(&std::sync::Arc::new(Asked::default())), places(name));
            system.screen = std::sync::Arc::new(Desktop);
            let studio = cx.new(|cx| Studio::new(system, Box::new(PretendShell::default()), places, cx));
            studio.update(cx, |studio, cx| {
                studio.change_settings(|settings| settings.knows_tray = true, cx);
                studio.set_source(Source::Region, cx);
            });
            (cx.new(|cx| Desk::new(studio.clone(), cx)), studio)
        });
        let mut walk = Self { cx, desk, studio };
        walk.desk(Desk::open_home);
        walk
    }

    fn desk(&mut self, f: impl FnOnce(&mut Desk, &mut Context<'_, Desk>)) {
        self.desk.update(self.cx, f);
        self.settle();
    }

    fn studio(&mut self, f: impl FnOnce(&mut Studio, &mut Context<'_, Studio>)) {
        self.studio.update(self.cx, f);
        self.settle();
    }

    /// Lets everything that was begun come to rest. Two frames: the old windows go after the first of the new one.
    fn settle(&mut self) {
        for _ in 0..12 {
            self.cx.executor().advance_clock(DRAWN / 2);
            self.cx.run_until_parked();
            let windows = self.cx.windows();
            for window in windows {
                let _ = self.cx.update_window(window, |_, window, cx| {
                    let drawn = window.draw(cx);
                    drawn.clear(cx);
                });
            }
        }
        self.cx.run_until_parked();
    }

    fn wait(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.cx.executor().advance_clock(Duration::from_secs(1));
            self.settle();
        }
    }

    /// What the main window does when a button is pressed.
    fn press_on_home(&mut self, purpose: Purpose) {
        self.desk(|desk, cx| desk.begin_from_home(purpose, cx));
    }

    fn point_at(&mut self, slot: Slot, place: (f32, f32)) {
        let window = self.desk.read_with(self.cx, |desk, _| desk.windows[&slot]);
        let at = View::of_monitor(&MONITOR, (0, 0)).to_window(place);
        VisualTestContext::from_window(window, self.cx).simulate_mouse_move(at, None, Modifiers::default());
        self.settle();
    }

    fn see(&mut self, wanted: &[&str]) {
        let open: BTreeSet<String> =
            self.desk.read_with(self.cx, |desk, _| desk.windows.keys().map(|slot| format!("{slot:?}")).collect());
        let wanted: BTreeSet<String> = wanted.iter().map(|&name| name.to_owned()).collect();
        assert_eq!(open, wanted);
    }

    fn mark(&mut self, event: &EditEvent) {
        self.desk(|desk, cx| desk.end_edit(event, cx));
    }
}

fn document() -> Document {
    let shot = Desktop::whole();
    Document::new(std::sync::Arc::new(shot), REGION, true).unwrap()
}

#[gpui_kit::test]
fn a_region_is_captured_and_marked(cx: &mut TestAppContext) {
    let mut walk = Walk::new("walk-region", cx);
    walk.see(&["Home"]);
    walk.press_on_home(Purpose::Picture);
    walk.see(&["Pick(1)"]);
    walk.studio(|studio, cx| studio.picked(REGION, cx));
    walk.see(&["Edit"]);
    let document = document();
    walk.mark(&EditEvent::Done { document, file: None });
    // the pointer lies on the card, so it stays; it goes once the pointer has left
    walk.wait(20);
    walk.see(&["Card"]);
    walk.point_at(Slot::Card, (1200.0, 700.0));
    walk.wait(20);
    walk.see(&[]);
}

#[gpui_kit::test]
fn giving_up_leads_back_to_the_main_window(cx: &mut TestAppContext) {
    let mut walk = Walk::new("walk-cancel", cx);
    walk.press_on_home(Purpose::Picture);
    walk.studio(Studio::cancel_picking);
    walk.see(&["Home"]);
    walk.press_on_home(Purpose::Picture);
    walk.studio(|studio, cx| studio.picked(REGION, cx));
    walk.mark(&EditEvent::Cancel);
    walk.see(&["Home"]);
    // a hotkey was pressed over another program: no window comes up there
    walk.desk(|desk, cx| desk.close(Slot::Home, cx));
    walk.studio(|studio, cx| studio.begin(Purpose::Picture, cx));
    walk.studio(Studio::cancel_picking);
    walk.see(&[]);
}

#[gpui_kit::test]
fn the_count_stands_between_the_choice_and_the_marks(cx: &mut TestAppContext) {
    let mut walk = Walk::new("walk-delay", cx);
    walk.studio(|studio, cx| studio.change_settings(|settings| settings.delay = 3, cx));
    walk.press_on_home(Purpose::Picture);
    walk.see(&["Pick(1)"]);
    walk.studio(|studio, cx| studio.picked(REGION, cx));
    walk.see(&["Wait"]);
    walk.wait(3);
    walk.see(&["Edit"]);
}

#[gpui_kit::test]
fn a_video_is_recorded_and_watched(cx: &mut TestAppContext) {
    let mut walk = Walk::new("walk-video", cx);
    walk.press_on_home(Purpose::Video);
    walk.studio(|studio, cx| studio.picked(REGION, cx));
    walk.see(&["Frame", "Bar"]);
    walk.studio(Studio::start_recording);
    walk.see(&["Frame", "Bar"]);
    walk.studio(Studio::stop_recording);
    walk.see(&["Done"]);
}

#[gpui_kit::test]
fn a_prepared_video_is_given_up(cx: &mut TestAppContext) {
    let mut walk = Walk::new("walk-video-cancel", cx);
    walk.press_on_home(Purpose::Video);
    walk.studio(|studio, cx| studio.picked(REGION, cx));
    walk.studio(Studio::stop_recording);
    walk.see(&["Home"]);
}

#[gpui_kit::test]
fn a_video_with_a_delay_needs_no_other_press(cx: &mut TestAppContext) {
    let mut walk = Walk::new("walk-video-delay", cx);
    walk.studio(|studio, cx| studio.change_settings(|settings| settings.delay = 3, cx));
    walk.press_on_home(Purpose::Video);
    walk.studio(|studio, cx| studio.picked(REGION, cx));
    walk.see(&["Frame", "Bar"]);
    assert!(!walk.studio.read_with(walk.cx, |studio, _| studio.session().is_idle()));
}

#[gpui_kit::test]
fn the_last_moments_can_be_turned_on_where_they_are_missed(cx: &mut TestAppContext) {
    let mut walk = Walk::new("walk-replay", cx);
    walk.studio(Studio::save_replay);
    walk.see(&["Home", "Replay"]);
}

#[gpui_kit::test]
fn the_first_close_says_that_the_app_goes_on(cx: &mut TestAppContext) {
    let mut walk = Walk::new("walk-tray", cx);
    walk.studio(|studio, cx| studio.change_settings(|settings| settings.knows_tray = false, cx));
    walk.desk(|desk, cx| desk.close(Slot::Home, cx));
    walk.desk(Desk::tell_of_tray);
    walk.see(&["Notice"]);
    walk.desk(|desk, cx| desk.close(Slot::Notice, cx));
    walk.desk(Desk::tell_of_tray);
    walk.see(&[]);
}

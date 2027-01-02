//! Every use case of the app, walked through by pressing what a person would press. The name of a test is the use case.

use std::sync::atomic::{AtomicU64, Ordering};

use arrodes_core::camera::FaceShape;
use arrodes_core::health::Health;
use arrodes_core::port::Call;
use arrodes_core::ring::{Beck, RingDeed, RingKey};
use arrodes_core::settings::{AfterPicture, Held, Source};
use arrodes_core::steps::Action;
use gpui_kit::{Modifiers, TestAppContext};

use super::user::User;
use super::*;
use crate::screens::tests::MONITOR;
use crate::studio::tests::places_left;
use crate::studio::{Target, Warning};

const PICK: Slot = Slot::Pick(1);

fn nothing_wrong(_: &crate::screens::machine::Machine, _: &crate::screens::machine::Tray) {}

fn newest(user: &mut User<'_>) -> String {
    user.studio.read_with(user.cx, |studio, _| studio.entries()[0].name.clone())
}

fn count(user: &mut User<'_>) -> usize {
    user.studio.read_with(user.cx, |studio, _| studio.entries().len())
}

// ---- pictures ----

#[gpui_kit::test]
fn capture_a_region_from_the_main_window(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-region", cx, nothing_wrong);
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "Take the picture");
    user.sees(&["Home", "Pick(1)"]);
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.sees(&["Edit", "Home"]);
    user.got_nothing_like("save");
    user.presses(Slot::Edit, "Save");
    user.sees(&["Home", "Say"]);
    user.got(&["save picture"]);
    assert_eq!(count(&mut user), 1);
}

#[gpui_kit::test]
fn capture_a_window_by_clicking_it(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-window", cx, nothing_wrong);
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "App");
    user.takes_a_picture();
    user.clicks(PICK, (400.0, 300.0));
    user.presses(Slot::Edit, "Copy");
    user.got(&["copy picture 800x420"]);
}

#[gpui_kit::test]
fn capture_the_window_in_use_without_picking(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-front", cx, nothing_wrong);
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "App");
    user.targets(Target::FrontWindow);
    user.takes_a_picture();
    user.sees(&["Edit", "Home"]);
    user.presses(Slot::Edit, "Save");
    user.got(&["save picture"]);
}

#[gpui_kit::test]
fn capture_the_only_screen_at_once(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-screen", cx, nothing_wrong);
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "Screen");
    user.takes_a_picture();
    user.sees(&["Edit", "Home"]);
    user.presses(Slot::Edit, "Copy");
    user.got(&["copy picture 1280x800"]);
}

#[gpui_kit::test]
fn capture_one_of_two_screens_or_both(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-two", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "Screen");
    user.takes_a_picture();
    user.clicks(PICK, (400.0, 300.0));
    user.presses(Slot::Edit, "Copy");
    user.got(&["copy picture 1280x800"]);
    user.calls(Call::Open);
    user.targets(Target::Everything);
    user.takes_a_picture();
    user.presses(Slot::Edit, "Copy");
    user.got(&["copy picture 2560x800"]);
}

#[gpui_kit::test]
fn capture_the_last_region_again(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-last", cx, nothing_wrong);
    user.has_a_picture();
    user.machine.did();
    user.calls(Call::Deed(Deed::LastRegion));
    user.presses(Slot::Edit, "Save");
    user.got(&["save picture"]);
}

#[gpui_kit::test]
fn capture_with_a_delay_after_the_choice(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-delay", cx, nothing_wrong);
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "3 s");
    user.takes_a_picture();
    user.sees(&["Home", "Pick(1)"]);
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.sees(&["Wait"]);
    user.machine.did();
    user.waits(4);
    user.sees(&["Edit"]);
    user.got(&["look"]);
}

#[gpui_kit::test]
fn give_up_while_the_delay_runs(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-delay-esc", cx, nothing_wrong);
    user.settings(|settings| settings.delay = 5);
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert!(user.tray.escape.get());
    user.calls(Call::Escape);
    user.sees(&["Home"]);
    assert!(!user.tray.escape.get(), "other programs get their Escape back");
    user.waits(6);
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn give_up_while_picking_in_every_way(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-pick-esc", cx, nothing_wrong);
    user.takes_a_picture();
    user.types(PICK, "escape");
    user.sees(&["Home"]);
    user.takes_a_picture();
    user.presses(PICK, "Cancel");
    user.sees(&["Home"]);
    user.records();
    user.presses(PICK, "Cancel");
    user.sees(&["Home"]);
}

// ---- marks ----

#[gpui_kit::test]
fn cancel_the_marks_with_the_button(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-edit-cancel", cx, nothing_wrong);
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Edit, "Close, keep nothing");
    user.sees(&["Home"]);
    user.got_nothing_like("save");
}

// ---- the card ----

#[gpui_kit::test]
fn go_on_from_the_card(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-card", cx, nothing_wrong);
    user.desk.update(user.cx, |desk, cx| desk.close(Slot::Home, cx));
    user.has_a_picture();
    user.presses(Slot::Card, "Copy");
    user.got(&["copy picture"]);
    user.waits(4);
    user.presses(Slot::Card, "Edit");
    user.sees(&["Drawing(1)"]);
    user.presses(Slot::Drawing(1), "window-close");
    user.has_a_picture();
    user.machine.did();
    user.presses(Slot::Card, "Folder");
    user.got(&["reveal"]);
}

// ---- videos ----

#[gpui_kit::test]
fn record_pause_and_stop(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-record", cx, nothing_wrong);
    user.presses(Slot::Home, "Record video");
    user.presses(Slot::Home, "Start recording");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.sees(&["Bar", "Frame"]);
    user.presses(Slot::Bar, "Start");
    user.got(&["record 400x300 microphone true"]);
    user.presses(Slot::Bar, "Microphone");
    user.got(&["switch microphone false"]);
    user.presses(Slot::Bar, "Pause");
    user.presses(Slot::Bar, "Go on");
    user.got(&["pause", "go on"]);
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Done", "Home"]);
    user.got(&["finish"]);
    assert_eq!(count(&mut user), 1);
}

#[gpui_kit::test]
fn record_with_hotkeys_alone(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-record-keys", cx, nothing_wrong);
    user.desk.update(user.cx, |desk, cx| desk.close(Slot::Home, cx));
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.calls(Call::Deed(Deed::Video));
    user.calls(Call::Deed(Deed::HideKeys));
    user.got(&["record 400x300", "keys false"]);
    user.calls(Call::Deed(Deed::Picture));
    user.got(&["save picture"]);
    user.sees(&["Bar", "Card", "Frame"]);
    user.leaves(Slot::Card);
    user.calls(Call::Deed(Deed::Video));
    user.waits(10);
    user.sees(&["Done"]);
}

#[gpui_kit::test]
fn record_with_a_delay(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-record-delay", cx, nothing_wrong);
    user.settings(|settings| settings.delay = 3);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert!(user.can_press(Slot::Bar, "Stop the count"));
    user.presses(Slot::Bar, "Stop the count");
    user.sees(&["Home"]);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start now");
    user.got(&["record 400x300"]);
}

#[gpui_kit::test]
fn give_a_prepared_video_up(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-record-cancel", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Cancel");
    user.sees(&["Home"]);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.types(Slot::Bar, "escape");
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn trim_and_send_a_video(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-done", cx, |machine, _| machine.bytes.store(500_000_000, Ordering::Relaxed));
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.machine.did();
    user.presses(Slot::Done, "Play");
    user.got(&["play from 0 s"]);
    user.presses(Slot::Done, "Pause");
    user.drags_onto(Slot::Done, "trim-to", "Play");
    user.presses(Slot::Done, "Copy the video");
    user.got(&["export", "copy files mp4"]);
    user.presses(Slot::Done, "Make another file");
    user.presses(Slot::Done, "fit");
    user.presses(Slot::Done, "720p");
    user.presses(Slot::Done, "24");
    user.presses(Slot::Done, "Smaller file");
    user.presses(Slot::Done, "Good");
    user.presses(Slot::Done, "As recorded");
    user.presses(Slot::Done, "Copy the video");
    user.got(&["at 720p 24 fps"]);
    user.lets_the_answer_go(Slot::Done);
    user.presses(Slot::Done, "Make another file");
    user.presses(Slot::Done, "GIF");
    user.presses(Slot::Done, "Copy the GIF");
    user.got(&["copy files gif"]);
    user.lets_the_answer_go(Slot::Done);
    user.presses(Slot::Done, "Folder");
    user.got(&["reveal gif"]);
    user.presses(Slot::Done, "Record another");
    user.sees(&["Done", "Home", "Pick(1)"]);
}

#[gpui_kit::test]
fn quit_from_the_tray_while_recording(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-quit", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.calls(Call::Quit);
    user.got_nothing_like("finish");
    user.presses(Slot::Ask, "Stop, keep and quit");
    user.got(&["finish"]);
}

// ---- the last moments ----

#[gpui_kit::test]
fn keep_and_save_the_last_moments(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-replay", cx, nothing_wrong);
    user.presses(Slot::Home, "Last moments");
    user.sees(&["Home"]);
    user.presses(Slot::Home, "keep-moments");
    user.got(&["keep 30 s"]);
    user.presses(Slot::Home, "60 s");
    user.got(&["keep 60 s"]);
    user.presses(Slot::Home, "Save the last 60 seconds");
    user.got(&["save the last 60 s"]);
    user.presses(Slot::Replay, "Watch and trim");
    user.sees(&["Done", "Home"]);
    user.presses(Slot::Home, "Last moments");
    user.presses(Slot::Home, "Save the last 60 seconds");
    user.got(&["save the last 60 s"]);
    user.sees(&["Done", "Home", "Replay"]);
}

// ---- joining ----

#[gpui_kit::test]
fn record_steps_and_send_them(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-steps", cx, nothing_wrong);
    user.presses(Slot::Home, "Record steps");
    user.presses(Slot::Home, "Start with the first step");
    user.machine.elsewhere(Action::Click { at: (400, 300), target: Some("Order".into()) });
    user.machine.elsewhere(Action::Shortcut("Ctrl + S".into()));
    user.settle();
    user.presses(Slot::Steps, "Stop");
    user.got(&["watch", "watch no more"]);
    user.presses(Slot::Steps, "remove step 2");
    user.presses(Slot::Steps, "Copy as Markdown");
    user.got(&["Order"]);
    user.presses(Slot::Steps, "Save");
    user.presses(Slot::Steps, "Record more");
    user.presses(Slot::Steps, "Stop");
    user.presses(Slot::Steps, "Clear all steps");
    assert!(user.can_press(Slot::Steps, "Start"));
}

// ---- the library ----

#[gpui_kit::test]
fn find_choose_and_use_what_was_made(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-library", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    user.presses(Slot::Home, "Library");
    user.sees(&["Home"]);
    let name = newest(&mut user);
    user.presses(Slot::Home, &name);
    user.machine.did();
    user.presses(Slot::Home, "Copy");
    user.got(&["copy picture"]);
    user.types(Slot::Home, "f2");
    user.presses(Slot::Home, "Rename");
    let name = newest(&mut user);
    user.presses(Slot::Home, &name);
    user.presses(Slot::Home, &name);
    user.types(Slot::Home, "enter");
    user.presses(Slot::Drawing(1), "window-close");
    user.double_presses(Slot::Home, &name);
    user.sees(&["Drawing(2)", "Home"]);
    user.presses(Slot::Drawing(2), "window-close");
    user.presses(Slot::Home, "Videos");
    assert!(!user.can_press(Slot::Home, &name));
    user.presses(Slot::Home, "All");
    user.types(Slot::Home, "escape ctrl-a");
    user.presses(Slot::Home, "Delete");
    assert_eq!(count(&mut user), 0);
    user.got_nothing_like("bin");
    user.waits(13);
    user.got(&["bin"]);
    assert_eq!(count(&mut user), 0);
}

#[gpui_kit::test]
fn open_a_recent_thing_from_the_main_window(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-recent", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    let name = newest(&mut user);
    user.opens(&name);
    user.sees(&["Drawing(1)", "Home"]);
    user.presses(Slot::Drawing(1), "window-close");
    // the two would have the same name, and the person of this test finds things by their names
    std::thread::sleep(Duration::from_secs(1));
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.presses(Slot::Done, "window-close");
    let name = newest(&mut user);
    user.opens(&name);
    user.sees(&["Done", "Home"]);
}

// ---- settings and the tray ----

#[gpui_kit::test]
fn change_the_settings(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-settings", cx, nothing_wrong);
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Shortcuts");
    user.presses(Slot::Home, "Ctrl + Shift + 1");
    user.types(Slot::Home, "ctrl-alt-k");
    assert!(user.can_press(Slot::Home, "Ctrl + Alt + K"));
    user.presses(Slot::Home, "Recording");
    user.presses(Slot::Home, "50 MB");
    user.presses(Slot::Home, "Files");
    user.presses(Slot::Home, "Look at it");
    user.presses(Slot::Home, "After 30 days");
    user.presses(Slot::Home, "General");
    user.presses(Slot::Home, "open-at-login");
    user.presses(Slot::Home, "Look");
    user.presses(Slot::Home, "Light");
    user.presses(Slot::Home, "General");
    // what was said about the new keys lies over the first row for a moment
    user.lets_the_answer_go(Slot::Home);
    user.presses(Slot::Home, "Tiếng Việt");
    assert!(user.can_press(Slot::Home, "Chụp ảnh"), "the other windows change their language too");
    let settings = user.studio.read_with(user.cx, |studio, _| studio.settings().clone());
    assert_eq!((settings.limit_mb, settings.keep_days, settings.open_at_login), (50, 30, true));
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn keep_to_the_tray_and_come_back(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-tray", cx, nothing_wrong);
    user.settings(|settings| settings.knows_tray = false);
    user.presses(Slot::Home, "window-close");
    user.sees(&["Notice"]);
    user.presses(Slot::Notice, "Close the card");
    user.sees(&[]);
    user.calls(Call::Open);
    user.sees(&["Home"]);
    // a second click only brings it to the front
    user.calls(Call::Open);
    user.sees(&["Home"]);
}

// ---- when the machine fails ----

#[gpui_kit::test]
fn a_full_disk_is_told_and_another_folder_helps(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-full", cx, |machine, _| machine.faults.disk_full.store(true, Ordering::Relaxed));
    user.has_a_picture();
    assert!(user.windows().contains("Notice"));
    let unsaved = |user: &User<'_>| user.studio.read_with(user.cx, |studio, _| studio.is_unsaved());
    assert!(unsaved(&user));
    // another folder, where there is room
    user.presses(Slot::Notice, "Choose another folder");
    let folder = std::env::temp_dir().join(format!("arrodes-room-{}", std::process::id()));
    let chosen = folder.clone();
    user.cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    user.settle();
    user.machine.faults.disk_full.store(false, Ordering::Relaxed);
    user.has_a_picture();
    assert!(!unsaved(&user));
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    let _ = std::fs::remove_dir_all(&folder);
}

#[gpui_kit::test]
fn a_refused_screenshot_leads_back(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-black", cx, |machine, _| machine.faults.no_screenshot.store(true, Ordering::Relaxed));
    user.takes_a_picture();
    user.sees(&["Home", "Notice"]);
}

#[gpui_kit::test]
fn a_recording_that_cannot_start_leads_back(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-no-record", cx, |machine, _| machine.faults.no_recording.store(true, Ordering::Relaxed));
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.sees(&["Ask"]);
    assert!(user.can_press(Slot::Ask, "Copy the details"));
    user.machine.faults.no_recording.store(false, Ordering::Relaxed);
    user.presses(Slot::Ask, "Try again");
    assert!(user.windows().contains("Bar") || user.windows().contains("Pick(1)"));
}

#[gpui_kit::test]
fn a_recording_that_ends_by_itself_is_kept(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-dies", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.machine.faults.recording_dies.store(true, Ordering::Relaxed);
    user.waits(1);
    user.sees(&["Done", "Home", "Notice"]);
}

/// The window lies at 240, 160 and is 800 x 420 large.
#[gpui_kit::test]
fn one_app_is_recorded_and_not_the_place_where_it_stands(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-app", cx, nothing_wrong);
    user.settings(|settings| settings.source = Source::Window);
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (400.0, 300.0), (400.0, 300.0));
    user.sees(&["Bar", "Frame", "Home"]);
    user.presses(Slot::Bar, "Start");
    user.got(&["app 7 part Area { left: 0, top: 0, width: 800, height: 420 } own sound true", "record 800x420"]);
    *user.machine.health.lock().unwrap() = Health { hidden: true, ..Health::default() };
    user.waits(1);
    assert_eq!(user.studio.read_with(user.cx, |studio, _| studio.warning()), Some(Warning::AppHidden));
}

/// The keys of a program with more rights are not in the video, and the person hears of it while it can be helped.
#[gpui_kit::test]
fn keys_that_cannot_be_heard_are_told_of(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-unheard", cx, nothing_wrong);
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    let warning = |user: &mut User<'_>| user.studio.read_with(user.cx, |studio, _| studio.warning());
    *user.machine.health.lock().unwrap() = Health { unheard: true, ..Health::default() };
    user.waits(1);
    assert_eq!(warning(&mut user), Some(Warning::Unheard));
    *user.machine.health.lock().unwrap() = Health::default();
    user.waits(1);
    assert_eq!(warning(&mut user), None, "back in an ordinary program");
}

/// Pulling an edge of the frame before the start leaves a part of the app.
#[gpui_kit::test]
fn a_part_of_an_app_is_chosen_with_the_frame(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-app-part", cx, nothing_wrong);
    user.settings(|settings| settings.source = Source::Window);
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (400.0, 300.0), (400.0, 300.0));
    user.drags(Slot::Frame, (240.0, 300.0), (640.0, 300.0));
    user.presses(Slot::Bar, "Start");
    user.got(&["app 7 part Area { left: 400, top: 0, width: 400, height: 420 } own sound true", "record 400x420"]);
}

#[gpui_kit::test]
fn a_region_over_an_app_stays_a_region(cx: &mut TestAppContext) {
    let mut user = recording_on("uc-no-app", cx);
    user.got_nothing_like("app ");
}

/// A recording is running on a region.
fn recording_on<'a>(name: &str, cx: &'a mut TestAppContext) -> User<'a> {
    let mut user = User::starts(name, cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user
}

const GB: u64 = 1024 * 1024 * 1024;

#[gpui_kit::test]
fn a_recording_ends_and_is_kept_before_the_disk_is_full(cx: &mut TestAppContext) {
    let mut user = recording_on("uc-disk", cx);
    *user.machine.health.lock().unwrap() = Health { bytes: GB, free: Some(2 * GB), ..Health::default() };
    user.waits(1);
    assert_eq!(user.studio.read_with(user.cx, |studio, _| studio.warning()), Some(Warning::DiskScarce));
    user.machine.did();
    *user.machine.health.lock().unwrap() = Health { bytes: GB, free: Some(GB), ..Health::default() };
    user.waits(1);
    user.got(&["finish"]);
    user.sees(&["Done", "Home", "Notice"]);
}

#[gpui_kit::test]
fn nothing_is_recorded_onto_a_full_disk(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-disk-start", cx, |machine, _| {
        *machine.health.lock().unwrap() = Health { free: Some(GB / 4), ..Health::default() };
    });
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.got_nothing_like("record ");
    user.sees(&["Home", "Notice"]);
}

/// Changing how long files are kept looks for old files; the recording that runs is not one of them.
#[gpui_kit::test]
fn a_running_recording_is_not_taken_for_a_cut_off_one(cx: &mut TestAppContext) {
    let mut user = recording_on("uc-running-file", cx);
    user.machine.did();
    user.settings(|settings| settings.keep_days = 30);
    user.got_nothing_like("rescue");
    user.got_nothing_like("bin");
}

#[gpui_kit::test]
fn a_silent_microphone_is_told_before_the_start(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-mute", cx, |machine, _| machine.faults.no_microphone.store(true, Ordering::Relaxed));
    assert!(user.studio.read_with(user.cx, |studio, _| studio.is_mute()));
    user.presses(Slot::Home, "mic");
    assert!(!user.studio.read_with(user.cx, |studio, _| studio.is_mute()));
}

// ---- a person who presses anything ----

/// What can be pressed in the app, apart from names of files.
const EVERYTHING: &[&str] = &[
    "Capture",
    "Record",
    "Screen",
    "App",
    "Region",
    "target",
    "delay",
    "No delay",
    "After 3 s",
    "After 5 s",
    "Pick when capturing",
    "Drag when capturing",
    "The window in use",
    "Same region as last time",
    "All screens",
    "mic",
    "sound",
    "keys",
    "clicks",
    "pointer",
    "webcam",
    "Settings",
    "Record steps",
    "Keep the last moments",
    "Save the last moments",
    "Open the library",
    "Cancel",
    "Done",
    "Select",
    "Line",
    "Box",
    "Arrow",
    "Text",
    "Blur",
    "Red",
    "Green",
    "S",
    "M",
    "L",
    "Undo (Ctrl Z)",
    "Redo (Ctrl Y)",
    "Pick again",
    "Draw",
    "Join",
    "Folder",
    "Close the card",
    "Start",
    "Stop",
    "Pause",
    "Go on",
    "Stop the count",
    "Microphone",
    "System sound",
    "Keys",
    "Clicks",
    "Camera",
    "Play",
    "GIF",
    "MP4",
    "fit",
    "1080p",
    "720p",
    "30",
    "24",
    "60",
    "Copy the video",
    "Record another",
    "Open the folder",
    "Side by side",
    "Stacked",
    "None",
    "Medium",
    "Wide",
    "numbered",
    "Remove this picture",
    "Record more",
    "machine",
    "Add details of this machine",
    "Clear all steps",
    "Save",
    "Copy as Markdown",
    "remove step 1",
    "Turn on",
    "Turn off",
    "15 s",
    "30 s",
    "60 s",
    "Save the last 30 seconds",
    "Watch and trim",
    "All",
    "Pictures",
    "Videos",
    "Steps",
    "Copy",
    "Move to the bin",
    "Delete",
    "Join pictures",
    "Shortcuts",
    "Recording",
    "Files",
    "General",
    "limit",
    "20 MB",
    "50 MB",
    "24 fps",
    "30 fps",
    "60 fps",
    "Undo",
    "Close",
    "naming",
    "keep",
    "Never",
    "After 30 days",
    "open-at-login",
    "appearance",
    "Dark",
    "Light",
    "As Windows",
    "window-close",
];

/// Every walk is another one, and the same one on every run.
static WALKS: AtomicU64 = AtomicU64::new(1);

/// Numbers that look random (xorshift).
struct Chance(u64);

impl Chance {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % end as u64).unwrap()
    }
}

/// Presses, drags, hotkeys and keys in any order. Nothing breaks, no window is lost, and there is always a way on.
#[gpui_kit::test(iterations = 12)]
fn anything_can_be_pressed_in_any_order(cx: &mut TestAppContext) {
    let seed = WALKS.fetch_add(1, Ordering::Relaxed);
    let mut chance = Chance(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let name = format!("uc-monkey-{seed}");
    let mut user = User::starts(&name, cx, nothing_wrong);
    let mut last = Vec::new();
    for _ in 0..250 {
        let open: Vec<Slot> = user.desk.read_with(user.cx, |desk, _| desk.windows.keys().copied().collect());
        let choice = chance.below(12);
        if open.is_empty() || choice == 0 {
            let calls = [
                Call::Open,
                Call::Deed(Deed::Picture),
                Call::Deed(Deed::Video),
                Call::Deed(Deed::LastRegion),
                Call::Deed(Deed::Replay),
                Call::Escape,
            ];
            let call = calls[chance.below(calls.len())];
            last.push(format!("{call:?}"));
            user.calls(call);
        } else {
            let slot = open[chance.below(open.len())];
            let mut there: Vec<&str> =
                EVERYTHING.iter().copied().filter(|label| user.has_in_sight(slot, label)).collect();
            there.extend(user.title(slot).map(|_| "window-close"));
            if choice == 1 || there.is_empty() {
                last.push(format!("{slot:?}: drag"));
                user.drags(slot, (300.0, 220.0), (620.0, 430.0));
            } else if choice == 2 {
                last.push(format!("{slot:?}: Esc"));
                user.types(slot, "escape");
            } else {
                let label = there[chance.below(there.len())];
                last.push(format!("{slot:?}: {label}"));
                user.presses(slot, label);
            }
        }
        if choice == 3 {
            user.waits(2);
        }
        let (open, there) = (user.windows().len(), user.cx.windows().len());
        let tail = &last[last.len().saturating_sub(12)..];
        assert_eq!(open, there, "a window was lost after {tail:?}");
    }
    // wherever the person has come to, the way back to the main window is open
    user.studio.update(user.cx, |studio, cx| {
        studio.cancel_picking(cx);
        studio.stop_recording(cx);
    });
    user.calls(Call::Open);
    assert!(user.windows().contains("Home"), "{:?} after {:?}", user.windows(), &last[last.len() - 12..]);
}

// ---- dragging ----

#[gpui_kit::test]
fn drag_the_picture_from_the_card_into_a_chat(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-drag-card", cx, nothing_wrong);
    user.has_a_picture();
    user.machine.did();
    user.drags_onto(Slot::Card, "the picture", "Folder");
    user.got(&["drag png with picture true"]);
}

#[gpui_kit::test]
fn choose_by_drawing_around_and_drag_out_of_the_library(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-drag-library", cx, nothing_wrong);
    for _ in 0..2 {
        user.has_a_picture();
        user.presses(Slot::Card, "Close the card");
    }
    user.presses(Slot::Home, "Library");
    let names = user
        .studio
        .read_with(user.cx, |studio, _| studio.entries().iter().map(|entry| entry.name.clone()).collect::<Vec<_>>());
    user.machine.did();
    user.draws_around(Slot::Home, &names[0], &names[1]);
    user.got_nothing_like("drag");
    user.presses(Slot::Home, "Copy");
    user.got(&["copy files png png"]);
    user.drags_onto(Slot::Home, &names[0], "All");
    user.got(&["drag png png with picture true"]);
}

#[gpui_kit::test]
fn drag_the_card_and_the_bar_out_of_the_way(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-move", cx, nothing_wrong);
    user.has_a_picture();
    user.machine.did();
    user.drags_onto(Slot::Card, "Copy", "Edit");
    user.got(&["move the window"]);
    user.presses(Slot::Card, "Copy");
    user.got(&["copy picture"]);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.drags_onto(Slot::Bar, "Keys", "Clicks");
    user.got(&["move the window"]);
    user.presses(Slot::Bar, "Start");
    user.got(&["record 400x300"]);
}

#[gpui_kit::test]
fn pull_the_region_of_a_video_before_it_starts(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-frame-drag", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.drags(Slot::Frame, (700.0, 350.0), (800.0, 350.0));
    for switch in ["Microphone", "System sound", "Keys", "Clicks", "Camera"] {
        user.presses(Slot::Bar, switch);
    }
    user.settings(|settings| settings.fps = 60);
    user.presses(Slot::Bar, "Start");
    user.got(&["record 500x300 microphone false 60 fps"]);
    user.presses(Slot::Bar, "Stop");
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Cancel");
}

/// The button goes up over the next monitor, outside of the window the drag began in.
#[gpui_kit::test]
fn a_region_ends_on_the_next_monitor(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-ends-there", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    let to_the_last_edge = |user: &mut User<'_>, slot: Slot| {
        let window = user.desk.read_with(user.cx, |desk, _| desk.windows[&slot]);
        user.cx.update_window(window, |_, window, _| window.viewport_size().width).unwrap()
    };
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "Take the picture");
    let edge = to_the_last_edge(&mut user, PICK);
    let place = |x: Pixels, y: f32| gpui_kit::point(x, gpui_kit::px(y));
    user.drags_between(PICK, place(edge / 2.0, 200.0), place(edge * 1.2, 400.0));
    assert!(!user.windows().contains("Pick(1)"), "it was let go there: {:?}", user.windows());
}

/// A region that reaches over to the next monitor is recorded whole, and pulled over to it before it starts.
#[gpui_kit::test]
fn record_a_region_over_two_monitors(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-wide", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    user.records();
    user.drags(PICK, (1000.0, 200.0), (1500.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.got(&["record 500x300"]);
    user.presses(Slot::Bar, "Stop");
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (900.0, 200.0), (1200.0, 500.0));
    user.drags(Slot::Frame, (1200.0, 350.0), (1400.0, 350.0));
    user.presses(Slot::Bar, "Start");
    user.got(&["record 500x300"]);
}

// ---- the rest of the settings, the library and the steps ----

#[gpui_kit::test]
fn put_a_step_into_other_words(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-step-words", cx, nothing_wrong);
    user.presses(Slot::Home, "Record steps");
    user.presses(Slot::Home, "Start with the first step");
    user.machine.elsewhere(Action::Click { at: (400, 300), target: None });
    user.settle();
    user.presses(Slot::Steps, "Stop");
    user.presses(Slot::Steps, "step 1");
    user.types(Slot::Steps, "ctrl-a");
    user.writes(Slot::Steps, "Order twice");
    user.presses(Slot::Steps, "Copy as Markdown");
    user.got(&["Order twice"]);
    user.presses(Slot::Steps, "Save");
    user.presses(Slot::Steps, "window-close");
    user.presses(Slot::Home, "Library");
    let name = newest(&mut user);
    user.double_presses(Slot::Home, &name);
    user.got(&[&format!("show {name}")]);
}

#[gpui_kit::test]
fn open_a_video_from_the_library(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-library-video", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.presses(Slot::Done, "window-close");
    user.calls(Call::Open);
    user.presses(Slot::Home, "Library");
    let name = newest(&mut user);
    user.double_presses(Slot::Home, &name);
    user.sees(&["Done", "Home"]);
    user.presses(Slot::Done, "window-close");
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn a_hotkey_that_is_taken_is_told(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-taken", cx, |_, tray| tray.refused.borrow_mut().push(Deed::Video));
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Shortcuts");
    // the keys of the video for the picture: refused, and nothing is lost
    user.presses(Slot::Home, "Ctrl + Shift + 1");
    user.types(Slot::Home, "ctrl-shift-2");
    assert!(user.can_press(Slot::Home, "Ctrl + Shift + 1"));
    // waiting for keys is ended with Escape
    user.presses(Slot::Home, "Ctrl + Shift + 1");
    user.types(Slot::Home, "escape");
    assert!(user.can_press(Slot::Home, "Ctrl + Shift + 1"));
}

#[gpui_kit::test]
fn choose_where_pictures_are_kept(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-folder", cx, nothing_wrong);
    let folder = std::env::temp_dir().join(format!("arrodes-chosen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Files");
    user.presses(Slot::Home, "pictures");
    let chosen = folder.clone();
    user.cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    user.settle();
    user.has_a_picture();
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    assert_eq!(count(&mut user), 1);
}

#[gpui_kit::test]
fn every_window_can_be_closed_and_opened_again(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-close", cx, nothing_wrong);
    for _ in 0..2 {
        user.presses(Slot::Home, "Settings");
        assert!(user.can_press(Slot::Home, "General"));
        user.presses(Slot::Home, "Library");
        assert!(user.can_press(Slot::Home, "Pictures"));
        user.presses(Slot::Home, "Record steps");
        user.presses(Slot::Home, "Start with the first step");
        user.sees(&["Home", "Steps"]);
        user.presses(Slot::Steps, "window-close");
        user.sees(&["Home"]);
        // the tray brings the main window back
        user.presses(Slot::Home, "window-close");
        user.calls(Call::Open);
        assert!(user.windows().contains("Home"));
        user.waits(20);
    }
}

#[gpui_kit::test]
fn the_main_window_holds_everything_it_shows(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-fit", cx, |_, tray| tray.refused.borrow_mut().push(Deed::Picture));
    user.has_a_picture();
    let name = newest(&mut user);
    user.opens(&name);
}

// ---- the ways into and out of picking ----

fn settings(user: &mut User<'_>) -> arrodes_core::settings::Settings {
    user.studio.read_with(user.cx, |studio, _| studio.settings().clone())
}

#[gpui_kit::test]
fn pick_with_the_keyboard_and_give_up_with_the_right_button(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-pick-keys", cx, nothing_wrong);
    user.takes_a_picture();
    user.clicks_right(PICK, (400.0, 300.0));
    user.sees(&["Home"]);
    user.takes_a_picture();
    user.types(PICK, "enter");
    user.sees(&["Edit", "Home"]);
    user.types(Slot::Edit, "enter");
    user.got(&["copy picture 800x420"]);
    user.waits(4);
    user.calls(Call::Deed(Deed::Picture));
    user.types(PICK, "space");
    user.sees(&["Edit", "Home"]);
}

#[gpui_kit::test]
fn everything_in_the_bar_of_the_picking_screen(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-pick-all", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    user.machine.did();
    user.calls(Call::Deed(Deed::Picture));
    user.presses(PICK, "Same region as last time");
    user.presses(Slot::Edit, "Copy");
    user.got(&["copy picture 400x300"]);
    user.calls(Call::Deed(Deed::Picture));
    user.presses(PICK, "Screen");
    user.presses(PICK, "All screens");
    user.presses(Slot::Edit, "Copy");
    user.waits(4);
    user.got(&["copy picture 2560x800"]);
    user.calls(Call::Deed(Deed::Picture));
    user.presses(PICK, "Region");
    user.presses(PICK, "After 3 seconds");
    user.presses(PICK, "After 3 seconds");
    user.drags(PICK, (300.0, 200.0), (500.0, 300.0));
    user.sees(&["Edit", "Home"]);
}

#[gpui_kit::test]
fn a_delay_with_every_kind_of_source(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-delay-all", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    user.cx.simulate_display_added(gpui_kit::DisplayId::new(2), None);
    user.settings(|settings| (settings.delay, settings.after_picture) = (3, AfterPicture::Copy));
    user.presses(Slot::Home, "Take a picture");
    for (source, target, size) in [
        ("App", Target::FrontWindow, "copy picture 800x420"),
        ("Screen", Target::Monitor(1), "copy picture 1280x800"),
        ("Screen", Target::Everything, "copy picture 2560x800"),
    ] {
        user.presses(Slot::Home, source);
        user.targets(target);
        user.takes_a_picture();
        user.sees(&["Wait"]);
        user.got_nothing_like("copy");
        user.waits(8);
        user.got(&[size]);
        user.sees(&["Home"]);
        user.calls(Call::Open);
        user.presses(Slot::Home, "Take a picture");
    }
}

#[gpui_kit::test]
fn the_hotkey_ends_the_count_too(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-delay-key", cx, nothing_wrong);
    user.settings(|settings| settings.delay = 5);
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.calls(Call::Deed(Deed::Picture));
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn record_a_whole_screen_and_the_one_beside_it(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-record-screen", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    // two screens: the one that is meant is chosen from their pictures
    user.presses(Slot::Home, "Screen");
    user.presses(Slot::Home, "Start recording");
    user.presses(Slot::Choose, "Screen 1");
    user.presses(Slot::Choose, "Start recording");
    user.studio.read_with(user.cx, |studio, _| assert_eq!(studio.plan().unwrap().area, MONITOR.area));
    user.got(&["record 1280x800"]);
    user.calls(Call::Deed(Deed::Video));
    assert!(user.windows().contains("Done"));
}

// ---- marks, the other half ----

#[gpui_kit::test]
fn marks_that_cannot_be_dropped_by_accident_with_the_button(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-mark-drop", cx, nothing_wrong);
    user.takes_a_picture();
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.presses(Slot::Edit, "Shape");
    user.drags(Slot::Edit, (400.0, 250.0), (600.0, 350.0));
    user.presses(Slot::Edit, "Close, keep nothing");
    user.sees(&["Edit", "Home"]);
    user.presses(Slot::Edit, "Close, keep nothing");
    user.sees(&["Home"]);
}

// ---- videos, the other half ----

#[gpui_kit::test]
fn a_video_that_is_too_long_for_the_limit(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-long", cx, |machine, _| {
        machine.seconds.store(4 * 3600, Ordering::Relaxed);
        machine.bytes.store(20_000_000_000, Ordering::Relaxed);
    });
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.drags_onto(Slot::Done, "trim-from", "Play");
    assert!(!user.can_press(Slot::Done, "Copy the video"), "it cannot fit, and the button says so");
    // the end to the start leaves a short piece, and that fits
    user.presses(Slot::Done, "GIF");
    user.presses(Slot::Done, "MP4");
    user.presses(Slot::Done, "fit");
    user.presses(Slot::Done, "1080p");
    user.presses(Slot::Done, "30");
    user.presses(Slot::Done, "60");
    user.presses(Slot::Done, "Copy the video");
    user.got(&["at 1080p 60 fps"]);
}

/// A small and slow video gets no better by an export, so nothing says that it would.
#[gpui_kit::test]
fn an_export_offers_no_more_than_the_video_has(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-no-more", cx, |machine, _| machine.small.store(true, Ordering::Relaxed));
    user.settings(|settings| settings.fps = 60);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    for more in ["1080p", "30", "60"] {
        assert!(!user.can_press(Slot::Done, more), "{more} is more than it has");
    }
    user.presses(Slot::Done, "720p");
    user.presses(Slot::Done, "Copy the video");
    user.got(&["at 720p 24 fps"]);
}

#[gpui_kit::test]
fn a_damaged_video_does_not_keep_the_person_waiting(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-damaged", cx, |machine, _| machine.faults.unreadable.store(true, Ordering::Relaxed));
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Done", "Home", "Notice"]);
    assert!(!user.can_press(Slot::Done, "Copied"));
    user.presses(Slot::Done, "Record another");
    // the one before waits unseen
    user.sees(&["Done", "Home", "Notice", "Pick(1)"]);
}

#[gpui_kit::test]
fn an_export_that_fails_can_be_tried_again(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-export-full", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.presses(Slot::Done, "GIF");
    user.machine.faults.disk_full.store(true, Ordering::Relaxed);
    user.presses(Slot::Done, "Copy the GIF");
    user.sees(&["Done", "Home"]);
    user.machine.faults.disk_full.store(false, Ordering::Relaxed);
    user.presses(Slot::Done, "Try again");
    user.got(&["copy files gif"]);
}

#[gpui_kit::test]
fn a_video_that_cannot_be_written_is_told(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-video-full", cx, |machine, _| machine.faults.disk_full.store(true, Ordering::Relaxed));
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Home", "Notice"]);
}

#[gpui_kit::test]
fn turn_the_last_moments_off_again(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-replay-off", cx, nothing_wrong);
    user.calls(Call::Deed(Deed::Replay));
    user.presses(Slot::Home, "keep-moments");
    user.presses(Slot::Home, "15 s");
    user.calls(Call::Deed(Deed::Replay));
    user.got(&["save the last 15 s"]);
    user.presses(Slot::Replay, "Folder");
    user.got(&["reveal mp4"]);
    user.presses(Slot::Home, "keep-moments");
    assert!(!settings(&mut user).replay);
    assert!(user.can_press(Slot::Home, "Last moments"));
}

// ---- the main window ----

#[gpui_kit::test]
fn what_was_set_is_still_set_after_a_restart(cx: &mut TestAppContext) {
    let name = "uc-restart";
    {
        let mut user = User::starts(name, cx, nothing_wrong);
        user.presses(Slot::Home, "webcam");
        user.presses(Slot::Home, "Take a picture");
        user.presses(Slot::Home, "5 s");
        user.settings(|settings| settings.delay = 0);
        user.has_a_picture();
        user.settings(|settings| settings.delay = 5);
        user.desk.update(user.cx, |desk, cx| {
            desk.close(Slot::Home, cx);
            desk.close(Slot::Card, cx);
        });
        user.settle();
    }
    let mut user = User::starts_in(places_left(name), cx, nothing_wrong);
    let settings = settings(&mut user);
    assert_eq!((settings.delay, settings.webcam, settings.knows_tray), (5, true, true));
    assert_eq!(count(&mut user), 1);
}

#[gpui_kit::test]
fn old_files_go_to_the_bin_at_the_start(cx: &mut TestAppContext) {
    let name = "uc-old";
    let places = crate::studio::tests::places(name);
    std::fs::create_dir_all(&places.pictures).unwrap();
    std::fs::write(&places.settings, "keep_days = 30").unwrap();
    for file in ["2020-01-01 10.00.00.png", "holiday.png"] {
        std::fs::write(places.pictures.join(file), "x").unwrap();
        let file = std::fs::File::options().append(true).open(places.pictures.join(file)).unwrap();
        file.set_modified(std::time::SystemTime::now() - Duration::from_hours(24 * 90)).unwrap();
    }
    let mut user = User::starts_in(places, cx, nothing_wrong);
    assert_eq!(count(&mut user), 1);
    assert_eq!(newest(&mut user), "holiday");
}

// ---- settings, the other half ----

#[gpui_kit::test]
fn every_choice_of_the_settings(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-every-setting", cx, |machine, _| {
        *machine.front.lock().unwrap() = Some("Cart".into());
    });
    user.presses(Slot::Home, "Settings");
    let pages: [(&str, &[&str]); 5] = [
        ("Recording", &["10 MB"]),
        ("Camera and keys", &["Bottom, right"]),
        ("Files", &["Window name + time", "Look at it", "After 90 days", "Never"]),
        ("General", &["Until closed", "Only copy", "Card"]),
        ("Look", &["As Windows", "Dark", "Nord"]),
    ];
    for (page, choices) in pages {
        user.presses(Slot::Home, page);
        for choice in choices {
            user.presses(Slot::Home, choice);
        }
    }
    let s = settings(&mut user);
    assert_eq!((s.limit_mb, s.keep_days, s.card_seconds, s.theme.as_str()), (10, 0, 0, "nord"));
    user.has_a_picture();
    assert!(newest(&mut user).starts_with("Cart "));
    user.leaves(Slot::Card);
    user.waits(60);
    assert!(user.windows().contains("Card"), "it stays until it is closed");
}

#[gpui_kit::test]
fn a_folder_dialog_that_is_given_up_changes_nothing(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-folder-no", cx, nothing_wrong);
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Files");
    user.presses(Slot::Home, "videos");
    user.cx.simulate_path_prompt_response(|_| None);
    user.settle();
    assert!(user.can_press(Slot::Home, "videos"));
}

// ---- the library, the other half ----

#[gpui_kit::test]
fn a_file_that_is_gone_or_damaged_is_told(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-gone", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    user.presses(Slot::Home, "Library");
    let name = newest(&mut user);
    user.machine.faults.unreadable.store(true, Ordering::Relaxed);
    user.double_presses(Slot::Home, &name);
    user.sees(&["Home", "Notice"]);
}

#[gpui_kit::test]
fn a_busy_clipboard_is_told(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-clipboard", cx, |machine, _| machine.faults.no_clipboard.store(true, Ordering::Relaxed));
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Edit, "Copy");
    assert!(user.windows().contains("Notice"));
}

// ---- steps, the other half ----

#[gpui_kit::test]
fn steps_stop_when_their_window_is_closed(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-steps-close", cx, nothing_wrong);
    user.presses(Slot::Home, "Record steps");
    user.presses(Slot::Home, "Start with the first step");
    user.machine.elsewhere(Action::Typing);
    user.machine.elsewhere(Action::Typing);
    user.settle();
    user.presses(Slot::Steps, "window-close");
    user.got(&["watch no more"]);
    // what was recorded is still there
    user.presses(Slot::Home, "Record steps");
    user.presses(Slot::Home, "Show the 1 steps");
    user.presses(Slot::Steps, "step 1");
    user.presses(Slot::Steps, "Add details of this machine");
    user.presses(Slot::Steps, "Copy as Markdown");
    user.got(&["Type the text"]);
    user.machine.faults.disk_full.store(true, Ordering::Relaxed);
    user.presses(Slot::Steps, "Save");
    assert!(user.windows().contains("Notice"));
}

// ---- what the measurement of the walks has found missing ----

#[gpui_kit::test]
fn the_count_of_a_video_runs_out_and_it_records(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-count-out", cx, nothing_wrong);
    user.settings(|settings| settings.delay = 1);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.got_nothing_like("record");
    // the count of a video goes by the real clock
    std::thread::sleep(Duration::from_secs(1) + POLL);
    user.waits(1);
    user.got(&["record 400x300"]);
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Done", "Home"]);
}

/// Wherever a small region is moved to, what can be done with it stays within reach.
#[gpui_kit::test]
fn the_region_is_moved_into_every_corner(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-move-region", cx, nothing_wrong);
    user.takes_a_picture();
    user.drags(PICK, (600.0, 350.0), (700.0, 450.0));
    let mut at = (650.0, 400.0);
    for to in [(50.0, 50.0), (1230.0, 50.0), (1230.0, 750.0), (50.0, 750.0)] {
        user.drags(Slot::Edit, at, to);
        at = to;
        for label in ["Choose and move", "Point it out", "Copy", "Close, keep nothing"] {
            assert!(user.has_in_sight(Slot::Edit, label), "{label} at {to:?}");
        }
        let (tools, ends) = (user.finds(Slot::Edit, "Point it out"), user.finds(Slot::Edit, "Close, keep nothing"));
        assert!(!tools.unwrap().intersects(&ends.unwrap()), "at {to:?}");
    }
    user.presses(Slot::Edit, "Copy");
    user.got(&["copy picture 100x100"]);
}

/// The bar of a mark is wide; at the left of the screen it stands beside the tools and not outside.
#[gpui_kit::test]
fn a_mark_in_a_region_at_the_left_is_changed(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-left-region", cx, nothing_wrong);
    for bottom in [400.0, 790.0] {
        user.takes_a_picture();
        user.drags(PICK, (60.0, 60.0), (300.0, bottom));
        user.presses(Slot::Edit, "Shape");
        user.drags(Slot::Edit, (100.0, 120.0), (200.0, 200.0));
        for label in ["Box", "Remove", "Copy", "Close, keep nothing"] {
            assert!(user.has_in_sight(Slot::Edit, label), "{label} below {bottom}");
        }
        user.presses(Slot::Edit, "Close, keep nothing");
        user.presses(Slot::Edit, "Close, keep nothing");
        user.sees(&["Home"]);
    }
}

#[gpui_kit::test]
fn a_tool_says_what_it_does_when_the_mouse_rests_on_it(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-tooltip", cx, nothing_wrong);
    user.takes_a_picture();
    user.rests_on(PICK, "Cancel");
    assert!(user.finds(PICK, "tooltip Cancel").is_some());
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert!(user.finds(Slot::Edit, "tooltip Shape").is_none());
    user.rests_on(Slot::Edit, "Shape");
    assert!(user.finds(Slot::Edit, "tooltip Shape").is_some());
}

/// The system draws the title bars; the app tells it their words and their shade.
#[gpui_kit::test]
fn the_title_bar_of_the_system_goes_along_with_the_app(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-title-bar", cx, nothing_wrong);
    let shades = |user: &User<'_>| user.machine.bars.lock().unwrap().values().copied().collect::<Vec<_>>();
    user.settings(|settings| settings.appearance = Appearance::Light);
    user.settle();
    assert_eq!(shades(&user), [false]);
    user.settings(|settings| settings.appearance = Appearance::Dark);
    user.presses(Slot::Home, "Settings");
    assert_eq!(shades(&user), [true]);
    assert_eq!(user.title(Slot::Home), Some("Arrodes".to_owned()));
    user.settings(|settings| settings.language = arrodes_core::settings::Language::Vietnamese);
    user.settle();
    assert_eq!(user.title(Slot::Home), Some("Arrodes".to_owned()));
    assert!(user.finds(Slot::Home, "window-close").is_none(), "there is only one bar");
}

/// Where the system draws no title bar the window has one of the app, and it closes the window the same way.
#[gpui_kit::test]
fn a_window_without_a_bar_of_the_system_has_one_of_the_app(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-own-bar", cx, nothing_wrong);
    user.presses(Slot::Home, "Settings");
    user.loses_its_bar(Slot::Home);
    assert!(user.finds(Slot::Home, "window-close").is_some());
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn every_corner_and_edge_of_the_region_is_pulled(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-corners", cx, nothing_wrong);
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    for (from, to) in [
        ((700.0, 200.0), (710.0, 190.0)),
        ((300.0, 500.0), (290.0, 510.0)),
        ((500.0, 190.0), (500.0, 180.0)),
        ((500.0, 510.0), (500.0, 520.0)),
        ((290.0, 350.0), (280.0, 350.0)),
    ] {
        user.drags(Slot::Edit, from, to);
    }
    user.presses(Slot::Edit, "Copy");
    user.got(&["copy picture 430x340"]);
}

#[gpui_kit::test]
fn a_broken_settings_file_is_told_and_kept(cx: &mut TestAppContext) {
    let places = crate::studio::tests::places("uc-broken");
    std::fs::create_dir_all(&places.pictures).unwrap();
    std::fs::write(&places.settings, "delay = many").unwrap();
    let kept = places.settings.with_extension("broken.toml");
    let mut user = User::starts_in(places, cx, nothing_wrong);
    user.sees(&["Home", "Notice"]);
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "delay = many");
}

#[gpui_kit::test]
fn settings_that_cannot_be_written_are_told(cx: &mut TestAppContext) {
    let places = crate::studio::tests::places("uc-no-settings");
    // a folder stands where the file should be: it can neither be read nor written
    std::fs::create_dir_all(&places.settings).unwrap();
    std::fs::write(places.settings.join("in the way"), "").unwrap();
    let mut user = User::starts_in(places, cx, nothing_wrong);
    user.sees(&["Home", "Notice"]);
    user.presses(Slot::Notice, "Close the card");
    user.presses(Slot::Home, "webcam");
    user.sees(&["Home", "Notice"]);
}

#[gpui_kit::test]
fn two_faults_of_a_recording_are_both_told(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-problems", cx, |machine, _| {
        *machine.problems.lock().unwrap() = vec!["webcam: no camera".into(), "microphone: unplugged".into()];
    });
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    let lines = user.desk.read_with(user.cx, |desk, cx| desk.told.read(cx).lines.len());
    assert_eq!(lines, 2);
}

#[gpui_kit::test]
fn faults_that_come_later(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-later", cx, |machine, _| machine.faults.no_hooks.store(true, Ordering::Relaxed));
    user.presses(Slot::Home, "Record steps");
    user.presses(Slot::Home, "Start with the first step");
    assert!(user.windows().contains("Notice"));
    assert!(user.can_press(Slot::Steps, "Start"), "it can be tried again");
    user.presses(Slot::Steps, "window-close");
    user.presses(Slot::Notice, "Close the card");
    // the screen is refused when the count is over
    user.settings(|settings| settings.delay = 2);
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.machine.faults.no_screenshot.store(true, Ordering::Relaxed);
    user.waits(3);
    user.sees(&["Home", "Notice"]);
}

#[gpui_kit::test]
fn the_last_region_as_the_choice_of_the_main_window(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-last-target", cx, nothing_wrong);
    user.targets(Target::LastRegion);
    // there is none yet, so it is picked
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Edit, "Save");
    user.machine.did();
    user.calls(Call::Open);
    user.takes_a_picture();
    user.presses(Slot::Edit, "Copy");
    user.got(&["copy picture 400x300"]);
}

#[gpui_kit::test]
fn take_the_screen_that_is_pressed(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-take", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "Screen");
    user.takes_a_picture();
    user.types(PICK, "x");
    user.lets_go(PICK, (400.0, 300.0));
    user.sees(&["Home", "Pick(1)"]);
    user.clicks(PICK, (400.0, 300.0));
    user.presses(Slot::Edit, "Copy");
    user.got(&["copy picture 1280x800"]);
    user.waits(4);
    user.calls(Call::Deed(Deed::Video));
    user.clicks(PICK, (400.0, 300.0));
    user.sees(&["Bar", "Frame", "Home"]);
}

#[gpui_kit::test]
fn every_hotkey_gets_new_keys(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-all-keys", cx, nothing_wrong);
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Shortcuts");
    let old: Vec<String> = user.studio.read_with(user.cx, |studio, _| {
        Deed::ALL[1..6].iter().map(|deed| hotkey_text(studio.settings().hotkeys.get(*deed))).collect()
    });
    for (keys, new) in old.iter().zip(["ctrl-alt-a", "ctrl-alt-b", "ctrl-alt-c", "ctrl-alt-d", "f9"]) {
        user.presses(Slot::Home, keys);
        // a hotkey that is pressed while new keys are awaited does nothing else
        user.calls(Call::Deed(Deed::Picture));
        user.types(Slot::Home, "a");
        user.types(Slot::Home, new);
    }
    for new in ["Ctrl + Alt + A", "Ctrl + Alt + B", "Ctrl + Alt + C", "Ctrl + Alt + D", "F9"] {
        assert!(user.can_press(Slot::Home, new), "{new}");
    }
    user.sees(&["Home"]);
}

/// Who begins to type new keys and does something else has all the hotkeys again.
#[gpui_kit::test]
fn typing_new_keys_is_given_up_by_pressing_elsewhere(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-keys-elsewhere", cx, nothing_wrong);
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Shortcuts");
    let typing = |user: &mut User<'_>| user.studio.read_with(user.cx, |studio, _| studio.is_typing_hotkey());
    user.presses(Slot::Home, "Ctrl + Shift + 1");
    assert!(typing(&mut user));
    user.presses(Slot::Home, "Shortcuts");
    assert!(!typing(&mut user));
    // a digit with Shift may come as the sign it writes
    user.presses(Slot::Home, "Ctrl + Shift + 1");
    user.types(Slot::Home, "ctrl-shift-!");
    assert_eq!(settings(&mut user).hotkeys.get(Deed::Picture), "ctrl+shift+Digit1");
    user.presses(Slot::Home, "Ctrl + Shift + 1");
    user.types(Slot::Home, "backspace");
    assert_eq!(settings(&mut user).hotkeys.get(Deed::Picture), "");
}

/// On a small keyboard Fn and a letter give Print Screen. The system keeps that key for itself until the person takes it.
#[gpui_kit::test]
fn take_pictures_with_print_screen(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-print-screen", cx, |_, tray| tray.snips.set(true));
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Shortcuts");
    user.presses(Slot::Home, "Ctrl + Shift + 1");
    user.tray.typed.borrow_mut().push_back((Held::default(), "printscreen"));
    user.waits(1);
    assert_eq!(settings(&mut user).hotkeys.get(Deed::Picture), "PrintScreen");
    assert!(user.tray.snips.get(), "nothing of the system is changed unasked");
    user.presses(Slot::Home, "Use it here");
    assert!(!user.tray.snips.get());
    // given back, the shortcut stays and waits again
    user.presses(Slot::Home, "Give it back");
    assert!(user.tray.snips.get());
    assert_eq!(settings(&mut user).hotkeys.get(Deed::Picture), "PrintScreen");
    user.presses(Slot::Home, "Use it here");
    assert!(!user.tray.snips.get());
    // with other keys for it the system has its own again
    user.presses(Slot::Home, "Print Screen");
    user.types(Slot::Home, "ctrl-alt-p");
    assert!(user.tray.snips.get());
    assert!(!settings(&mut user).took_print_screen);
}

#[gpui_kit::test]
fn the_rest_of_the_choices(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-rest", cx, |machine, _| machine.faults.no_microphone.store(true, Ordering::Relaxed));
    let folder = std::env::temp_dir().join(format!("arrodes-videos-{}", std::process::id()));
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Camera and keys");
    user.presses(Slot::Home, "Bottom, left");
    user.presses(Slot::Home, "Files");
    user.presses(Slot::Home, "videos");
    let chosen = folder.clone();
    user.cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    user.settle();
    // the microphone cannot be heard: said in the frame, and the video is made all the same
    user.records();
    user.presses(Slot::Ask, "Record without it");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    user.presses(Slot::Done, "window-close");
    user.calls(Call::Open);
    user.presses(Slot::Home, "Library");
    let name = newest(&mut user);
    user.types(Slot::Home, "x");
    user.presses(Slot::Home, &name);
    user.presses(Slot::Home, "Copy");
    user.got(&["copy files mp4"]);
    user.types(Slot::Home, "enter");
    assert!(user.windows().contains("Done"));
}

#[gpui_kit::test]
fn put_the_card_of_the_saved_moments_away(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-hide", cx, nothing_wrong);
    user.settings(|settings| settings.replay = true);
    user.presses(Slot::Home, "Last moments");
    user.presses(Slot::Home, "Save the last 30 seconds");
    user.presses(Slot::Replay, "Hide this card");
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn change_ones_mind_faster_than_a_window_opens(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-fast", cx, nothing_wrong);
    user.studio.update(user.cx, |studio, cx| studio.begin(Purpose::Picture, cx));
    user.studio.update(user.cx, Studio::cancel_picking);
    user.settle();
    user.sees(&["Home"]);
    user.calls(Call::Quit);
}

#[gpui_kit::test]
fn orders_that_come_at_the_wrong_time_do_nothing(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-wrong-time", cx, nothing_wrong);
    let away = Area { left: 9000, top: 9000, width: 10, height: 10 };
    for purpose in [Purpose::Picture, Purpose::Video] {
        user.studio.update(user.cx, |studio, cx| {
            studio.begin(purpose, cx);
            studio.picked(away, cx);
        });
        user.settle();
        assert!(user.windows().contains("Notice"));
    }
    user.studio.update(user.cx, |studio, cx| {
        studio.toggle_pause(cx);
        studio.record_steps(cx);
        studio.record_steps(cx);
        studio.stop_steps(cx);
        studio.drag_out(vec!["a.png".into()], None, cx);
        studio.drag_out(vec!["b.png".into()], None, cx);
        studio.begin(Purpose::Video, cx);
        studio.picked(away, cx);
        studio.begin(Purpose::Video, cx);
        studio.picked(MONITOR.area, cx);
        studio.start_recording(cx);
        studio.reframe_recording(away, cx);
    });
    user.settle();
    user.got(&["drag png with picture false", "record 1280x800"]);
}

#[gpui_kit::test]
fn a_monitor_that_the_interface_does_not_know(cx: &mut TestAppContext) {
    // the second monitor is there for the machine, but GPUI has no display for it
    let mut user = User::starts("uc-unknown", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    user.settings(|settings| (settings.source, settings.after_picture) = (Source::Monitor, AfterPicture::Save));
    user.targets(Target::Monitor(2));
    user.studio.update(user.cx, |studio, cx| studio.begin(Purpose::Video, cx));
    user.settle();
    user.sees(&["Bar", "Home"]);
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Done", "Home"]);
    user.presses(Slot::Done, "window-close");
    user.takes_a_picture();
    user.sees(&["Card", "Home"]);
    user.presses(Slot::Card, "Edit");
    user.presses(Slot::Drawing(1), "Save");
    user.sees(&["Drawing(1)", "Home"]);
}

/// Everything that is copied is answered where it was asked for, and nothing is said when it did not work.
#[gpui_kit::test]
fn every_copy_is_answered(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-answers", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    let name = newest(&mut user);
    let broken = |user: &User<'_>, broken: bool| user.machine.faults.no_clipboard.store(broken, Ordering::Relaxed);

    user.presses(Slot::Home, "Library");
    user.presses(Slot::Home, &name);
    broken(&user, true);
    user.presses(Slot::Home, "Copy");
    assert!(!user.is_answered(Slot::Home));
    broken(&user, false);
    user.presses(Slot::Home, "Copy");
    assert!(user.is_answered(Slot::Home));
    user.leaves(Slot::Home);
    user.waits(12);
    assert!(!user.is_answered(Slot::Home), "it goes by itself");
    user.types(Slot::Home, "escape ctrl-c");
    assert!(!user.is_answered(Slot::Home), "nothing was chosen, so nothing was copied");
    user.types(Slot::Home, "ctrl-a ctrl-c");
    assert!(user.is_answered(Slot::Home));

    user.presses(Slot::Home, "Record steps");
    user.presses(Slot::Home, "Start with the first step");
    user.machine.elsewhere(Action::Typing);
    user.settle();
    user.presses(Slot::Steps, "Stop");
    broken(&user, true);
    user.presses(Slot::Steps, "Copy as Markdown");
    assert!(!user.can_press(Slot::Steps, "Copied"));
    broken(&user, false);
    user.presses(Slot::Steps, "Copy as Markdown");
    assert!(user.is_answered(Slot::Steps));
    user.presses(Slot::Steps, "Save");
    user.presses(Slot::Steps, "Open the folder");
    user.got(&["show pictures"]);
}

#[gpui_kit::test]
fn take_back_what_was_thrown_away(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-undo", cx, nothing_wrong);
    for _ in 0..2 {
        user.has_a_picture();
        user.presses(Slot::Card, "Close the card");
    }
    user.presses(Slot::Home, "Library");
    user.types(Slot::Home, "ctrl-a");
    user.presses(Slot::Home, "Delete");
    assert_eq!(count(&mut user), 2, "several are asked for once more");
    user.presses(Slot::Home, "Delete");
    assert_eq!(count(&mut user), 0);
    user.presses(Slot::Home, "Undo");
    assert_eq!(count(&mut user), 2);
    user.waits(20);
    user.got_nothing_like("bin");
    // what is thrown away just before the end of the app still goes
    let name = newest(&mut user);
    user.types(Slot::Home, "escape");
    user.presses(Slot::Home, &name);
    user.presses(Slot::Home, "Delete");
    user.calls(Call::Quit);
    user.got(&["bin"]);
}

#[gpui_kit::test]
fn a_card_goes_when_its_picture_was_taken(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-taken-card", cx, nothing_wrong);
    user.has_a_picture();
    user.drags_onto(Slot::Card, "the picture", "Folder");
    user.sees(&["Card", "Home"]);
    user.machine.taken.store(true, Ordering::Relaxed);
    user.drags_onto(Slot::Card, "the picture", "Folder");
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn drag_something_out_of_the_library_into_a_chat(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-drag-recent", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    let name = newest(&mut user);
    user.machine.did();
    user.presses(Slot::Home, "Library");
    user.drags_onto(Slot::Home, &name, "Videos");
    user.got(&["drag png with picture true"]);
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn a_cut_video_is_not_closed_by_accident(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-close-changed", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.drags_onto(Slot::Done, "trim-to", "Play");
    user.presses(Slot::Done, "GIF");
    user.presses(Slot::Done, "window-close");
    user.sees(&["Done", "Home"]);
    user.presses(Slot::Done, "Copy the GIF");
    user.presses(Slot::Done, "Folder");
    user.presses(Slot::Done, "Make another file");
    user.presses(Slot::Done, "MP4");
    user.presses(Slot::Done, "window-close");
    user.presses(Slot::Done, "Close");
    user.sees(&["Home"]);
}

/// Another size, rate or kind is chosen again with one press, so nothing is asked about it.
#[gpui_kit::test]
fn a_video_with_other_choices_closes_at_once(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-close-chosen", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.presses(Slot::Done, "GIF");
    user.presses(Slot::Done, "window-close");
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn the_hotkey_again_takes_the_picking_back(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-twice", cx, nothing_wrong);
    user.desk.update(user.cx, |desk, cx| desk.close(Slot::Home, cx));
    user.calls(Call::Deed(Deed::Picture));
    user.sees(&["Pick(1)"]);
    user.calls(Call::Deed(Deed::Picture));
    user.sees(&[]);
}

/// The shutter, the count, the start and the end can be heard, and none of it gets into the video.
#[gpui_kit::test]
fn what_is_done_can_be_heard(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-sounds", cx, nothing_wrong);
    user.has_a_picture();
    user.got(&["sound Shutter"]);
    user.presses(Slot::Card, "Close the card");
    user.settings(|settings| settings.delay = 2);
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.got_nothing_like("Shutter");
    user.waits(3);
    user.got(&["sound Tick", "sound Shutter"]);
    user.presses(Slot::Edit, "Close, keep nothing");

    user.settings(|settings| settings.delay = 0);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.machine.did();
    user.presses(Slot::Bar, "Start");
    let did = user.machine.did();
    let at = |what: &str| did.iter().position(|did| did.contains(what)).unwrap();
    assert!(at("sound Start to its end") < at("record 400x300"), "{did:?}");
    // the recording hears the machine, so a picture is taken in silence
    user.calls(Call::Deed(Deed::Picture));
    user.got_nothing_like("sound");
    user.presses(Slot::Bar, "Stop");
    let did = user.machine.did();
    let at = |what: &str| did.iter().position(|did| did.contains(what)).unwrap();
    assert!(at("finish") < at("sound Stop"), "{did:?}");

    user.presses(Slot::Done, "window-close");
    user.calls(Call::Open);
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "General");
    user.presses(Slot::Home, "sounds");
    user.has_a_picture();
    user.got_nothing_like("sound");
}

#[gpui_kit::test]
fn a_notice_goes_by_itself_when_nobody_touches_it(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-notice", cx, |machine, _| machine.faults.no_screenshot.store(true, Ordering::Relaxed));
    user.takes_a_picture();
    user.sees(&["Home", "Notice"]);
    user.enters(Slot::Notice);
    user.waits(20);
    user.sees(&["Home", "Notice"]);
    user.leaves(Slot::Notice);
    user.waits(10);
    user.sees(&["Home", "Notice"]);
    user.waits(6);
    user.sees(&["Home"]);
}

/// The card has the shape of its picture: nothing is empty above, below or beside it.
#[gpui_kit::test]
fn the_card_fits_the_picture(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-shape", cx, nothing_wrong);
    user.settings(|settings| settings.after_picture = AfterPicture::Save);
    for (to, shape) in
        [((700.0, 425.0), 9.0 / 16.0), ((400.0, 600.0), 1.0), ((1100.0, 240.0), 0.05), ((340.0, 240.0), 1.0)]
    {
        user.calls(Call::Deed(Deed::Picture));
        user.drags(PICK, (300.0, 200.0), to);
        let picture = user.finds(Slot::Card, "the picture").unwrap().size;
        let least = user.cx.update(|cx| Look::of(cx).part.shell_header);
        let wanted = (picture.width * shape).max(least);
        assert!((picture.height - wanted).abs() <= look_line(user.cx), "{picture:?} for {shape}");
        user.presses(Slot::Card, "Close the card");
    }
}

fn look_line(cx: &mut TestAppContext) -> Pixels {
    cx.update(|cx| Look::of(cx).border.focus)
}

#[gpui_kit::test]
fn the_picture_flies_to_its_card(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-fly", cx, nothing_wrong);
    user.settings(|settings| settings.after_picture = AfterPicture::Save);
    user.calls(Call::Deed(Deed::Picture));
    // the picture is taken without the rest that every other step takes
    user.studio.update(user.cx, |studio, cx| {
        studio.picked(Area { left: 300, top: 200, width: 400, height: 300 }, cx);
    });
    user.cx.run_until_parked();
    let flies = user.desk.read_with(user.cx, |desk, _| desk.fly.is_some());
    assert!(flies, "it stands where it was taken and waits for its card");
    user.settle();
    user.sees(&["Card", "Home"]);
    user.presses(Slot::Card, "Close the card");
    // who has switched animations off gets the card at once
    user.cx.update(|cx| cx.set_reduce_motion(true));
    user.has_a_picture();
    user.sees(&["Card", "Home"]);
}

#[gpui_kit::test]
fn cards_stand_above_each_other_and_close_in_any_order(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-stack", cx, nothing_wrong);
    user.settings(|settings| settings.replay = true);
    user.calls(Call::Deed(Deed::Replay));
    user.has_a_picture();
    user.studio.update(user.cx, |_, cx| Studio::tell("clipboard: busy".into(), cx));
    user.settle();
    user.sees(&["Card", "Home", "Notice", "Replay"]);
    let places = user.machine.places();
    let cards: Vec<_> = places.values().filter(|area| area.width < 600).collect();
    assert_eq!(cards.len(), 3, "{places:?}");
    for (i, card) in cards.iter().enumerate() {
        for other in &cards[i + 1..] {
            assert!(card.within(**other).is_none(), "{card:?} lies over {other:?}");
        }
    }
    // the middle one first, then the others in no order
    user.presses(Slot::Card, "Close the card");
    user.presses(Slot::Replay, "Hide this card");
    user.presses(Slot::Notice, "Close the card");
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn a_large_library_is_shown_a_page_at_a_time(cx: &mut TestAppContext) {
    let places = crate::studio::tests::places("uc-large");
    std::fs::create_dir_all(&places.pictures).unwrap();
    for i in 0..70 {
        std::fs::write(places.pictures.join(format!("2026-12-26 10.{:02}.{:02}.png", i / 60, i % 60)), "x").unwrap();
    }
    // the rest of a video that a crash has cut off, and a file that was never written
    std::fs::create_dir_all(&places.videos).unwrap();
    std::fs::write(places.videos.join(".unfinished 2026-12-26 09.00.00.mp4"), "x").unwrap();
    // and one that can be rescued
    std::fs::write(places.videos.join(".unfinished 2026-12-26 09.05.00.mp4"), "whole").unwrap();
    std::fs::write(places.videos.join("2026-12-26 09.10.00.mp4"), "").unwrap();
    let mut user = User::starts_in(places, cx, nothing_wrong);
    assert_eq!(count(&mut user), 71, "the rescued video is one of them");
    let names =
        user.studio.read_with(user.cx, |studio, _| studio.entries().iter().map(|e| e.name.clone()).collect::<Vec<_>>());
    assert!(names.contains(&"2026-12-26 09.05.00".to_owned()));
    user.presses(Slot::Home, "Library");
    let known = |user: &User<'_>| user.desk.read_with(user.cx, |desk, cx| desk.thumbs.read(cx).count());
    assert_eq!(known(&user), 60);
    assert!(user.finds(Slot::Home, "Show more").is_some());
    user.machine.did();
}

#[gpui_kit::test]
fn a_long_gif_is_warned_of(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-long-gif", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.presses(Slot::Done, "GIF");
    user.presses(Slot::Done, "Copy the GIF");
    user.got(&["copy files gif"]);
}

/// A video is copied only when the person presses Copy, and only then it is said.
#[gpui_kit::test]
fn a_video_is_copied_only_when_asked(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-honest", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    assert!(user.can_press(Slot::Done, "Copy the video") && !user.can_press(Slot::Done, "Copied"));
    user.got_nothing_like("copy");
    user.presses(Slot::Done, "window-close");
    user.calls(Call::Open);
    user.machine.did();
    let name = newest(&mut user);
    user.opens(&name);
    assert!(!user.can_press(Slot::Done, "Copied"));
    user.got_nothing_like("copy");
    user.presses(Slot::Done, "Copy the video");
    let did = user.machine.did();
    assert!(did.iter().any(|did| did == "copy files mp4") && !did.iter().any(|did| did.contains("export")), "{did:?}");
    assert!(user.can_press(Slot::Done, "Copied"));
    // looked at only, so it closes without a question
    // the answer comes down from above, and stands below the title bar then
    user.waits(1);
    assert!(user.is_answered(Slot::Done));
    user.presses(Slot::Done, "window-close");
    user.sees(&["Home"]);
}

/// It runs all the time and is felt on a slow machine, so it only runs when it was asked for since the start.
#[gpui_kit::test]
fn keeping_never_starts_by_itself(cx: &mut TestAppContext) {
    let name = "uc-keep-restart";
    {
        let mut user = User::starts(name, cx, nothing_wrong);
        user.presses(Slot::Home, "Last moments");
        user.presses(Slot::Home, "15 s");
        user.presses(Slot::Home, "keep-moments");
        user.got(&["keep 15 s"]);
        user.desk.update(user.cx, |desk, cx| {
            desk.close(Slot::Home, cx);
            desk.close(Slot::Home, cx);
        });
        user.settle();
    }
    let mut user = User::starts_in(places_left(name), cx, nothing_wrong);
    user.got_nothing_like("keep");
    user.sees(&["Home"]);
    // how long is remembered, only not that it runs
    user.presses(Slot::Home, "Last moments");
    user.presses(Slot::Home, "keep-moments");
    user.got(&["keep 15 s"]);
}

#[gpui_kit::test]
fn the_keys_everybody_knows(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-known-keys", cx, nothing_wrong);
    for (done, did) in [("ctrl-c", "copy picture"), ("ctrl-s", "save picture"), ("ctrl-s", "save picture")] {
        user.takes_a_picture();
        user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
        user.machine.did();
        user.types(Slot::Edit, done);
        user.got(&[did]);
        // two in one second would have the same name
        std::thread::sleep(Duration::from_secs(1));
        user.calls(Call::Open);
    }
    user.presses(Slot::Home, "Library");
    user.types(Slot::Home, "delete");
    assert_eq!(count(&mut user), 2, "nothing was chosen");
    user.types(Slot::Home, "ctrl-a delete enter");
    assert_eq!(count(&mut user), 0);
    user.presses(Slot::Home, "Undo");
    assert_eq!(count(&mut user), 2);
}

/// The last region lay on a monitor that is gone: a new one is asked for, and no empty picture is made.
#[gpui_kit::test]
fn the_last_region_on_an_unplugged_monitor(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-unplugged", cx, nothing_wrong);
    let gone = Area { left: 9000, top: 100, width: 300, height: 200 };
    user.settings(|settings| settings.last_region = Some(gone.into()));
    user.calls(Call::Deed(Deed::LastRegion));
    assert!(user.windows().iter().any(|name| name.starts_with("Pick")), "{:?}", user.windows());
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.sees(&["Edit", "Home"]);
}

/// While the file is being completed the bar says so. It does not offer to start again for the blink of an eye.
#[gpui_kit::test]
fn the_bar_says_that_the_video_is_being_saved(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-saving", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert!(user.can_press(Slot::Bar, "Start"));
    user.presses(Slot::Bar, "Start");
    assert!(!user.can_press(Slot::Bar, "Start"), "it runs already");
    // the moment in between, before anything else may go on
    user.studio.update(user.cx, Studio::stop_recording);
    let bar = user.desk.read_with(user.cx, |desk, _| desk.windows[&Slot::Bar]);
    user.cx.update_window(bar, |_, window, cx| window.draw(cx).clear(cx)).unwrap();
    assert!(user.can_press(Slot::Bar, "Saving the video…") && !user.can_press(Slot::Bar, "Start"));
    user.settle();
    user.sees(&["Done", "Home"]);
}

/// The window of the bar is as wide as the bar in every state, so the last button is never cut off.
#[gpui_kit::test]
fn the_whole_bar_is_seen_in_every_state(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-whole-bar", cx, nothing_wrong);
    let whole = |user: &mut User<'_>, last: &str| {
        let button = user.finds(Slot::Bar, last).unwrap();
        let placed = user.machine.placed_last().unwrap();
        #[allow(clippy::cast_precision_loss, reason = "a bar has a few hundred pixels")]
        let (width, height) = (placed.width as f32, placed.height as f32);
        assert!(
            f32::from(button.right()) < width && f32::from(button.bottom()) < height,
            "{last}: {button:?} in {placed:?}"
        );
    };
    user.settings(|settings| settings.language = arrodes_core::settings::Language::Vietnamese);
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    whole(&mut user, "Bắt đầu");
    user.presses(Slot::Bar, "Bắt đầu");
    whole(&mut user, "Bỏ vào thùng rác");
    user.waits(70);
    whole(&mut user, "Bỏ vào thùng rác");
    user.presses(Slot::Bar, "Tạm dừng");
    whole(&mut user, "Bỏ vào thùng rác");
}

/// The last moments are kept of a monitor or of a region, the way a recording is chosen.
#[gpui_kit::test]
fn choose_what_the_last_moments_are_kept_of(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-moments-place", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    let monitors = user.studio.read_with(user.cx, |studio, _| studio.system().screen.monitors());
    let size =
        |i: usize| format!("{}x{} at {}", monitors[i].area.width, monitors[i].area.height, monitors[i].area.left);
    let main = monitors.iter().position(|monitor| monitor.primary).unwrap();
    user.presses(Slot::Home, "Last moments");
    user.presses(Slot::Home, "keep-moments");
    user.got(&[&format!("keep 30 s of {}", size(main))]);
    let other = 1 - main;
    let name = user.studio.read_with(user.cx, |studio, _| studio.words().monitor_number(other + 1));
    user.presses(Slot::Home, &name);
    user.got(&[&format!("keep 30 s of {}", size(other))]);
    // it has only just begun, and says so
    let title = user.studio.read_with(user.cx, |studio, _| studio.kept());
    assert_eq!(title, Some(0));
    // giving the choice up changes nothing
    user.presses(Slot::Home, "Region");
    user.types(PICK, "escape");
    user.got_nothing_like("keep");
    user.presses(Slot::Home, "Region");
    assert!(!user.can_press(PICK, "Record"), "only a place is asked for");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.got(&["keep 30 s of 400x300"]);
    let settings = settings(&mut user);
    assert!(settings.replay_area.is_some() && settings.last_region.is_none());
    assert!(user.windows().contains("Home") && !user.windows().contains("Edit"));
}

/// The monitor that was chosen is unplugged later: the main one takes its place.
#[gpui_kit::test]
fn the_last_moments_of_a_monitor_that_is_gone(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-moments-gone", cx, nothing_wrong);
    let gone = Area { left: 9000, top: 0, width: 800, height: 600 };
    user.settings(|settings| settings.replay_area = Some(gone.into()));
    user.presses(Slot::Home, "Last moments");
    user.presses(Slot::Home, "keep-moments");
    let main = user.studio.read_with(user.cx, |studio, _| studio.system().screen.monitors()[0].area);
    user.got(&[&format!("keep 30 s of {}x{}", main.width, main.height)]);
}

/// The frame of a recording covers the whole screen. Whatever is pressed on it, the bar stays reachable, and Escape is heard.
#[gpui_kit::test]
fn there_is_always_a_way_out_of_the_frame(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-way-out", cx, nothing_wrong);
    for way in ["Cancel", "Escape"] {
        user.calls(Call::Deed(Deed::Video));
        user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
        user.sees(&["Bar", "Frame", "Home"]);
        // pulling the region lifts the frame over everything
        user.drags(Slot::Frame, (700.0, 350.0), (800.0, 350.0));
        user.machine.on_top.lock().unwrap().clear();
        user.waits(1);
        let bar = user.desk.read_with(user.cx, |desk, _| desk.windows[&Slot::Bar]);
        let number = isize::try_from(bar.window_id().as_u64() & 0xffff_ffff).unwrap();
        assert!(user.machine.on_top.lock().unwrap().contains(&number), "the bar comes over it again");
        if way == "Cancel" {
            user.presses(Slot::Bar, "Cancel");
        } else {
            user.calls(Call::Escape);
        }
        user.sees(&["Home"]);
    }
    // while a choice is asked for as well
    user.calls(Call::Deed(Deed::Picture));
    user.calls(Call::Escape);
    user.sees(&["Home"]);
    // a running recording is not ended by a key other programs use
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.calls(Call::Escape);
    assert!(user.can_press(Slot::Bar, "Stop"));
}

/// The picture of the screen lies exactly over the screen, so nothing seems to jump when a region is asked for.
#[gpui_kit::test]
fn the_screen_does_not_jump_when_a_region_is_asked_for(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-no-jump", cx, nothing_wrong);
    let whole = MONITOR.area;
    let stands = |user: &mut User<'_>, slot: Slot| {
        let window = user.desk.read_with(user.cx, |desk, _| desk.windows[&slot]);
        let number = isize::try_from(window.window_id().as_u64() & 0xffff_ffff).unwrap();
        user.machine.places().get(&number).copied()
    };
    user.calls(Call::Deed(Deed::Picture));
    assert_eq!(stands(&mut user, PICK), Some(whole));
    // a window that nobody shows is there and cannot be seen: the picture was taken, and nothing came of it
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert_eq!(stands(&mut user, Slot::Edit), Some(whole), "the picture that was just taken is seen");
    user.presses(Slot::Edit, "Save");
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert_eq!(stands(&mut user, Slot::Frame), Some(whole));
}

/// The picking screens are put in their place unseen, and the main window stays until they are there.
#[gpui_kit::test]
fn the_screen_does_not_flicker_when_a_region_is_asked_for(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-no-flicker", cx, nothing_wrong);
    let veiled = |user: &User<'_>| user.machine.veiled.lock().unwrap().clone();
    let leaving = |user: &mut User<'_>| user.desk.read_with(user.cx, |desk, _| desk.leaving.len());
    user.desk.update(user.cx, |desk, cx| desk.begin_from_home(Purpose::Video, cx));
    user.cx.run_until_parked();
    assert_eq!((veiled(&user).0.len(), leaving(&mut user)), (1, 1), "nothing has changed on the screen yet");
    user.settle();
    assert_eq!((veiled(&user).0.len(), leaving(&mut user)), (0, 0), "seen, also when no frame ever came");
    user.sees(&["Pick(1)"]);
    user.types(PICK, "escape");
    user.sees(&["Home"]);
    // given up before it was seen: the main window is there, and only once
    user.desk.update(user.cx, |desk, cx| desk.begin_from_home(Purpose::Video, cx));
    user.cx.run_until_parked();
    user.studio.update(user.cx, Studio::cancel_picking);
    user.settle();
    user.sees(&["Home"]);
    assert_eq!((user.cx.windows().len(), leaving(&mut user)), (1, 0));
    // the last one is told of from inside of its own frame, when nothing else can reach its window
    user.desk.update(user.cx, |desk, cx| desk.begin_from_home(Purpose::Video, cx));
    user.cx.run_until_parked();
    let (before, desk) = (veiled(&user), user.desk.clone());
    let window = desk.read_with(user.cx, |desk, _| desk.windows[&PICK]);
    let told = user.cx.update_window(window, |_, _, cx| desk.update(cx, |desk, cx| desk.is_drawn(PICK, cx)));
    told.unwrap();
    user.cx.run_until_parked();
    assert_eq!((veiled(&user).0.len(), leaving(&mut user)), (before.0.len() - 1, 0), "seen without a wait");
    user.types(PICK, "escape");
    // with the keys there is no main window to wait for
    let before = veiled(&user);
    user.calls(Call::Deed(Deed::Picture));
    let window = desk.read_with(user.cx, |desk, _| desk.windows[&PICK]);
    let number = isize::try_from(window.window_id().as_u64() & 0xffff_ffff).unwrap();
    let after = veiled(&user);
    assert_eq!((after.0.contains(&number), after.1), (false, before.1 + 1), "it was veiled, and is seen");
}

/// Only the person closes the main window: a picture leaves it where it is, and a video brings it back, each time at the place
/// that was chosen in it.
#[gpui_kit::test]
fn the_main_window_stays_with_the_place_that_was_chosen(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-home-stays", cx, nothing_wrong);
    let place = |user: &mut User<'_>| {
        let home = user.desk.read_with(user.cx, |desk, _| desk.home.as_ref().unwrap().upgrade().unwrap());
        home.read_with(user.cx, |home, _| home.stands_at())
    };
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "Take the picture");
    user.sees(&["Home", "Pick(1)"]);
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.sees(&["Edit", "Home"]);
    user.presses(Slot::Edit, "Copy");
    assert!(user.windows().contains("Home"));
    assert_eq!(place(&mut user), At::Picture);
    user.desk.update(user.cx, |desk, cx| desk.begin_from_home(Purpose::Video, cx));
    user.settle();
    assert!(!user.windows().contains("Home"), "it would stand in the way of what is recorded");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.waits(6);
    user.calls(Call::Deed(Deed::Video));
    user.sees(&["Done", "Home"]);
    assert_eq!(place(&mut user), At::Picture, "and not back at the first one");
}

/// A wait that belongs to a window that is gone does not uncover the one that came after it.
#[gpui_kit::test]
fn an_old_wait_leaves_a_new_window_alone(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-old-wait", cx, nothing_wrong);
    user.desk.update(user.cx, |desk, cx| desk.begin_from_home(Purpose::Picture, cx));
    user.cx.run_until_parked();
    let old = user.desk.read_with(user.cx, |desk, _| desk.veiled[&PICK].asked);
    user.studio.update(user.cx, Studio::cancel_picking);
    user.cx.run_until_parked();
    user.desk.update(user.cx, |desk, cx| desk.begin_from_home(Purpose::Picture, cx));
    user.cx.run_until_parked();
    user.desk.update(user.cx, |desk, cx| desk.is_late(PICK, old, cx));
    assert!(user.desk.read_with(user.cx, |desk, _| desk.veiled.contains_key(&PICK)), "it is not drawn yet");
    user.settle();
    assert!(user.desk.read_with(user.cx, |desk, _| desk.veiled.is_empty()), "and seen in the end");
    user.sees(&["Home", "Pick(1)"]);
}

// ---- choosing what is recorded ----

#[gpui_kit::test]
fn record_an_app_out_of_the_window_with_all_of_them(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-choose-app", cx, nothing_wrong);
    // the kind alone opens nothing: what is recorded with it may still be changed
    user.presses(Slot::Home, "App");
    user.sees(&["Home"]);
    user.presses(Slot::Home, "Start recording");
    user.sees(&["Choose"]);
    // nothing is chosen, so nothing can be recorded
    assert!(!user.can_press(Slot::Choose, "Start recording"));
    user.double_presses(Slot::Choose, "App");
    user.presses(Slot::Choose, "Hide the app");
    user.presses(Slot::Choose, "Start recording");
    user.got(&["app 7 part Area { left: 0, top: 0, width: 800, height: 420 } own sound true", "hide the app"]);
    user.sees(&["App", "Bar", "Frame"]);
    user.presses(Slot::App, "Show the app");
    user.got(&["show the app"]);
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Done", "Home"]);
}

#[gpui_kit::test]
fn record_only_a_part_of_an_app(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-choose-part", cx, nothing_wrong);
    user.presses(Slot::Home, "App");
    user.presses(Slot::Home, "Start recording");
    user.double_presses(Slot::Choose, "App");
    user.presses(Slot::Choose, "Only a part");
    user.presses(Slot::Choose, "Whole app");
    user.presses(Slot::Choose, "Only a part");
    user.presses(Slot::Choose, "Start recording");
    user.got(&["app 7 part Area { left: 200, top: 105, width: 400, height: 210 }", "record 400x210"]);
}

/// Other programs can take pictures of the app, only not while it records the screen itself.
#[gpui_kit::test]
fn the_windows_of_the_app_are_hidden_only_while_it_records(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-kept-out", cx, nothing_wrong);
    let hidden = |user: &User<'_>| user.machine.kept_out.load(Ordering::Relaxed);
    assert!(!hidden(&user), "in the main window");
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert!(!hidden(&user), "before the start");
    user.presses(Slot::Bar, "Start");
    assert!(hidden(&user), "while it records");
    user.presses(Slot::Bar, "Stop");
    assert!(!hidden(&user), "afterwards");
}

#[gpui_kit::test]
fn record_a_tab_of_a_browser(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-choose-tab", cx, nothing_wrong);
    user.presses(Slot::Home, "Tab");
    user.presses(Slot::Home, "Start recording");
    user.presses(Slot::Choose, "Chrome");
    user.presses(Slot::Choose, "Go to the browser");
    user.got(&["record a tab of Chrome"]);
    // it has no place on the screen: only the bar is there
    user.sees(&["Bar"]);
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Done", "Home"]);
}

#[gpui_kit::test]
fn choose_in_every_way_and_give_up(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-choose-all", cx, nothing_wrong);
    user.presses(Slot::Home, "App");
    user.presses(Slot::Home, "Start recording");
    user.double_presses(Slot::Choose, "App");
    user.presses(Slot::Choose, "All apps");
    user.presses(Slot::Choose, "Region");
    user.presses(Slot::Choose, "Pick it on the screen");
    user.sees(&["Pick(1)"]);
    user.types(PICK, "escape");
    user.sees(&["Home"]);
    user.presses(Slot::Home, "App");
    user.presses(Slot::Home, "Start recording");
    user.presses(Slot::Choose, "Screens");
    user.types(Slot::Choose, "escape");
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn record_an_app_that_is_pointed_at(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-point-app", cx, nothing_wrong);
    user.presses(Slot::Home, "App");
    user.presses(Slot::Home, "Start recording");
    user.presses(Slot::Choose, "Pick it on the screen");
    user.presses(PICK, "See them as previews");
    user.sees(&["Choose"]);
    user.presses(Slot::Choose, "Pick it on the screen");
    user.presses(PICK, "Only a part");
    user.sees(&["Choose"]);
    user.presses(Slot::Choose, "All apps");
    user.presses(Slot::Choose, "Pick it on the screen");
    user.presses(PICK, "Camera");
    user.presses(PICK, "Record this app");
    user.sees(&["Bar", "Face", "Frame"]);
}

#[gpui_kit::test]
fn record_something_else_after_all(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-other-kind", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Region");
    user.sees(&["Pick(1)"]);
    user.drags(PICK, (300.0, 200.0), (500.0, 400.0));
    user.presses(Slot::Bar, "Same as last time");
    user.presses(Slot::Bar, "The whole screen");
    // a whole screen has no size to be typed; the region of before is one press further
    user.presses(Slot::Bar, "Region");
    user.presses(PICK, "Same region as last time");
    user.presses(Slot::Bar, "Start");
    user.got(&["record 200x200"]);
}

#[gpui_kit::test]
fn change_what_is_seldom_changed_while_recording(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-bar-menu", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "More choices");
    user.presses(Slot::Bar, "60 fps");
    assert_eq!(settings(&mut user).fps, 60);
    user.presses(Slot::Bar, "More choices");
    user.presses(Slot::Bar, "Clicks");
    user.got(&["switch microphone"]);
    assert!(!settings(&mut user).clicks);
}

// ---- while it is recorded ----

#[gpui_kit::test]
fn draw_mark_and_make_the_bar_small_while_recording(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-live", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Mark this moment");
    user.got(&["mark"]);
    user.presses(Slot::Bar, "Draw on the screen");
    user.sees(&["Bar", "Frame", "Live", "LiveBar"]);
    user.machine.did();
    user.drags(Slot::Live, (400.0, 300.0), (600.0, 400.0));
    user.got(&["draw over"]);
    user.presses(Slot::LiveBar, "Clear all");
    user.got(&["draw nothing"]);
    user.presses(Slot::LiveBar, "Stand it upright");
    user.presses(Slot::LiveBar, "Set up this bar");
    user.presses(Slot::LiveBar, "Upright");
    user.presses(Slot::LiveBar, "Marks fade after 3 seconds");
    user.presses(Slot::LiveBar, "Set up this bar");
    user.drags(Slot::Live, (400.0, 300.0), (600.0, 400.0));
    user.got(&["draw over"]);
    user.waits(5);
    user.got(&["draw nothing"]);
    user.presses(Slot::Bar, "Draw on the screen");
    user.sees(&["Bar", "Frame"]);
    user.presses(Slot::Bar, "Make it small");
    assert!(!user.can_press(Slot::Bar, "Microphone"));
    user.presses(Slot::Bar, "Show everything");
    assert!(user.can_press(Slot::Bar, "Microphone"));
}

#[gpui_kit::test]
fn show_a_ring_around_the_pointer_while_recording(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-halo", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "More choices");
    user.presses(Slot::Bar, "Ring around the pointer");
    assert!(user.windows().contains("Halo"));
    user.presses(Slot::Bar, "Ring around the pointer");
    assert!(!user.windows().contains("Halo"));
}

#[gpui_kit::test]
fn begin_the_same_recording_again(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-again", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "More choices");
    user.presses(Slot::Bar, "USB headset");
    user.presses(Slot::Bar, "More choices");
    user.presses(Slot::Bar, "Start again");
    user.presses(Slot::Bar, "Keep recording");
    user.got_nothing_like("bin");
    user.presses(Slot::Bar, "More choices");
    user.presses(Slot::Bar, "Start again");
    user.presses(Slot::Bar, "Start again");
    user.got(&["finish", "bin"]);
    assert!(user.can_press(Slot::Bar, "Stop"));
}

#[gpui_kit::test]
fn throw_a_recording_away(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-throw", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Move to the bin");
    user.got_nothing_like("bin");
    user.presses(Slot::Bar, "Throw away");
    user.got(&["finish", "bin"]);
    assert_eq!(count(&mut user), 0);
    assert!(!user.windows().contains("Done"));
}

/// Who points at the card wants to do something with it, so it does not go away meanwhile.
#[gpui_kit::test]
fn a_card_waits_as_long_as_it_is_pointed_at(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-card-waits", cx, nothing_wrong);
    user.settings(|settings| settings.card_seconds = 6);
    user.has_a_picture();
    user.rests_on(Slot::Card, "Copy");
    user.waits(20);
    assert!(user.windows().contains("Card"), "it is pointed at");
    user.leaves(Slot::Card);
    user.waits(20);
    assert!(!user.windows().contains("Card"), "nobody wants it any more");
}

#[gpui_kit::test]
fn see_ones_own_face_while_recording(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-face", cx, nothing_wrong);
    user.settings(|settings| settings.webcam = true);
    user.records();
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.sees(&["Bar", "Face", "Frame"]);
    user.presses(Slot::Bar, "Start");
    user.got(&["show the face"]);
    // the tools below the face stay while the pointer goes over them
    user.enters(Slot::Face);
    user.rests_on(Slot::Face, "Turn the camera off");
    user.presses(Slot::Face, "Square");
    assert_eq!(settings(&mut user).face.look.shape, FaceShape::Square);
    assert!(user.can_press(Slot::Face, "Turn the camera off"));
    user.leaves(Slot::Face);
    assert!(!user.can_press(Slot::Face, "Turn the camera off"));
    user.presses(Slot::Bar, "Camera");
    user.sees(&["Bar", "Frame"]);
    user.got(&["no face"]);
}

#[gpui_kit::test]
fn record_with_another_microphone(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-microphone", cx, nothing_wrong);
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Camera and keys");
    user.presses(Slot::Home, "USB headset");
    user.records();
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.presses(Slot::Bar, "Start");
    user.got(&["with two"]);
}

// ---- the settings, what the boards added ----

#[gpui_kit::test]
fn give_the_keys_back_and_make_room(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-keys-room", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Shortcuts");
    user.presses(Slot::Home, "Ctrl + Shift + 1");
    user.types(Slot::Home, "delete");
    assert!(!user.can_press(Slot::Home, "Ctrl + Shift + 1"));
    user.presses(Slot::Home, "As at first");
    assert!(user.can_press(Slot::Home, "Ctrl + Shift + 1"));
    user.presses(Slot::Home, "Files");
    assert!(user.can_press(Slot::Home, "Change"));
    user.presses(Slot::Home, "Look at it");
    user.presses(Slot::Home, "Show");
    user.got(&["show pictures"]);
    // there is nothing old, so nothing of it can be thrown away
    assert!(!user.can_press(Slot::Home, "Delete"));
}

#[gpui_kit::test]
fn a_recording_that_was_cut_off_is_told_of(cx: &mut TestAppContext) {
    let places = crate::studio::tests::places("uc-rescued");
    std::fs::create_dir_all(&places.videos).unwrap();
    std::fs::write(places.videos.join(".unfinished 2026-12-26 09.05.00.mp4"), "whole").unwrap();
    let mut user = User::starts_in(places, cx, nothing_wrong);
    assert!(user.windows().contains("Replay"));
    user.presses(Slot::Replay, "Watch");
    user.sees(&["Done", "Home"]);
}

// ---- the camera ----

#[gpui_kit::test]
fn set_the_camera_up(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-camera", cx, nothing_wrong);
    user.presses(Slot::Home, "Set the camera up");
    user.sees(&["Camera", "Home"]);
    user.presses(Slot::Camera, "1920 × 1080");
    let mode = user.studio.read_with(user.cx, |studio, _| studio.tuning().mode);
    assert_eq!(mode.map(|mode| (mode.width, mode.fps)), Some((1920, 30)));
    // what the camera decides by itself is the first choice of both
    user.presses(Slot::Camera, "Automatic");
    user.presses(Slot::Camera, "Picture");
    user.presses(Slot::Camera, "60 Hz");
    user.presses(Slot::Camera, "Back to the defaults");
    user.presses(Slot::Camera, "Look");
    for shape in ["Round", "Wide", "Square"] {
        user.presses(Slot::Camera, shape);
    }
    user.presses(Slot::Camera, "shadow");
    let look = settings(&mut user).face.look;
    assert!(look.shape == FaceShape::Square && look.shadow);
    user.presses(Slot::Camera, "Place");
    user.presses(Slot::Camera, "Done");
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Camera and keys");
    user.presses(Slot::Home, "Set the camera up");
    assert!(user.windows().contains("Camera"));
}

// ---- editing a video ----

/// Records a video whose parts are edited first.
fn records_to_edit(user: &mut User<'_>) {
    user.presses(Slot::Home, "edit-first");
    user.records();
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Editor", "Home"]);
}

/// The export begins with the rate of the recording; 24, 30 and 60 can be chosen, and a GIF has a rate of its own.
#[gpui_kit::test]
fn a_video_is_exported_at_the_rate_that_was_chosen(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-rate", cx, nothing_wrong);
    user.settings(|settings| settings.fps = 60);
    records_to_edit(&mut user);
    for (rate, exported) in [(None, "60 fps"), (Some("24"), "24 fps"), (Some("30"), "30 fps")] {
        user.presses(Slot::Editor, "Export");
        if let Some(rate) = rate {
            user.presses(Slot::Editor, rate);
        }
        user.machine.did();
        user.presses(Slot::Editor, "Export the video");
        user.waits(2);
        user.got(&[exported]);
        user.presses(Slot::Editor, "Back to editing");
    }
    user.presses(Slot::Editor, "Export");
    assert!(user.can_press(Slot::Editor, "60"));
    user.presses(Slot::Editor, "GIF");
    assert!(user.finds(Slot::Editor, "60").is_none(), "a GIF never has 60");
}

#[gpui_kit::test]
fn cut_zoom_and_export_a_recording(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-editor", cx, nothing_wrong);
    records_to_edit(&mut user);
    // ten pictures at a time
    user.types(Slot::Editor, "shift-right shift-right shift-right");
    user.presses(Slot::Editor, "Split");
    assert!(user.can_press(Slot::Editor, "Part 2"));
    user.presses(Slot::Editor, "2×");
    user.presses(Slot::Editor, "Zoom");
    user.presses(Slot::Editor, "3×");
    user.presses(Slot::Editor, "Remove this zoom");
    user.presses(Slot::Editor, "Undo");
    user.presses(Slot::Editor, "Mark");
    assert!(user.can_press(Slot::Editor, "Mark 1"));
    user.machine.did();
    user.presses(Slot::Editor, "Export");
    assert!(!user.can_press(Slot::Editor, "720p"), "it was recorded with 400 lines");
    user.presses(Slot::Editor, "Export the video");
    user.waits(2);
    user.got(&["export 2 clips at 400p"]);
    user.presses(Slot::Editor, "Watch");
    user.sees(&["Done", "Editor", "Home"]);
    user.presses(Slot::Editor, "window-close");
    // it stands in the library, to go on with it another day
    user.calls(Call::Open);
    user.presses(Slot::Home, "Library");
    user.presses(Slot::Home, "Videos");
    let name = user.studio.read_with(user.cx, |studio, _| {
        studio.entries().iter().find(|entry| entry.kind == Kind::Project).unwrap().name.clone()
    });
    user.presses(Slot::Home, &name);
    user.types(Slot::Home, "enter");
    assert!(user.can_press(Slot::Editor, "Part 2"), "what was done is still there");
}

/// A video that was finished long ago, or made by another program.
#[gpui_kit::test]
fn edit_any_video_and_go_on_with_it_later(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-any-video", cx, nothing_wrong);
    let edits = |user: &mut User<'_>| {
        user.studio.update(user.cx, |studio, cx| studio.edit_video("elsewhere/lesson.mp4".into(), cx));
        user.settle();
    };
    edits(&mut user);
    user.sees(&["Editor", "Home"]);
    user.types(Slot::Editor, "shift-right shift-right shift-right");
    user.presses(Slot::Editor, "Split");
    user.waits(2);
    user.presses(Slot::Editor, "window-close");
    edits(&mut user);
    assert!(user.can_press(Slot::Editor, "Part 2"), "the same video is not begun anew");
}

#[gpui_kit::test]
fn crop_the_video_and_change_ones_mind(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-editor-crop", cx, nothing_wrong);
    records_to_edit(&mut user);
    user.presses(Slot::Editor, "Crop");
    user.presses(Slot::Editor, "1:1");
    user.presses(Slot::Editor, "Crop");
    user.presses(Slot::Editor, "Crop");
    user.presses(Slot::Editor, "Whole picture");
    // a part is drawn right on the picture
    let (left, right) = (user.finds(Slot::Editor, "Free").unwrap(), user.finds(Slot::Editor, "Whole picture").unwrap());
    let middle = gpui_kit::point((left.left() + right.right()) / 2.0, (left.bottom() + right.top()) / 2.0);
    let way = gpui_kit::point(gpui_kit::px(60.0), gpui_kit::px(40.0));
    let whole = user.cropped();
    user.drags_between(Slot::Editor, middle - way, middle + way);
    let part = user.cropped();
    assert!(part.width() < whole.width() / 2.0 && part.height() < whole.height() / 2.0, "{part:?} of {whole:?}");
    user.presses(Slot::Editor, "Whole picture");
    user.presses(Slot::Editor, "Cancel");
    user.machine.did();
    user.presses(Slot::Editor, "Play");
    user.got(&["play from 0 s"]);
    user.waits(1);
    user.presses(Slot::Editor, "Pause");
    user.presses(Slot::Editor, "Sound");
    user.presses(Slot::Editor, "Mouse and keys");
    user.presses(Slot::Editor, "Keycaps");
}

// ---- drawing and joining in a window ----

#[gpui_kit::test]
fn join_pictures_in_every_way(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-join", cx, nothing_wrong);
    user.presses(Slot::Home, "Edit a picture");
    user.presses(Slot::Home, "New sheet");
    user.sees(&["Drawing(1)", "Home"]);
    for _ in 0..2 {
        user.presses(Slot::Drawing(1), "Add a picture");
        user.cx.simulate_path_prompt_response(|_| Some(vec!["one.png".into()]));
        user.settle();
    }
    for way in ["Stacked", "Rows and columns", "In steps, one over the other", "Side by side"] {
        user.presses(Slot::Drawing(1), way);
    }
    user.presses(Slot::Drawing(1), "Dark");
    user.presses(Slot::Drawing(1), "Layers");
    assert!(user.can_press(Slot::Drawing(1), "Picture 2"));
    // nothing in the panel moves when a picture is chosen
    let ways = ["Side by side", "Stacked", "Rows and columns", "In steps, one over the other"];
    user.presses(Slot::Drawing(1), "Sheet");
    user.types(Slot::Drawing(1), "escape");
    let before = ways.map(|way| user.finds(Slot::Drawing(1), way));
    user.presses(Slot::Drawing(1), "Layers");
    user.presses(Slot::Drawing(1), "Picture 1");
    user.presses(Slot::Drawing(1), "Sheet");
    assert_eq!(ways.map(|way| user.finds(Slot::Drawing(1), way)), before);
    assert!(before.iter().all(Option::is_some));
    user.presses(Slot::Drawing(1), "Turn right");
    user.presses(Slot::Drawing(1), "Undo");
    user.machine.did();
    user.presses(Slot::Drawing(1), "Copy");
    user.got(&["copy picture"]);
    assert!(user.is_answered(Slot::Drawing(1)));
    user.lets_the_answer_go(Slot::Drawing(1));
    // one more is taken from the screen and comes to the same sheet
    user.presses(Slot::Drawing(1), "Take one more");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Drawing(1), "Layers");
    assert!(user.can_press(Slot::Drawing(1), "Picture 3"));
    // a picture that is arranged has no place of its own, until the person wants to give it one
    user.presses(Slot::Drawing(1), "Picture 1");
    user.presses(Slot::Drawing(1), "Everything about this mark");
    user.presses(Slot::Drawing(1), "Arrange freely");
    assert!(user.can_press(Slot::Drawing(1), "Everything about this mark"));
}

#[gpui_kit::test]
fn keep_a_picture_on_top_and_go_on_in_a_window(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-pin", cx, nothing_wrong);
    user.calls(Call::Deed(Deed::Picture));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Edit, "Keep on top");
    user.sees(&["Home", "Pinned(1)"]);
    user.presses(Slot::Pinned(1), "See through");
    user.presses(Slot::Pinned(1), "Copy");
    user.got(&["copy picture 400x300"]);
    user.waits(4);
    user.types(Slot::Pinned(1), "escape");
    user.sees(&["Home", "Pinned(1)"]);
    user.calls(Call::Deed(Deed::Picture));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Edit, "Open in the picture editor");
    user.presses(Slot::Drawing(2), "Fit");
    user.presses(Slot::Drawing(2), "Grid");
    user.presses(Slot::Drawing(2), "Rulers");
    user.presses(Slot::Drawing(2), "Off");
    user.presses(Slot::Drawing(2), "Lines");
    user.presses(Slot::Drawing(2), "Larger (Ctrl and wheel)");
    user.presses(Slot::Drawing(2), "Smaller (Ctrl and wheel)");
    user.presses(Slot::Drawing(2), "Arrange");
    assert!(user.can_press(Slot::Drawing(2), "Stacked"));
}

#[gpui_kit::test]
fn all_keys_are_seen_with_f1(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-f1", cx, nothing_wrong);
    user.types(Slot::Home, "f1");
    user.sees(&["Home", "Shortcuts"]);
    user.presses(Slot::Shortcuts, "Change the shortcuts");
    user.sees(&["Home"]);
    assert!(user.can_press(Slot::Home, "Pause, or go on"), "one without keys has its name to press");
}

/// The very first start looks at what a recording needs, and only that one does.
#[gpui_kit::test]
fn the_first_start(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-first", cx, nothing_wrong);
    user.desk.update(user.cx, |desk, cx| desk.close(Slot::Home, cx));
    user.desk.update(user.cx, Desk::open_first);
    user.settle();
    user.sees(&["Welcome"]);
    user.presses(Slot::Welcome, "All good");
    user.sees(&["Home"]);
    assert!(settings(&mut user).welcomed);
}

#[gpui_kit::test]
fn join_pictures_out_of_the_library(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-library-join", cx, nothing_wrong);
    for _ in 0..2 {
        user.has_a_picture();
        user.presses(Slot::Card, "Close the card");
        // two in one second would have the same name
        std::thread::sleep(Duration::from_secs(1));
    }
    user.presses(Slot::Home, "Library");
    user.presses(Slot::Home, "Pictures");
    user.types(Slot::Home, "ctrl-a");
    user.presses(Slot::Home, "Edit");
    user.sees(&["Drawing(1)", "Home"]);
    assert!(user.can_press(Slot::Drawing(1), "Side by side"));
}

// ---- what came with the new windows ----

/// Somebody who records the whole screen still snips a part of it with the same key as before.
#[gpui_kit::test]
fn a_picture_and_a_video_remember_their_own_source(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-two-sources", cx, nothing_wrong);
    user.studio.update(user.cx, |studio, cx| studio.set_source(Purpose::Video, Source::Monitor, cx));
    user.studio.update(user.cx, |studio, cx| studio.begin(Purpose::Picture, cx));
    user.settle();
    let picking = user.studio.read_with(user.cx, |studio, _| (studio.is_picking(), studio.source_of(Purpose::Picture)));
    assert_eq!(picking, (true, Source::Region));
}

/// The sheet with the keys is found without knowing its key.
#[gpui_kit::test]
fn the_sheet_of_keys_is_found_at_home(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-find-keys", cx, nothing_wrong);
    user.presses(Slot::Home, "Shortcuts");
    user.settle();
    user.sees(&["Home", "Shortcuts"]);
}

/// The moments that were marked while a quick video was recorded are in the editor as well, also after the app was closed.
#[gpui_kit::test]
fn the_marks_of_a_quick_video_come_along(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-marks-along", cx, |machine, _| machine.seconds.store(60, Ordering::Relaxed));
    user.records();
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    let video = user.studio.read_with(user.cx, |studio, _| studio.entries()[0].path.clone());
    let marks = vec![Duration::from_secs(10), Duration::from_secs(40)];
    user.studio.update(user.cx, |studio, cx| studio.was_marked(&video, marks, cx));
    user.settle();
    user.presses(Slot::Done, "Edit");
    user.settle();
    assert!(user.can_press(Slot::Editor, "Mark 1") && user.can_press(Slot::Editor, "Mark 2"));
}

/// What is added to a video takes its place on the timeline, and the tools stay under the hand.
#[gpui_kit::test]
fn the_tools_of_a_video_stand_still(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-still-tools", cx, nothing_wrong);
    records_to_edit(&mut user);
    let before = user.finds(Slot::Editor, "Split").unwrap();
    for tool in ["Zoom", "Hide", "Text"] {
        user.presses(Slot::Editor, tool);
        assert_eq!(user.finds(Slot::Editor, "Split").unwrap(), before, "after {tool}");
    }
}
/// The keys stand in the middle of the region, also after its edge was pulled.
#[gpui_kit::test]
fn the_pressed_keys_follow_the_region(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-keys-follow", cx, nothing_wrong);
    user.records();
    user.settings(|settings| settings.keys = true);
    user.drags(PICK, (200.0, 100.0), (1200.0, 700.0));
    let middle = |user: &mut User<'_>| {
        let keys = user.desk.read_with(user.cx, |desk, _| desk.windows[&Slot::Keys]);
        let number = isize::try_from(keys.window_id().as_u64() & 0xffff_ffff).unwrap();
        let area = user.machine.places()[&number];
        area.left + area.width.cast_signed() / 2
    };
    user.settle();
    let before = middle(&mut user);
    // nothing is drawn here but what asks for it, as on a real desktop
    let frame = user.desk.read_with(user.cx, |desk, _| desk.windows[&Slot::Frame]);
    let view = crate::screens::place::View::of_monitor(&MONITOR, (0, 0));
    let (from, to) = (view.to_window((1200.0, 400.0)), view.to_window((800.0, 400.0)));
    let (left, none) = (gpui_kit::MouseButton::Left, Modifiers::default());
    let mut window = gpui_kit::VisualTestContext::from_window(frame, user.cx);
    window.simulate_mouse_down(from, left, none);
    window.simulate_mouse_move(to, left, none);
    window.simulate_mouse_up(to, left, none);
    user.cx.run_until_parked();
    let after = middle(&mut user);
    assert!((before - after - 200).abs() <= 1, "from {before} to {after}");
}

/// The keys are pulled to another place while a region is recorded, and the video gets them there.
#[gpui_kit::test]
fn pull_the_pressed_keys_somewhere_else_while_recording(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-keys-pull", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (200.0, 100.0), (1200.0, 700.0));
    user.settings(|settings| settings.keys = true);
    user.settle();
    // before it starts the frame of the region covers the screen, and it comes to the front with every press
    let keys = user.desk.read_with(user.cx, |desk, _| desk.windows[&Slot::Keys]);
    let number = isize::try_from(keys.window_id().as_u64() & 0xffff_ffff).unwrap();
    user.machine.on_top.lock().unwrap().clear();
    user.waits(1);
    assert!(user.machine.on_top.lock().unwrap().contains(&number), "the keys can be reached over the frame");
    user.presses(Slot::Bar, "Start");
    user.pulls(Slot::Keys, "the pressed keys", (700, 650), (-300, -400));
    let placed = settings(&mut user).keys_at.expect("they were pulled");
    assert!(placed.0 < 300 && placed.1 < 400, "they stand where they were let go: {placed:?}");
    // the tools stay while the pointer goes over them
    user.enters(Slot::Keys);
    user.rests_on(Slot::Keys, "Hide the keys");
    assert!(user.can_press(Slot::Keys, "Back to where they were"));
    user.presses(Slot::Keys, "Back to where they were");
    assert_eq!(settings(&mut user).keys_at, None);
    user.presses(Slot::Keys, "Hide the keys");
    user.settle();
    assert!(!user.windows().contains("Keys"), "they are out of sight");
    user.presses(Slot::Bar, "Stop");
}

/// The bar offers a tab too, and until one is chosen nothing is recorded and everything can be given up.
#[gpui_kit::test]
fn go_from_picking_to_a_tab_and_give_it_up(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-tab-bar", cx, |machine, _| machine.health.lock().unwrap().choosing = true);
    user.records();
    user.presses(PICK, "Browser tab");
    user.sees(&["Choose"]);
    user.presses(Slot::Choose, "Chrome");
    user.presses(Slot::Choose, "Go to the browser");
    user.waits(3);
    assert!(user.finds(Slot::Bar, "Stop").is_none(), "there is nothing to stop yet");
    user.presses(Slot::Bar, "Show the browser");
    user.presses(Slot::Bar, "Cancel");
    user.waits(2);
    assert!(!user.windows().contains("Bar"));
}

/// New takes a picture at once and the result comes as one more tab. Giving up leaves everything as it was.
#[gpui_kit::test]
fn take_new_pictures_from_the_editor(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-new-tab", cx, nothing_wrong);
    user.presses(Slot::Home, "Edit a picture");
    user.presses(Slot::Home, "New sheet");
    let veiled = |user: &User<'_>| user.machine.veiled.lock().unwrap().0.len();
    user.presses(Slot::Drawing(1), "New picture");
    user.sees(&["Drawing(1)", "Home", "Pick(1)"]);
    assert_eq!(veiled(&user), 1, "the editor is not in the way");
    assert_eq!(user.machine.veiled_in_shot.load(Ordering::Relaxed), 1, "and was gone before the picture was taken");
    user.types(PICK, "escape");
    user.sees(&["Drawing(1)", "Home"]);
    assert_eq!(veiled(&user), 0, "and is there again");
    user.types(Slot::Drawing(1), "ctrl-n");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    // the sheet was never used, so the picture takes its tab
    user.sees(&["Drawing(2)", "Home"]);
    user.types(Slot::Drawing(2), "ctrl-n");
    user.drags(PICK, (300.0, 200.0), (600.0, 400.0));
    user.sees(&["Drawing(2)", "Drawing(3)", "Home"]);
    user.presses(Slot::Drawing(3), "Other ways to start");
    user.presses(Slot::Drawing(3), "Screen");
    user.sees(&["Drawing(2)", "Drawing(3)", "Drawing(4)", "Home"]);
    user.types(Slot::Drawing(4), "ctrl-shift-n");
    user.sees(&["Drawing(2)", "Drawing(3)", "Drawing(4)", "Drawing(5)", "Home"]);
    user.types(Slot::Drawing(5), "ctrl-w");
    user.sees(&["Drawing(2)", "Drawing(3)", "Drawing(4)", "Home"]);
    // one that is not saved asks, and only it goes
    user.types(Slot::Drawing(3), "ctrl-w");
    user.presses(Slot::Drawing(3), "Do not save");
    user.sees(&["Drawing(2)", "Drawing(4)", "Home"]);
    let before = count(&mut user);
    for no in ["Cancel", "escape"] {
        user.presses(Slot::Drawing(2), "window-close");
        if no == "escape" {
            user.types(Slot::Drawing(2), no);
        } else {
            user.presses(Slot::Drawing(2), no);
        }
        assert!(!user.can_press(Slot::Drawing(2), "Save all"), "{no} takes it back");
        user.sees(&["Drawing(2)", "Drawing(4)", "Home"]);
    }
    user.presses(Slot::Drawing(2), "window-close");
    user.presses(Slot::Drawing(2), "Save all");
    user.waits(1);
    user.sees(&["Home"]);
    assert_eq!(count(&mut user), before + 2, "both are there as pictures");
}

/// A picture that was just taken is in no file, so its tab does not go without a word, although nothing was drawn on it.
#[gpui_kit::test]
fn a_picture_that_was_just_taken_is_not_lost_in_the_editor(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-just-taken", cx, nothing_wrong);
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "Take the picture");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Edit, "Open in the picture editor");
    user.types(Slot::Drawing(1), "ctrl-w");
    assert!(user.can_press(Slot::Drawing(1), "Do not save"), "it asks first");
    user.types(Slot::Drawing(1), "escape");
    // a number is typed at the side, and that side is closed
    user.types(Slot::Drawing(1), "r");
    user.drags(Slot::Drawing(1), (500.0, 350.0), (700.0, 450.0));
    user.presses(Slot::Drawing(1), "Everything about this mark");
    user.presses(Slot::Drawing(1), "from-left-input");
    user.presses(Slot::Drawing(1), "Everything about this mark");
    user.types(Slot::Drawing(1), "ctrl-w");
    assert!(user.can_press(Slot::Drawing(1), "Do not save"), "the shortcuts still work");
}

/// Pictures and videos stand side by side, and a video that is made goes on whatever is looked at.
#[gpui_kit::test]
fn a_picture_and_a_video_are_open_at_the_same_time(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-two-kinds", cx, nothing_wrong);
    records_to_edit(&mut user);
    user.presses(Slot::Home, "Edit a picture");
    user.presses(Slot::Home, "New sheet");
    user.sees(&["Drawing(1)", "Editor", "Home"]);
    // New makes the kind that is looked at
    user.presses(Slot::Editor, "New video");
    user.sees(&["Drawing(1)", "Editor", "Pick(1)"]);
    user.types(PICK, "escape");
    user.sees(&["Drawing(1)", "Editor", "Home"]);
    user.presses(Slot::Drawing(1), "window-close");
    user.sees(&["Home"]);
}

/// The wrong part was chosen: one press gives it up and shows the choice again, of the same kind, and nothing is kept.
#[gpui_kit::test]
fn take_the_picture_again_when_it_was_the_wrong_part(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-again", cx, nothing_wrong);
    let count = |user: &mut User<'_>| user.studio.read_with(user.cx, |studio, _| studio.entries().len());
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Edit, "Take again");
    user.sees(&["Home", "Pick(1)"]);
    assert_eq!(count(&mut user), 0, "nobody saved it");
    // the only monitor is taken without a choice the first time, but not when that was wrong
    user.types(PICK, "escape");
    user.studio.update(user.cx, |studio, cx| studio.set_source(Purpose::Picture, Source::Monitor, cx));
    user.calls(Call::Deed(Deed::Picture));
    user.presses(Slot::Edit, "Take again");
    user.sees(&["Home", "Pick(1)"]);
    let source = user.studio.read_with(user.cx, |studio, _| studio.source_of(Purpose::Picture));
    assert_eq!((source, count(&mut user)), (Source::Monitor, 0));
}

/// The part that was taken is put right as in every other tool: a drag beside it takes another one, and the arrows move it.
#[gpui_kit::test]
fn the_part_that_was_taken_is_put_right(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-right-part", cx, nothing_wrong);
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    let frame = |user: &mut User<'_>| {
        let screen = user.desk.read_with(user.cx, |desk, _| desk.edit.as_ref().and_then(WeakEntity::upgrade).unwrap());
        screen.read_with(user.cx, |screen, _| screen.drawn().frame())
    };
    let first = frame(&mut user);
    user.types(Slot::Edit, "right");
    assert_eq!(frame(&mut user), first + kurbo::Vec2::new(1.0, 0.0));
    user.types(Slot::Edit, "shift-down");
    assert!((frame(&mut user).height() - first.height() - 1.0).abs() < 1e-9);
    user.drags(Slot::Edit, (50.0, 40.0), (250.0, 140.0));
    let other = frame(&mut user);
    assert!(other.x1 < first.x0 && other.width() > 100.0, "{other:?}");
}

/// Files are chosen as in every folder: a press takes one, Ctrl adds one, Shift takes a row, and the arrows go on.
#[gpui_kit::test]
fn files_are_chosen_as_in_a_folder(cx: &mut TestAppContext) {
    let places = crate::studio::tests::places("uc-folder-ways");
    std::fs::create_dir_all(&places.pictures).unwrap();
    for name in ["one", "two", "three"] {
        std::fs::write(places.pictures.join(format!("{name}.png")), "x").unwrap();
    }
    let mut user = User::starts_in(places, cx, nothing_wrong);
    user.presses(Slot::Home, "Library");
    let chosen = |user: &mut User<'_>| {
        let home = user.desk.read_with(user.cx, |desk, _| desk.home.as_ref().and_then(WeakEntity::upgrade).unwrap());
        home.read_with(user.cx, HomeScreen::chosen_names)
    };
    user.presses(Slot::Home, "one");
    user.presses(Slot::Home, "two");
    assert_eq!(chosen(&mut user), ["two"]);
    user.presses(Slot::Home, "two");
    assert_eq!(chosen(&mut user), ["two"], "a second press does not let go of it");
    user.presses_with(Slot::Home, "one", Modifiers::control());
    assert_eq!(chosen(&mut user).len(), 2);
    user.types(Slot::Home, "home");
    let first = chosen(&mut user);
    user.types(Slot::Home, "right");
    let second = chosen(&mut user);
    assert!(first.len() == 1 && second.len() == 1 && first != second);
    user.types(Slot::Home, "home");
    let last = ["one", "two", "three"].into_iter().find(|name| ![&first[0], &second[0]].contains(&&(*name).to_owned()));
    user.presses_with(Slot::Home, last.unwrap(), Modifiers::shift());
    assert_eq!(chosen(&mut user).len(), 3);
    // what went to the bin comes back with the usual keys
    user.types(Slot::Home, "home");
    user.types(Slot::Home, "delete");
    let count = |user: &mut User<'_>| user.studio.read_with(user.cx, |studio, _| studio.entries().len());
    assert_eq!(count(&mut user), 2);
    user.types(Slot::Home, "ctrl-z");
    assert_eq!(count(&mut user), 3);
    // Escape gives the search up
    user.types(Slot::Home, "ctrl-f");
    user.writes(Slot::Home, "two");
    assert!(!user.can_press(Slot::Home, "one"));
    user.types(Slot::Home, "escape");
    assert!(user.can_press(Slot::Home, "one"));
    user.types(Slot::Home, "enter");
    user.types(Slot::Home, "ctrl-a");
    assert_eq!(chosen(&mut user).len(), 3);
    // Enter answers the question, and does not press the file behind it
    user.types(Slot::Home, "delete");
    user.types(Slot::Home, "enter");
    let left = user.studio.read_with(user.cx, |studio, _| studio.entries().len());
    assert_eq!((left, chosen(&mut user).len()), (0, 0));
}

/// A picture that is pressed twice in its folder is opened by the app that runs, and no main window comes with it.
#[gpui_kit::test]
fn a_file_of_the_system_is_opened(cx: &mut TestAppContext) {
    let places = crate::studio::tests::places("uc-handed");
    std::fs::create_dir_all(&places.pictures).unwrap();
    let (file, handed) = (places.pictures.join("bug.png"), places.handed.clone());
    std::fs::write(&file, "x").unwrap();
    let mut user = User::starts_in(places, cx, nothing_wrong);
    user.settings(|settings| settings.knows_tray = true);
    user.presses(Slot::Home, "window-close");
    std::fs::write(&handed, format!("{}\n", file.display())).unwrap();
    user.calls(Call::Open);
    user.settle();
    user.sees(&["Drawing(1)"]);
    user.calls(Call::Open);
    assert!(user.windows().contains("Home"), "the next call is only for the window");
}

/// The main window comes back with a key, without the icon in the tray.
#[gpui_kit::test]
fn the_main_window_comes_back_with_a_key(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-open-key", cx, nothing_wrong);
    user.presses(Slot::Home, "window-close");
    user.settle();
    assert!(!user.windows().contains("Home"));
    user.calls(Call::Deed(Deed::Open));
    user.sees(&["Home"]);
}

/// The hotkey for the steps shows their window: nobody would know that they are recorded, or could stop them.
#[gpui_kit::test]
fn steps_begun_with_a_key_are_seen(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-steps-key", cx, nothing_wrong);
    user.calls(Call::Deed(Deed::Steps));
    user.sees(&["Home", "Steps"]);
    assert!(user.studio.read_with(user.cx, |studio, _| studio.records_steps()));
    user.machine.elsewhere(Action::Typing);
    user.machine.elsewhere(Action::Shortcut("Ctrl + Shift + 1".into()));
    user.settle();
    user.calls(Call::Deed(Deed::Steps));
    user.sees(&["Home", "Steps"]);
    let (records, count) =
        user.studio.read_with(user.cx, |studio, _| (studio.records_steps(), studio.steps().all().len()));
    assert_eq!((records, count), (false, 1), "they are still there");
}

/// What was just drawn is still chosen, and the whole picture is copied all the same.
#[gpui_kit::test]
fn the_picture_is_copied_right_after_a_mark(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-copy-marked", cx, nothing_wrong);
    for key in ["ctrl-c", "enter"] {
        user.takes_a_picture();
        user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
        user.types(Slot::Edit, "r");
        user.drags(Slot::Edit, (350.0, 250.0), (450.0, 350.0));
        user.machine.did();
        user.types(Slot::Edit, key);
        user.waits(1);
        let done = user.machine.did();
        assert!(done.iter().any(|done| done.starts_with("copy")), "{key}: {done:?}");
        assert!(!user.windows().contains("Edit"));
    }
}

/// A finished video has the keys of every player.
#[gpui_kit::test]
fn a_finished_video_is_played_with_keys(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-done-keys", cx, |machine, _| machine.seconds.store(60, Ordering::Relaxed));
    user.records();
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.settle();
    user.types(Slot::Done, "right");
    assert!(user.can_press(Slot::Done, "Play"));
    user.types(Slot::Done, "space");
    assert!(user.can_press(Slot::Done, "Pause"));
    user.types(Slot::Done, "space");
    user.machine.did();
    user.types(Slot::Done, "ctrl-c");
    user.waits(1);
    let done = user.machine.did();
    assert!(done.iter().any(|done| done.starts_with("copy")), "{done:?}");
}

/// The hotkey takes the next picture. One that was drawn on waits in the library with its marks until it is saved.
#[gpui_kit::test]
fn the_next_picture_does_not_lose_what_was_drawn(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-next", cx, nothing_wrong);
    let entries = |user: &mut User<'_>| {
        user.studio.read_with(user.cx, |studio, _| studio.entries().iter().map(|e| e.path.clone()).collect::<Vec<_>>())
    };
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "Take the picture");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.calls(Call::Deed(Deed::Picture));
    user.sees(&["Home", "Pick(1)"]);
    assert!(entries(&mut user).is_empty(), "nothing was drawn on it");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.types(Slot::Edit, "r");
    user.drags(Slot::Edit, (350.0, 250.0), (450.0, 350.0));
    user.calls(Call::Deed(Deed::Picture));
    user.sees(&["Home", "Pick(1)", "Say"]);
    let kept = entries(&mut user);
    assert!(kept.len() == 1 && arrodes_core::library::is_unsaved(&kept[0]), "{kept:?}");
    let pictures = user.studio.read_with(user.cx, |studio, _| studio.picture_folder().to_owned());
    assert!(!kept[0].starts_with(pictures), "it is no picture of the person yet");
    user.machine.did();
    user.studio.update(user.cx, |studio, cx| studio.drag_out(kept.clone(), None, cx));
    user.settle();
    let done = user.machine.did();
    assert!(done.iter().any(|done| done.starts_with("drag png")), "it goes out as a picture: {done:?}");
    user.types(PICK, "escape");
    user.waits(6);
    // it is opened again, and saving it makes a picture of it
    user.studio.update(user.cx, |studio, cx| studio.open_picture(kept[0].clone(), cx));
    user.settle();
    user.presses(Slot::Drawing(1), "Save");
    user.waits(1);
    let after = entries(&mut user);
    assert!(!after.contains(&kept[0]), "{after:?}");
    assert_eq!(after.iter().filter(|path| !arrodes_core::library::is_unsaved(path)).count(), 1, "{after:?}");
}

/// The bar above has one row for every tool, also in the narrowest window, and does not grow when a mark is chosen: the picture
/// would jump under the mouse.
#[gpui_kit::test]
fn the_picture_stands_still_whatever_is_in_hand(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-steady", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    let path = user.studio.read_with(user.cx, |studio, _| studio.entries()[0].path.clone());
    user.presses(Slot::Home, "Edit a picture");
    user.presses(Slot::Home, "Open a picture");
    user.cx.simulate_path_prompt_response(move |_| Some(vec![path]));
    user.settle();
    let drawing = Slot::Drawing(1);
    let room = |user: &mut User<'_>| {
        user.settle();
        let screen = user.desk.read_with(user.cx, |desk, cx| desk.drawing(1, cx).unwrap().1);
        screen.read_with(user.cx, |screen, _| screen.room)
    };
    for narrow in [false, true] {
        if narrow {
            let window = user.desk.read_with(user.cx, |desk, _| desk.windows[&Slot::Files]);
            let least = user.cx.update(|cx| {
                let part = &Look::of(cx).part;
                size(part.window_page_width, part.window_page_height)
            });
            user.cx.simulate_window_resize(window, least);
        }
        user.types(drawing, "v");
        let before = room(&mut user);
        for letter in ["h", "r", "a", "p", "t", "n", "b", "s", "f", "i"] {
            user.types(drawing, letter);
            assert_eq!(room(&mut user), before, "{letter} in hand, narrow: {narrow}");
        }
        // every tool can be reached, those that have no place of their own through the menu
        if narrow {
            for (menu, tool) in [("More tools", "Highlighter"), ("More tools", "Crop"), ("Choose and move", "Text")] {
                user.presses(drawing, menu);
                user.presses(drawing, tool);
                assert_eq!(room(&mut user), before, "{tool} was taken");
            }
        } else {
            user.presses(drawing, "Highlighter");
        }
        let (middle, way) = (before.center(), before.size.width / 16.0);
        for letter in ["r", "a", "n"] {
            user.types(drawing, letter);
            user.drags_between(drawing, middle - gpui_kit::point(way, way), middle + gpui_kit::point(way, way));
            if letter == "n" {
                // the next press puts the next number, so none of them is chosen by itself
                let there = middle - gpui_kit::point(way, way);
                user.types(drawing, "v");
                user.drags_between(drawing, there, there);
            }
            assert_eq!(room(&mut user), before, "a mark of {letter} is chosen, narrow: {narrow}");
            user.presses(drawing, "Everything about this mark");
            user.presses(drawing, "Everything about this mark");
            user.presses(drawing, "Remove");
            assert!(!user.can_press(drawing, "Remove"), "{letter} is gone, and the button keeps its place");
            assert_eq!(room(&mut user), before);
        }
    }
}

/// What was copied last is what is pasted, whether it was a mark here or a picture in another program.
#[gpui_kit::test]
fn what_was_copied_last_is_pasted(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-paste", cx, nothing_wrong);
    user.has_a_picture();
    let path = user.studio.read_with(user.cx, |studio, _| studio.entries()[0].path.clone());
    user.presses(Slot::Card, "Close the card");
    user.studio.update(user.cx, |studio, cx| studio.open_picture(path, cx));
    user.settle();
    let drawing = Slot::Drawing(1);
    let pictures = |user: &mut User<'_>| {
        let files = user.desk.read_with(user.cx, |desk, _| desk.files.as_ref().and_then(WeakEntity::upgrade)).unwrap();
        let screen = files.read_with(user.cx, |files, _| files.picture(1)).unwrap();
        screen.read_with(user.cx, |screen, _| screen.drawn().pictures())
    };
    let before = pictures(&mut user);
    user.types(drawing, "r");
    user.drags(drawing, (520.0, 360.0), (600.0, 420.0));
    user.types(drawing, "ctrl-c ctrl-v");
    assert_eq!(pictures(&mut user), before, "the mark was copied last");
    *user.machine.copied_elsewhere.lock().unwrap() = (1, Some(arrodes_core::bitmap::Bitmap::filled(40, 30, [255; 4])));
    user.types(drawing, "ctrl-v");
    assert!(pictures(&mut user) > before, "and now a picture elsewhere");
}

/// The sign in a new bubble is only an example: what is written takes its place, whatever tool is in hand.
#[gpui_kit::test]
fn a_bubble_is_written_in(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-bubble", cx, nothing_wrong);
    user.has_a_picture();
    let path = user.studio.read_with(user.cx, |studio, _| studio.entries()[0].path.clone());
    user.presses(Slot::Card, "Close the card");
    user.studio.update(user.cx, |studio, cx| studio.open_picture(path, cx));
    user.settle();
    let drawing = Slot::Drawing(1);
    let words = |user: &mut User<'_>| -> Vec<String> {
        let files = user.desk.read_with(user.cx, |desk, _| desk.files.as_ref().and_then(WeakEntity::upgrade)).unwrap();
        let screen = files.read_with(user.cx, |files, _| files.picture(1)).unwrap();
        screen.read_with(user.cx, |screen, _| {
            let bubble = |item: &arrodes_core::drawing::sheet::Item| match &item.mark.kind {
                arrodes_core::drawing::mark::Kind::Sign { sign, .. } => Some(sign.text()),
                _ => None,
            };
            screen.drawn().hand.sheet.items().iter().filter_map(bubble).collect()
        })
    };
    user.types(drawing, "n");
    user.presses(drawing, "Bubble");
    user.drags(drawing, (560.0, 400.0), (560.0, 400.0));
    assert_eq!(words(&mut user), ["!"]);
    user.double_clicks(drawing, (560.0, 400.0));
    user.writes(drawing, "ok");
    assert_eq!(words(&mut user), ["ok"]);
}

/// Cropping is a step like every other one, and the picture is as large as the crop said.
#[gpui_kit::test]
fn a_crop_is_undone(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-uncrop", cx, nothing_wrong);
    user.has_a_picture();
    let path = user.studio.read_with(user.cx, |studio, _| studio.entries()[0].path.clone());
    user.presses(Slot::Card, "Close the card");
    user.studio.update(user.cx, |studio, cx| studio.open_picture(path, cx));
    user.settle();
    let drawing = Slot::Drawing(1);
    user.types(drawing, "c");
    user.drags(drawing, (400.0, 300.0), (500.0, 380.0));
    user.types(drawing, "enter");
    user.types(drawing, "ctrl-z ctrl-w");
    user.sees(&["Drawing(1)", "Home"]);
    assert!(user.can_press(drawing, "Do not save"), "something was done, so it asks");
}

/// Looking around in a picture is no change of it, and one Escape too many closes nothing.
#[gpui_kit::test]
fn a_picture_that_is_only_looked_at_is_not_changed(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-looked-at", cx, nothing_wrong);
    user.has_a_picture();
    let path = user.studio.read_with(user.cx, |studio, _| studio.entries()[0].path.clone());
    user.presses(Slot::Card, "Close the card");
    user.studio.update(user.cx, |studio, cx| studio.open_picture(path, cx));
    user.settle();
    let drawing = Slot::Drawing(1);
    user.drags(drawing, (400.0, 300.0), (500.0, 380.0));
    user.types(drawing, "r");
    user.types(drawing, "escape escape escape");
    user.sees(&["Drawing(1)", "Home"]);
    user.types(drawing, "ctrl-w");
    user.sees(&["Home"]);
}

/// Another recording was begun and given up: the video that was being cut is still there, as it was.
#[gpui_kit::test]
fn what_was_being_cut_waits_for_another_recording(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-another", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.presses(Slot::Done, "GIF");
    user.machine.did();
    // the button that was pressed last does not take the space bar
    user.types(Slot::Done, "space");
    user.got(&["play from 0 s"]);
    user.types(Slot::Done, "space");
    user.presses(Slot::Done, "Record another");
    user.types(PICK, "escape");
    assert!(user.can_press(Slot::Done, "Copy the GIF"), "it is as it was left");
    user.presses(Slot::Done, "Record another");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    assert!(user.can_press(Slot::Done, "Copy the video"), "the new one is there");
}

/// Whoever wants GIFs gets one without another step, and keeps the video as well.
#[gpui_kit::test]
fn a_recording_becomes_a_gif_when_that_is_wanted(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-gif-wanted", cx, nothing_wrong);
    let change =
        |settings: &mut arrodes_core::settings::Settings| (settings.gif, settings.card_after_video) = (true, true);
    user.studio.update(user.cx, |studio, cx| studio.change_settings(change, cx));
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.settle();
    user.waits(1);
    user.machine.did();
    user.presses(Slot::Replay, "Copy");
    user.got(&["copy files gif"]);
}

/// Whatever is in hand, no button of the bar lies under another one, in any language and at the widths where it folds.
#[gpui_kit::test]
fn the_bar_has_room_for_whatever_is_in_hand(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-roomy", cx, nothing_wrong);
    user.has_a_picture();
    let path = user.studio.read_with(user.cx, |studio, _| studio.entries()[0].path.clone());
    user.presses(Slot::Card, "Close the card");
    user.studio.update(user.cx, |studio, cx| studio.open_picture(path, cx));
    user.settle();
    let drawing = Slot::Drawing(1);
    let window = user.desk.read_with(user.cx, |desk, _| desk.windows[&Slot::Files]);
    let least = user.cx.update(|cx| Look::of(cx).part.window_page_width * 0.8);
    let height = user.cx.update(|cx| Look::of(cx).part.window_page_height);
    for language in [arrodes_core::settings::Language::English, arrodes_core::settings::Language::Vietnamese] {
        user.studio.update(user.cx, |studio, cx| studio.change_settings(|settings| settings.language = language, cx));
        let remove = user.studio.read_with(user.cx, |studio, _| studio.words().remove());
        for letter in ["r", "a", "p", "t", "n", "b", "s"] {
            user.cx.simulate_window_resize(window, size(least, height));
            user.settle();
            user.types(drawing, letter);
            let middle = gpui_kit::point(least / 2.0, height / 2.0);
            let way = gpui_kit::point(least / 10.0, least / 10.0);
            user.drags_between(drawing, middle - way, middle + way);
            user.types(drawing, "escape");
            user.types(drawing, "v");
            user.drags_between(drawing, middle, middle);
            for step in 0..24u8 {
                let wide = least * (1.0 + f32::from(step) * 0.05);
                user.cx.simulate_window_resize(window, size(wide, height));
                user.settle();
                let Some(remove) = user.finds(drawing, remove) else { continue };
                for button in ["size-number-more", "size-number-usual"] {
                    if let Some(place) = user.finds(drawing, button) {
                        assert!(place.right() <= remove.left(), "{button} of {letter} at {wide}, {language:?}");
                    }
                }
            }
        }
    }
}

/// Everything about a mark opens beside the drawing or over it. The drawing is seen whole next to it, and nothing goes back and forth.
#[gpui_kit::test]
fn the_details_of_a_mark_leave_the_drawing_whole(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-details", cx, nothing_wrong);
    user.has_a_picture();
    let path = user.studio.read_with(user.cx, |studio, _| studio.entries()[0].path.clone());
    user.presses(Slot::Card, "Close the card");
    user.studio.update(user.cx, |studio, cx| studio.open_picture(path, cx));
    user.settle();
    let drawing = Slot::Drawing(1);
    let window = user.desk.read_with(user.cx, |desk, _| desk.windows[&Slot::Files]);
    let page = user.cx.update(|cx| size(Look::of(cx).part.window_page_width, Look::of(cx).part.window_page_height));
    let room = |user: &mut User<'_>| {
        user.cx.run_until_parked();
        let _ = user.cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx));
        let screen = user.desk.read_with(user.cx, |desk, cx| desk.drawing(1, cx).unwrap().1);
        screen.read_with(user.cx, |screen, _| screen.room)
    };
    user.types(drawing, "r");
    let middle = room(&mut user).center();
    let way = gpui_kit::point(page.width / 20.0, page.width / 20.0);
    user.drags_between(drawing, middle - way, middle + way);
    user.presses(drawing, "Everything about this mark");
    for step in 0..24u8 {
        let wide = page.width * f32::from(step).mul_add(0.05, 0.8);
        user.cx.simulate_window_resize(window, size(wide, page.height));
        user.settle();
        let now = room(&mut user);
        for _ in 0..3 {
            assert_eq!(room(&mut user), now, "it stands still at {wide}");
        }
        let field = user.finds(drawing, "from-left-input").expect("the details are there");
        let more = user.finds(drawing, "size-number-more").expect("the size is there");
        if wide >= page.width * 1.2 {
            assert!(now.right() <= field.left(), "the panel takes nothing of the drawing at {wide}");
        }
        assert!(more.right() <= now.right(), "the bar is seen whole at {wide}");
    }
}

/// A picture is opened, drawn on, and nothing of it is lost by accident.
#[gpui_kit::test]
fn open_draw_on_and_save_a_picture_as_a_file(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-files", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    let path = user.studio.read_with(user.cx, |studio, _| studio.entries()[0].path.clone());
    let before = count(&mut user);
    user.presses(Slot::Home, "Edit a picture");
    user.presses(Slot::Home, "Open a picture");
    let chosen = path.clone();
    user.cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    user.settle();
    user.types(Slot::Drawing(1), "r");
    user.drags(Slot::Drawing(1), (500.0, 350.0), (700.0, 450.0));
    // the picture it came from would be gone, so it is asked
    user.presses(Slot::Drawing(1), "Save");
    assert!(user.can_press(Slot::Drawing(1), "Write over"));
    user.presses(Slot::Drawing(1), "Save as");
    user.cx.simulate_new_path_selection(|folder| Some(folder.join("bug 42")));
    user.waits(1);
    assert_eq!(count(&mut user), before + 1, "a file of its own, beside the other one");
    assert!(path.with_file_name("bug 42.png").is_file(), "a picture anybody can open");
    // nothing is left to save, so it closes at once
    user.presses(Slot::Drawing(1), "window-close");
    user.sees(&["Home"]);
}

/// Save makes one picture of all that is on the sheet, under the name and in the folder the person gives, and writes to it again the
/// next time. The file with layers is something else, and only comes when it is asked for.
#[gpui_kit::test]
fn a_sheet_is_saved_as_a_picture(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-save-sheet", cx, nothing_wrong);
    let drawing = Slot::Drawing(1);
    let elsewhere = std::env::temp_dir().join(format!("arrodes-elsewhere-{}", std::process::id()));
    std::fs::create_dir_all(&elsewhere).unwrap();
    user.presses(Slot::Home, "Edit a picture");
    user.presses(Slot::Home, "New sheet");
    user.presses(drawing, "White");
    user.types(drawing, "r");
    user.drags(drawing, (300.0, 200.0), (400.0, 280.0));
    user.machine.did();
    user.presses(drawing, "Save");
    let wanted = elsewhere.join("report.png");
    let chosen = wanted.clone();
    user.cx.simulate_new_path_selection(move |_| Some(chosen));
    user.waits(1);
    user.got(&["save picture"]);
    assert!(wanted.is_file());
    user.types(drawing, "r");
    user.drags(drawing, (420.0, 200.0), (480.0, 280.0));
    user.presses(drawing, "Save");
    user.waits(1);
    user.got(&["save picture"]);
    assert!(!user.cx.did_prompt_for_new_path(), "it has a name by now");
    user.presses(drawing, "File");
    user.presses(drawing, "Save to edit later");
    let layered = elsewhere.join("report.arrodes");
    let chosen = layered.clone();
    user.cx.simulate_new_path_selection(move |_| Some(chosen));
    user.waits(1);
    assert!(layered.is_file());
    user.machine.did();
    user.types(drawing, "r");
    user.drags(drawing, (420.0, 300.0), (480.0, 380.0));
    user.presses(drawing, "Save");
    user.waits(1);
    user.got(&["save picture"]);
    std::fs::remove_dir_all(&elsewhere).unwrap();
}

/// The sheet is new, and closing it asks what is to become of what was drawn.
#[gpui_kit::test]
fn a_new_sheet_is_not_lost_by_closing_it(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-sheet-loss", cx, nothing_wrong);
    user.presses(Slot::Home, "Edit a picture");
    user.presses(Slot::Home, "New sheet");
    user.presses(Slot::Drawing(1), "White");
    user.types(Slot::Drawing(1), "r");
    user.drags(Slot::Drawing(1), (300.0, 200.0), (400.0, 280.0));
    user.presses(Slot::Drawing(1), "Everything about this mark");
    user.presses(Slot::Drawing(1), "dashed");
    user.presses(Slot::Drawing(1), "In front of the others");
    // a copy is no file, so closing it still asks
    user.presses(Slot::Drawing(1), "Copy");
    user.presses(Slot::Drawing(1), "window-close");
    user.presses(Slot::Drawing(1), "Cancel");
    user.sees(&["Drawing(1)", "Home"]);
    user.presses(Slot::Drawing(1), "File");
    user.presses(Slot::Drawing(1), "Clear everything");
    user.presses(Slot::Drawing(1), "Undo");
    user.presses(Slot::Drawing(1), "window-close");
    user.presses(Slot::Drawing(1), "Do not save");
    user.sees(&["Home"]);
}

/// Everything that is put on a video, and the way back to what holds for the whole of it.
#[gpui_kit::test]
fn put_a_text_a_hidden_place_and_a_ground_on_a_video(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-video-parts", cx, nothing_wrong);
    records_to_edit(&mut user);
    user.presses(Slot::Editor, "Text");
    user.presses(Slot::Editor, "Large");
    user.presses(Slot::Editor, "Back to the whole video");
    user.presses(Slot::Editor, "Hide");
    user.presses(Slot::Editor, "Black");
    user.presses(Slot::Editor, "Show it again");
    user.presses(Slot::Editor, "Background");
    user.presses(Slot::Editor, "Colour");
    user.presses(Slot::Editor, "None");
    user.presses(Slot::Editor, "To the end");
    user.presses(Slot::Editor, "To the start");
    user.presses(Slot::Editor, "Shorter stretch of time");
    user.presses(Slot::Editor, "Later");
    user.presses(Slot::Editor, "Earlier");
    user.presses(Slot::Editor, "Longer stretch of time");
    user.waits(2);
    let before = user.studio.read_with(user.cx, |studio, _| studio.entries().len());
    user.presses(Slot::Editor, "File");
    user.presses(Slot::Editor, "Save a copy");
    user.waits(1);
    let after = user.studio.read_with(user.cx, |studio, _| studio.entries().len());
    assert_eq!(after, before + 1);
}

/// Letters that are bold and slanted, and how pictures stand beside each other on a sheet.
#[gpui_kit::test]
fn set_the_letters_and_the_pictures_of_a_sheet(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-letters", cx, nothing_wrong);
    user.presses(Slot::Home, "Edit a picture");
    user.presses(Slot::Home, "New sheet");
    for _ in 0..2 {
        user.presses(Slot::Drawing(1), "Add a picture");
        user.cx.simulate_path_prompt_response(|_| Some(vec!["one.png".into()]));
        user.settle();
    }
    for choice in ["Same height", "Keep each", "Start", "End", "Middle"] {
        user.presses(Slot::Drawing(1), choice);
    }
    let drawing = Slot::Drawing(1);
    user.types(drawing, "t");
    user.drags(drawing, (560.0, 400.0), (560.0, 400.0));
    user.writes(drawing, "words");
    user.types(drawing, "escape");
    user.presses(drawing, "Everything about this mark");
    user.presses(drawing, "Bold");
    user.presses(drawing, "Italic");
    user.presses(drawing, "Bold");
}

/// The places of the main window from which something is opened or begun.
#[gpui_kit::test]
fn begin_everything_from_the_main_window(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-places", cx, |_, tray| tray.refused.borrow_mut().push(Deed::Video));
    user.presses(Slot::Home, "Other keys");
    assert!(user.can_press(Slot::Home, "General"));
    user.presses(Slot::Home, "Edit a video");
    user.presses(Slot::Home, "Record one");
    assert!(user.can_press(Slot::Home, "Start recording"));
    user.presses(Slot::Home, "Edit a video");
    user.presses(Slot::Home, "Open a video");
    user.cx.simulate_path_prompt_response(|_| Some(vec!["elsewhere/lesson.mp4".into()]));
    user.settle();
    user.sees(&["Editor", "Home"]);
}

// ---- nothing in the app is without a use case ----

/// Every button, switch and choice in the code of the screens is named somewhere above.
#[test]
fn every_control_is_pressed_by_some_use_case() {
    // the list of the person who presses anything is no use case
    let whole = include_str!("use_cases.rs");
    let (before, after) = whole.split_once("const EVERYTHING").unwrap();
    let cases = format!("{before}{}", after.split_once("];").unwrap().1);
    let words = crate::words::Words(arrodes_core::settings::Language::English);
    let mut missing = Vec::new();
    for (screen, code) in [
        ("home", include_str!("../home.rs")),
        ("pick", include_str!("../pick.rs")),
        ("choose", include_str!("../choose.rs")),
        ("draw", include_str!("../draw/bars.rs")),
        ("the file of a drawing", include_str!("../draw/file.rs")),
        ("everything about a mark", include_str!("../draw/details.rs")),
        ("panel", include_str!("../draw/panel.rs")),
        ("editor", include_str!("../editor.rs")),
        ("editor's panel", include_str!("../editor/side.rs")),
        ("editor's bars", include_str!("../editor/head.rs")),
        ("editor's export", include_str!("../editor/export.rs")),
        ("a file that is made", include_str!("../file_side.rs")),
        ("last moments", include_str!("../moments.rs")),
        ("keys", include_str!("../keys.rs")),
        ("camera", include_str!("../camera.rs")),
        ("card", include_str!("../card.rs")),
        ("bar", include_str!("../bar.rs")),
        ("done", include_str!("../done.rs")),
        ("steps", include_str!("../steps.rs")),
        ("library", include_str!("../library.rs")),
        ("preferences", include_str!("../preferences.rs")),
    ] {
        for (name, text) in words.all() {
            let control = ["Button::new(", "ToolButton::new(", "ActionTile::new(", "Segmented::new(", "Checkbox::new("]
                .iter()
                .flat_map(|control| code.split(control).skip(1))
                .any(|after| {
                    // what stands between its parentheses; a heading after it belongs to something else
                    let mut open = 1;
                    let end = after.find(|letter| {
                        open += i32::from(letter == '(') - i32::from(letter == ')');
                        open == 0
                    });
                    after[..end.unwrap_or(after.len())].contains(&format!("words.{name}()"))
                });
            if control && !cases.contains(&format!("\"{text}\"")) {
                missing.push(format!("{screen}: {text}"));
            }
        }
    }
    assert!(missing.is_empty(), "no use case presses {missing:#?}");
}

fn with_a_ring(machine: &crate::screens::machine::Machine, _: &crate::screens::machine::Tray) {
    machine.rings.store(true, Ordering::Relaxed);
}

/// Flicked, pressed, steered with the keys, and put away: the ring does what was meant, and the keys rest afterwards.
#[gpui_kit::test]
fn the_ring_is_called_and_used(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-ring", cx, with_a_ring);
    let now = Instant::now();
    let later = |millis: u64| now + arrodes_core::project::time(millis);
    // a flick upwards takes a picture, however far it goes, and no ring is left
    user.calls_the_ring((600, 400), now);
    user.sees(&["Home", "Ring(1)"]);
    user.machine.did();
    user.beckons(Beck::LetGo { at: (604, 20), since: later(60) });
    user.sees(&["Home", "Pick(1)"]);
    user.got(&["the ring rests"]);
    user.types(PICK, "escape");
    // pressed and let go at once it stays, and a number does the rest
    user.calls_the_ring((600, 400), now);
    user.beckons(Beck::LetGo { at: (601, 401), since: later(90) });
    user.sees(&["Home", "Ring(1)"]);
    user.beckons(Beck::Key(RingKey::Number(1)));
    user.sees(&["Home", "Pick(1)"]);
    user.types(PICK, "escape");
    // held and let go in the middle nothing comes of it
    user.calls_the_ring((600, 400), now);
    user.beckons(Beck::LetGo { at: (601, 401), since: later(900) });
    user.sees(&["Home"]);
    // round it with the arrows, and out with Escape
    user.calls_the_ring((600, 400), now);
    user.beckons(Beck::Key(RingKey::Forward));
    user.beckons(Beck::Key(RingKey::Forward));
    let pointed = user.desk.read_with(user.cx, |desk, cx| desk.ring.read(cx).shown.and_then(|shown| shown.pointed));
    assert_eq!(pointed, Some(1));
    user.beckons(Beck::Key(RingKey::Escape));
    user.sees(&["Home"]);
    // a press beside it puts it away as well
    user.calls_the_ring((600, 400), now);
    user.beckons(Beck::LetGo { at: (600, 400), since: later(50) });
    user.beckons(Beck::Pressed((100, 100)));
    user.sees(&["Home"]);
    let calls = user.studio.read_with(user.cx, |studio, _| studio.settings().ring.calls);
    assert_eq!(calls, 5, "it has told how it is used often enough");
}

/// Its first five calls tell how it is used, and while something is recorded it steers the recording.
#[gpui_kit::test]
fn the_ring_steers_a_recording(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-ring-live", cx, with_a_ring);
    let now = Instant::now();
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.calls_the_ring((600, 400), now);
    user.presses(Slot::Ring(1), "Mark this moment");
    user.sees(&["Bar", "Frame"]);
    assert_eq!(user.studio.read_with(user.cx, |studio, _| studio.marks()), 1);
    user.calls_the_ring((600, 400), now);
    user.beckons(Beck::Key(RingKey::Number(1)));
    user.sees(&["Done", "Home"]);
    // and what was recorded is recorded again, without choosing it anew
    let deeds = vec![RingDeed::Again, RingDeed::Library];
    user.studio.update(user.cx, |studio, cx| studio.change_settings(|settings| settings.ring.deeds = deeds, cx));
    user.calls_the_ring((600, 400), now);
    user.beckons(Beck::Key(RingKey::Number(1)));
    let area =
        user.studio.read_with(user.cx, |studio, _| studio.plan().map(|plan| (plan.area.width, plan.area.height)));
    assert_eq!(area, Some((400, 300)));
}

/// Another program has the keys: the settings say so, and nothing else goes wrong.
#[gpui_kit::test]
fn the_keys_of_the_ring_may_be_taken(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-ring-taken", cx, |machine, tray| {
        with_a_ring(machine, tray);
        machine.faults.ring_taken.store(true, Ordering::Relaxed);
    });
    user.waits(2);
    user.sees(&["Home", "Notice"]);
    assert!(user.studio.read_with(user.cx, |studio, _| studio.refused_hotkeys().contains(&Deed::Ring)));
    user.presses(Slot::Notice, "Other keys");
    assert!(user.can_press(Slot::Home, "Change"), "the page of the ring");
}

fn with_an_edge(machine: &crate::screens::machine::Machine, tray: &crate::screens::machine::Tray) {
    with_a_ring(machine, tray);
    machine.edges.store(true, Ordering::Relaxed);
}

/// The line on the edge opens half of the ring, goes for an hour or for good, and comes back.
#[gpui_kit::test]
fn the_line_on_the_edge_is_used(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-edge", cx, with_an_edge);
    user.waits(3);
    user.presses(Slot::Edge, "edge");
    user.sees(&["Home", "Ring(1)"]);
    user.presses(Slot::Ring(1), "Library");
    user.sees(&["Home"]);
    // the pointer is somewhere else, so the half ring goes by itself
    user.presses(Slot::Edge, "edge");
    user.waits(1);
    user.sees(&["Home"]);
    // its own menu
    user.presses_right(Slot::Edge, "edge");
    user.presses(Slot::Edge, "Hide it for an hour");
    user.sees(&["EdgeGone", "Home"]);
    assert!(user.desk.read_with(user.cx, |desk, _| !desk.windows.contains_key(&Slot::Edge)));
    user.presses(Slot::EdgeGone, "Put it back");
    user.sees(&["Home"]);
    user.presses_right(Slot::Edge, "edge");
    user.presses(Slot::Edge, "Turn it off");
    user.presses(Slot::EdgeGone, "Close the card");
    let on = |user: &User<'_>| user.studio.read_with(user.cx, |studio, _| studio.settings().ring.edge.on);
    assert!(!on(&user));
    // the menu of the tray has it as well
    user.calls(Call::EdgeLine);
    assert!(on(&user));
    user.presses_right(Slot::Edge, "edge");
    user.presses(Slot::Edge, "Choose what is in it");
    assert!(user.can_press(Slot::Home, "Show me how"));
}

/// The first time the main window is closed the ring is shown, step by step, and nothing is taken meanwhile.
#[gpui_kit::test]
fn the_ring_is_learnt_once(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-lesson", cx, with_an_edge);
    user.waits(2);
    user.closes(Slot::Home);
    user.sees(&["Lesson"]);
    let now = Instant::now();
    user.calls_the_ring((600, 400), now);
    user.beckons(Beck::LetGo { at: (604, 20), since: now + arrodes_core::project::time(60) });
    user.sees(&["Lesson"]);
    user.calls_the_ring((600, 400), now);
    user.beckons(Beck::Key(RingKey::Number(2)));
    user.sees(&["Lesson"]);
    user.presses(Slot::Edge, "edge");
    user.waits(2);
    user.presses(Slot::Lesson, "Once more");
    user.presses(Slot::Lesson, "Skip");
    user.presses(Slot::Lesson, "Skip");
    user.presses(Slot::Lesson, "Skip");
    user.presses(Slot::Lesson, "Done");
    user.calls(Call::Open);
    user.closes(Slot::Home);
    assert!(!user.windows().contains("Lesson"), "once is enough");
    // but it can be asked for, and leads to other keys
    user.calls(Call::Settings);
    user.presses(Slot::Home, "Ring");
    user.presses(Slot::Home, "Show me how");
    user.presses(Slot::Lesson, "Other keys");
    assert!(!user.windows().contains("Lesson"));
}

/// What is in the ring, in which order, and the keys that call it.
#[gpui_kit::test]
fn the_ring_is_set_up(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-ring-settings", cx, with_an_edge);
    user.waits(2);
    user.calls(Call::Settings);
    user.presses(Slot::Home, "Ring");
    let deeds = |user: &User<'_>| user.studio.read_with(user.cx, |studio, _| studio.settings().ring.deeds.clone());
    user.presses(Slot::Home, "Add");
    user.presses(Slot::Home, "Whole screen");
    assert_eq!(deeds(&user).last(), Some(&RingDeed::WholeScreen));
    user.presses(Slot::Home, "On the edge");
    user.presses(Slot::Home, "The ring");
    user.presses(Slot::Home, "Pressing");
    user.presses(Slot::Home, "side-button");
    let ring = user.studio.read_with(user.cx, |studio, _| studio.settings().ring.clone());
    assert!(ring.edge.presses && ring.side_button);
    let keys = |user: &User<'_>| user.studio.read_with(user.cx, |studio, _| studio.settings().hotkeys.ring.clone());
    // keys that somebody else needs are not taken, and it goes on asking
    user.presses(Slot::Home, "Change");
    user.types(Slot::Home, "ctrl-shift-2");
    assert_eq!(keys(&user), "alt+Backquote");
    user.types(Slot::Home, "alt-f4");
    assert_eq!(keys(&user), "alt+Backquote");
    user.types(Slot::Home, "ctrl-alt-r");
    assert_eq!(keys(&user), "ctrl+alt+KeyR");
    user.presses(Slot::Home, "Change");
    user.presses(Slot::Home, "As at first");
    assert_eq!(keys(&user), "alt+Backquote");
}

/// The bar stands upright or lies flat, whole or small, and as it was left the next time. A small one still stops.
#[gpui_kit::test]
fn the_bar_stands_as_it_was_left(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-bar-ways", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Stand it upright");
    user.presses(Slot::Bar, "Make it small");
    assert!(!user.can_press(Slot::Bar, "Microphone") && user.can_press(Slot::Bar, "400 × 300"));
    user.presses(Slot::Bar, "Show everything");
    user.presses(Slot::Frame, "The whole screen");
    assert!(!user.can_press(Slot::Frame, "The whole screen"), "it stands under a region only");
    user.presses(Slot::Bar, "Cancel");
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Make it small");
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Pause");
    user.presses(Slot::Bar, "Go on");
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Done", "Home"]);
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert!(user.can_press(Slot::Bar, "400 × 300"), "it is upright and small again");
    user.presses(Slot::Bar, "Show everything");
    user.presses(Slot::Bar, "Lay it flat");
    let now = user.studio.read_with(user.cx, |studio, _| (studio.settings().small_bar, studio.settings().upright_bar));
    assert_eq!(now, (false, false));
}

/// The card of a video goes as that of a picture does, and waits while it is pointed at.
#[gpui_kit::test]
fn the_card_of_a_video_goes_by_itself(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-video-card", cx, nothing_wrong);
    user.settings(|settings| (settings.card_seconds, settings.card_after_video) = (6, true));
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Home", "Replay"]);
    user.rests_on(Slot::Replay, "Copy");
    user.waits(20);
    user.sees(&["Home", "Replay"]);
    user.leaves(Slot::Replay);
    user.waits(8);
    user.sees(&["Home"]);
}

/// An empty library says why it is empty, and leads to what would fill it.
#[gpui_kit::test]
fn an_empty_library_says_why(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-library-empty", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    user.presses(Slot::Home, "Library");
    user.presses(Slot::Home, "Videos");
    assert!(!user.can_press(Slot::Home, "Look in All"), "no name was typed");
    user.presses(Slot::Home, "Find by name");
    user.writes(Slot::Home, "20");
    user.presses(Slot::Home, "Look in All");
    let name = newest(&mut user);
    assert!(user.can_press(Slot::Home, &name), "it is a picture");
}

/// The parts of a video change places with the keys, in one step that can be taken back.
#[gpui_kit::test]
fn the_parts_of_a_video_change_places(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-parts", cx, nothing_wrong);
    records_to_edit(&mut user);
    user.types(Slot::Editor, "shift-right shift-right shift-right");
    user.presses(Slot::Editor, "Split");
    let begins = |user: &mut User<'_>| {
        user.finds(Slot::Editor, "Part 1").unwrap().size.width < user.finds(Slot::Editor, "Part 2").unwrap().size.width
    };
    let short_first = begins(&mut user);
    user.presses(Slot::Editor, "Part 1");
    user.types(Slot::Editor, "alt-right");
    assert_ne!(begins(&mut user), short_first, "the two have changed places");
    user.presses(Slot::Editor, "Undo");
    assert_eq!(begins(&mut user), short_first);
}

/// Shift holds a square, and with Space the region that is drawn goes along with the pointer.
#[gpui_kit::test]
fn a_region_is_held_square_and_moved_while_it_is_drawn(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-pick-held", cx, nothing_wrong);
    user.takes_a_picture();
    user.draws_with(PICK, (300.0, 200.0), (700.0, 300.0), Modifiers::shift(), None);
    user.types(Slot::Edit, "enter");
    user.got(&["copy picture 100x100"]);
    user.waits(4);
    user.calls(Call::Deed(Deed::Picture));
    user.draws_with(PICK, (300.0, 200.0), (700.0, 300.0), Modifiers::default(), Some((720.0, 400.0)));
    user.types(Slot::Edit, "enter");
    user.got(&["copy picture 400x100"]);
}

/// The pointer covers what the picture is about, so it is only in it when that is wanted.
#[gpui_kit::test]
fn a_picture_is_without_the_pointer_until_it_is_wanted(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-no-pointer", cx, nothing_wrong);
    let kept = |user: &mut User<'_>| {
        let now = settings(user);
        (now.pointer, now.picture_pointer)
    };
    assert_eq!(kept(&mut user), (true, false), "a video shows it");
    user.presses(Slot::Home, "Take a picture");
    user.presses(Slot::Home, "pointer");
    assert_eq!(kept(&mut user), (true, true));
}

/// The app is killed while something is drawn that nobody saved: it waits in the library the next time.
#[gpui_kit::test]
fn what_is_drawn_is_still_there_after_a_crash(cx: &mut TestAppContext) {
    let name = "uc-killed";
    let aside = places_left(name).aside;
    let copies = || {
        let files = std::fs::read_dir(&aside).map_or_default(|files| files.flatten().collect::<Vec<_>>());
        files.into_iter().map(|file| file.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>()
    };
    {
        let mut user = User::starts(name, cx, nothing_wrong);
        user.takes_a_picture();
        user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
        user.types(Slot::Edit, "r");
        user.drags(Slot::Edit, (350.0, 250.0), (450.0, 350.0));
        assert!(copies().is_empty(), "not at every stroke");
        user.waits(6);
        assert_eq!(copies().len(), 1, "{:?}", copies());
        assert!(copies()[0].starts_with(".unfinished"), "it is not shown in the library while it is open");
        // killed: nothing is closed in order
        user.studio.update(user.cx, |studio, _| studio.finish_leaving());
    }
    let mut user = User::starts_in(places_left(name), cx, nothing_wrong);
    user.settle();
    let waiting = user.studio.read_with(user.cx, |studio, _| {
        studio.entries().iter().filter(|entry| arrodes_core::library::is_unsaved(&entry.path)).count()
    });
    assert_eq!((waiting, copies().len()), (1, 1), "{:?}", copies());
}

/// The brackets make a line thinner and thicker.
#[gpui_kit::test]
fn the_size_of_a_pen_goes_by_the_brackets(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-brackets", cx, nothing_wrong);
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.types(Slot::Edit, "p");
    let line = |user: &mut User<'_>| {
        user.studio.read_with(user.cx, |studio, _| studio.last_hand().map(|hand| hand.next_style().line))
    };
    user.types(Slot::Edit, "]");
    let thick = line(&mut user).unwrap();
    user.types(Slot::Edit, "[ [");
    assert!((line(&mut user).unwrap() - (thick - 2.0)).abs() < 0.01);
}

/// The right button asks what is to be done with a mark.
#[gpui_kit::test]
fn a_mark_has_a_menu_under_the_right_button(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-mark-menu", cx, nothing_wrong);
    user.takes_a_picture();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.types(Slot::Edit, "r");
    user.drags(Slot::Edit, (350.0, 250.0), (450.0, 350.0));
    for name in ["One more of it", "Behind the others", "In front of the others", "Copy", "Hold fast"] {
        user.clicks_right(Slot::Edit, (350.0, 300.0));
        assert!(user.can_press(Slot::Edit, name), "{name}");
        user.types(Slot::Edit, "escape");
    }
    user.sees(&["Edit", "Home"]);
    user.clicks_right(Slot::Edit, (350.0, 300.0));
    user.presses(Slot::Edit, "Hold fast");
    user.clicks_right(Slot::Edit, (350.0, 300.0));
    assert!(!user.can_press(Slot::Edit, "Hold fast"), "it is not found by the mouse any more");
}

/// The folders of the app are opened from the settings; one that was never used is made.
#[gpui_kit::test]
fn a_folder_opens_from_the_settings(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-open-folder", cx, nothing_wrong);
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Home, "Files");
    user.presses(Slot::Home, "open-videos");
    user.presses(Slot::Home, "open-pictures");
    user.presses(Slot::Home, "Open");
    let done = user.machine.did();
    assert_eq!(done.iter().filter(|done| done.starts_with("show ")).count(), 3, "{done:?}");
    assert!(user.studio.read_with(user.cx, |studio, _| studio.video_folder().is_dir()));
}

/// The sound of the machine is switched while it records, from the bar.
#[gpui_kit::test]
fn the_sound_of_the_machine_is_switched_while_it_records(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-sound-on-the-way", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    let before = settings(&mut user).system_sound;
    user.presses(Slot::Bar, "System sound");
    assert_ne!(settings(&mut user).system_sound, before);
}

/// Zooms at every click are offered where somebody clicked; elsewhere the button says why it does nothing.
#[gpui_kit::test]
fn zooms_come_at_every_click_when_there_are_any(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-clicks", cx, nothing_wrong);
    user.settings(|settings| (settings.halo, settings.clicks) = (true, false));
    records_to_edit(&mut user);
    user.presses(Slot::Editor, "Zoom");
    let folder = user.studio.read_with(user.cx, |studio, _| {
        studio.entries().iter().find(|entry| entry.kind == Kind::Project).unwrap().path.clone()
    });
    let project = || {
        let text = std::fs::read_to_string(arrodes_core::project::Project::file(&folder)).unwrap();
        arrodes_core::project::Project::from_text(&text).unwrap()
    };
    user.waits(2);
    assert!(project().edit.halo && !project().edit.clicks, "it begins as the settings say");
    user.presses(Slot::Editor, "window-close");
    let click = arrodes_core::project::Event { at: 3000, what: arrodes_core::project::Happening::Press { x: 9, y: 9 } };
    std::fs::write(folder.join(arrodes_core::project::EVENTS), arrodes_core::project::Event::write_all(&[click]))
        .unwrap();
    user.desk.update(user.cx, |desk, cx| desk.open_file(Kind::Project, folder.clone(), cx));
    user.settle();
    user.presses(Slot::Editor, "Zoom");
    user.presses(Slot::Editor, "Zoom at every click");
    user.waits(2);
    let zooms = project().edit.zooms;
    assert!(zooms.len() == 1 && zooms[0].when.from > 1000, "{zooms:?}");
}

/// The size of an edited video is reckoned at first, and told as it was learned once pieces of it were written.
#[gpui_kit::test]
fn the_size_of_an_edited_video_is_learned(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-weighed", cx, |machine, _| machine.weighs.store(13_900_000, Ordering::Relaxed));
    user.settings(|settings| (settings.fit_limit, settings.gif) = (false, false));
    records_to_edit(&mut user);
    let told = |user: &mut User<'_>| {
        let files = user.desk.read_with(user.cx, |desk, _| desk.files.as_ref().unwrap().upgrade().unwrap());
        let video = files.read_with(user.cx, |files, _| files.video().unwrap());
        video.read_with(user.cx, |screen, _| screen.told_size())
    };
    user.presses(Slot::Editor, "Export");
    assert_ne!(told(&mut user), Some(13_900_000), "it is not waited for");
    user.waits(1);
    assert_eq!(told(&mut user), Some(13_900_000));
    user.presses(Slot::Editor, "Smaller file");
    assert_ne!(told(&mut user), Some(13_900_000), "another choice is another file");
    user.presses(Slot::Editor, "As recorded");
    assert_eq!(told(&mut user), Some(13_900_000), "and what was learned is kept");
}

/// The frame is as large as the monitor, so it is not drawn anew with every second of the clock.
#[gpui_kit::test]
fn the_frame_stays_as_it_is_while_the_clock_goes_on(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-frame-rests", cx, nothing_wrong);
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    let shown =
        |user: &mut User<'_>| user.studio.read_with(user.cx, |studio, _| crate::screens::bar::Shown::of(studio));
    let before = shown(&mut user);
    user.presses(Slot::Bar, "Start");
    let begun = shown(&mut user);
    assert_ne!(before, begun);
    user.waits(3);
    assert_eq!(begun, shown(&mut user));
}

/// The window after a recording learns the size too, once something was chosen that makes another file.
#[gpui_kit::test]
fn the_size_of_a_finished_video_is_learned(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-weighed-done", cx, |machine, _| machine.weighs.store(13_900_000, Ordering::Relaxed));
    user.settings(|settings| (settings.fit_limit, settings.gif) = (false, false));
    user.records();
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.waits(1);
    user.got_nothing_like("weigh");
    user.presses(Slot::Done, "720p");
    user.waits(1);
    user.got(&["weigh at 720p"]);
}

/// Several files that are opened together stand in tabs in their order, the videos among them, and each tab is whole when it is seen again.
#[gpui_kit::test]
fn several_files_open_in_their_order(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-several", cx, nothing_wrong);
    for _ in 0..2 {
        user.has_a_picture();
        user.desk.update(user.cx, |desk, cx| desk.close(Slot::Card, cx));
        user.waits(1);
    }
    let pictures: Vec<_> = user.studio.read_with(user.cx, |studio, _| {
        studio.entries().iter().filter(|entry| entry.kind == Kind::Picture).map(|entry| entry.path.clone()).collect()
    });
    let files =
        vec![pictures[1].clone(), "elsewhere/lesson.mp4".into(), pictures[0].clone(), "elsewhere/talk.mp4".into()];
    user.studio.update(user.cx, |_, cx| cx.emit(StudioEvent::FilesHanded(files)));
    user.settle();
    let tabs = |user: &mut User<'_>| {
        let files = user.desk.read_with(user.cx, |desk, _| desk.files.as_ref().unwrap().upgrade().unwrap());
        files.read_with(user.cx, |files, _| files.numbers().iter().map(Option::is_some).collect::<Vec<_>>())
    };
    assert_eq!(tabs(&mut user), [true, false, true, false]);
    let files = user.desk.read_with(user.cx, |desk, _| desk.files.as_ref().unwrap().upgrade().unwrap());
    for index in [0, 2, 1, 0] {
        files.update(user.cx, |files, cx| files.is_turned_to(index, cx));
        user.settle();
    }
    assert!(user.can_press(Slot::Files, "New picture"), "the first one can be worked on again");
}

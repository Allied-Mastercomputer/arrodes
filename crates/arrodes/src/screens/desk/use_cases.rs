//! Every use case of the app, walked through by pressing what a person would press. The name of a test is the use case.

use std::sync::atomic::{AtomicU64, Ordering};

use arrodes_core::health::Health;
use arrodes_core::port::Call;
use arrodes_core::settings::Source;
use arrodes_core::steps::Action;
use gpui_kit::TestAppContext;

use super::user::User;
use super::*;
use crate::screens::tests::MONITOR;
use crate::studio::tests::places_left;
use crate::studio::Warning;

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
    user.presses(Slot::Home, "Capture");
    user.sees(&["Pick(1)"]);
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.sees(&["Edit"]);
    user.got_nothing_like("save");
    user.presses(Slot::Edit, "Done");
    user.sees(&["Card"]);
    user.got(&["copy picture 400x300", "save picture"]);
    assert_eq!(count(&mut user), 1);
}

#[gpui_kit::test]
fn capture_a_window_by_clicking_it(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-window", cx, nothing_wrong);
    user.presses(Slot::Home, "Window");
    user.presses(Slot::Home, "Capture");
    user.clicks(PICK, (400.0, 300.0));
    user.presses(Slot::Edit, "Done");
    user.got(&["copy picture 800x420"]);
}

#[gpui_kit::test]
fn capture_the_window_in_use_without_picking(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-front", cx, nothing_wrong);
    user.presses(Slot::Home, "Window");
    user.presses(Slot::Home, "target");
    user.presses(Slot::Home, "The window in use");
    user.presses(Slot::Home, "Capture");
    user.sees(&["Card"]);
    user.got(&["copy picture 800x420", "save picture"]);
}

#[gpui_kit::test]
fn capture_the_only_screen_at_once(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-screen", cx, nothing_wrong);
    user.presses(Slot::Home, "Screen");
    user.presses(Slot::Home, "Capture");
    user.sees(&["Card"]);
    user.got(&["copy picture 1280x800"]);
}

#[gpui_kit::test]
fn capture_one_of_two_screens_or_both(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-two", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    user.presses(Slot::Home, "Screen");
    user.presses(Slot::Home, "Capture");
    user.clicks(PICK, (400.0, 300.0));
    user.presses(Slot::Edit, "Done");
    user.got(&["copy picture 1280x800"]);
    user.calls(Call::Open);
    user.presses(Slot::Home, "target");
    user.presses(Slot::Home, "All screens");
    user.presses(Slot::Home, "Capture");
    user.got(&["copy picture 2560x800"]);
}

#[gpui_kit::test]
fn capture_the_last_region_again(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-last", cx, nothing_wrong);
    user.has_a_picture();
    user.machine.did();
    user.calls(Call::Deed(Deed::LastRegion));
    user.got(&["copy picture 400x300", "save picture"]);
}

#[gpui_kit::test]
fn capture_with_a_delay_after_the_choice(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-delay", cx, nothing_wrong);
    user.presses(Slot::Home, "delay");
    user.presses(Slot::Home, "After 3 s");
    user.presses(Slot::Home, "Capture");
    user.sees(&["Pick(1)"]);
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
    user.presses(Slot::Home, "Capture");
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
    user.presses(Slot::Home, "Capture");
    user.types(PICK, "escape");
    user.sees(&["Home"]);
    user.presses(Slot::Home, "Capture");
    user.presses(PICK, "Cancel (Esc)");
    user.sees(&["Home"]);
    user.presses(Slot::Home, "Record");
    user.presses(PICK, "Cancel (Esc)");
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn switch_from_picture_to_video_after_the_hotkey(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-pick-bar", cx, nothing_wrong);
    user.desk.update(user.cx, |desk, cx| desk.close(Slot::Home, cx));
    user.calls(Call::Deed(Deed::Picture));
    user.presses(PICK, "Record");
    user.presses(PICK, "Window");
    user.clicks(PICK, (400.0, 300.0));
    user.sees(&["Bar", "Frame"]);
}

// ---- marks ----

#[gpui_kit::test]
fn mark_a_picture_with_every_tool(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-marks", cx, nothing_wrong);
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (240.0, 160.0), (1040.0, 580.0));
    for (i, tool) in ["Line", "Box", "Arrow", "Blur"].into_iter().enumerate() {
        user.presses(Slot::Edit, tool);
        let y = 220.0 + 60.0 * f32::from(u8::try_from(i).unwrap());
        user.drags(Slot::Edit, (300.0, y), (500.0, y + 40.0));
    }
    user.presses(Slot::Edit, "Green");
    user.presses(Slot::Edit, "L");
    user.presses(Slot::Edit, "Text");
    user.clicks(Slot::Edit, (600.0, 300.0));
    user.writes(Slot::Edit, "wrong");
    user.types(Slot::Edit, "enter");
    user.presses(Slot::Edit, "Undo (Ctrl Z)");
    user.presses(Slot::Edit, "Redo (Ctrl Y)");
    user.presses(Slot::Edit, "Done");
    user.sees(&["Card"]);
}

#[gpui_kit::test]
fn pick_another_region_from_the_marks(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-again", cx, nothing_wrong);
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Edit, "Pick again");
    user.sees(&["Pick(1)"]);
    user.drags(PICK, (300.0, 200.0), (500.0, 300.0));
    user.presses(Slot::Edit, "Done");
    user.got(&["copy picture 200x100"]);
}

#[gpui_kit::test]
fn cancel_the_marks_with_the_button(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-edit-cancel", cx, nothing_wrong);
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Edit, "Cancel");
    user.sees(&["Home"]);
    user.got_nothing_like("save");
}

// ---- the card ----

#[gpui_kit::test]
fn go_on_from_the_card(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-card", cx, nothing_wrong);
    user.desk.update(user.cx, |desk, cx| desk.close(Slot::Home, cx));
    user.has_a_picture();
    user.presses(Slot::Card, "Folder");
    user.got(&["reveal png"]);
    user.presses(Slot::Card, "Annotate");
    user.sees(&["Edit"]);
    user.presses(Slot::Edit, "Done");
    user.presses(Slot::Card, "Join");
    user.sees(&["Merge"]);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    user.sees(&["Merge"]);
}

// ---- videos ----

#[gpui_kit::test]
fn record_pause_and_stop(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-record", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.sees(&["Bar", "Frame"]);
    user.presses(Slot::Bar, "Start");
    user.got(&["record 400x300 microphone true"]);
    user.presses(Slot::Bar, "Microphone");
    user.got(&["switch microphone false"]);
    user.presses(Slot::Bar, "Pause");
    user.presses(Slot::Bar, "Resume");
    user.got(&["pause", "go on"]);
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Done"]);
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
    user.got(&["copy picture 400x300"]);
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
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert!(user.can_press(Slot::Bar, "Stop the count"));
    user.presses(Slot::Bar, "Stop the count");
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn give_a_prepared_video_up(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-record-cancel", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Cancel");
    user.sees(&["Home"]);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.types(Slot::Bar, "escape");
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn trim_and_send_a_video(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-done", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.machine.did();
    user.presses(Slot::Done, "Play");
    user.got(&["show"]);
    user.drags_onto(Slot::Done, "trim-to", "Play");
    user.presses(Slot::Done, "Copy and save");
    user.got(&["export", "copy files mp4"]);
    user.presses(Slot::Done, "fit");
    user.presses(Slot::Done, "720p");
    user.presses(Slot::Done, "15");
    user.presses(Slot::Done, "Copy and save");
    user.got(&["export 720p 15 fps"]);
    user.presses(Slot::Done, "GIF picture");
    user.presses(Slot::Done, "Copy and save");
    user.got(&["copy files gif"]);
    user.presses(Slot::Done, "Open the folder");
    user.got(&["show videos"]);
    user.presses(Slot::Done, "Record another video");
    user.sees(&["Pick(1)"]);
}

#[gpui_kit::test]
fn quit_from_the_tray_while_recording(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-quit", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.calls(Call::Quit);
    user.got(&["finish"]);
}

// ---- the last moments ----

#[gpui_kit::test]
fn keep_and_save_the_last_moments(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-replay", cx, nothing_wrong);
    user.presses(Slot::Home, "Keep the last moments");
    user.sees(&["Home", "Replay"]);
    user.presses(Slot::Replay, "Turn on");
    user.got(&["keep 30 s"]);
    user.presses(Slot::Replay, "60 s");
    user.got(&["keep 60 s"]);
    user.presses(Slot::Replay, "Save the last 60 s");
    user.got(&["save the last 60 s"]);
    user.presses(Slot::Replay, "View and trim");
    user.sees(&["Done", "Home"]);
    user.presses(Slot::Home, "Save the last moments");
    user.got(&["save the last 60 s"]);
    user.sees(&["Done", "Home", "Replay"]);
}

// ---- joining ----

#[gpui_kit::test]
fn join_pictures(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-merge", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Join");
    user.presses(Slot::Merge, "Add a picture");
    user.cx.simulate_path_prompt_response(|_| Some(vec!["one.png".into()]));
    user.settle();
    user.presses(Slot::Merge, "Stacked");
    user.presses(Slot::Merge, "Wide");
    user.presses(Slot::Merge, "numbered");
    user.machine.did();
    user.presses(Slot::Merge, "Copy and save");
    user.got(&["copy picture", "save picture"]);
    user.presses(Slot::Merge, "Annotate");
    user.sees(&["Edit", "Home"]);
    user.presses(Slot::Edit, "Done");
    user.sees(&["Card", "Home"]);
}

// ---- steps ----

#[gpui_kit::test]
fn record_steps_and_send_them(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-steps", cx, nothing_wrong);
    user.presses(Slot::Home, "Record steps");
    user.presses(Slot::Steps, "Start");
    user.machine.elsewhere(Action::Click { at: (400, 300), target: Some("Order".into()) });
    user.machine.elsewhere(Action::Shortcut("Ctrl + S".into()));
    user.settle();
    user.presses(Slot::Steps, "Stop");
    user.got(&["watch", "watch no more"]);
    user.presses(Slot::Steps, "remove step 2");
    user.presses(Slot::Steps, "Copy as Markdown");
    user.got(&["Order"]);
    user.presses(Slot::Steps, "Save as a folder");
    user.presses(Slot::Steps, "Go on recording");
    user.presses(Slot::Steps, "Stop");
    user.presses(Slot::Steps, "Remove all steps");
    assert!(user.can_press(Slot::Steps, "Start"));
}

// ---- the library ----

#[gpui_kit::test]
fn find_choose_and_use_what_was_made(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-library", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    user.presses(Slot::Home, "Open the library");
    user.sees(&["Home", "Library"]);
    let name = newest(&mut user);
    user.presses(Slot::Library, &name);
    user.machine.did();
    user.presses(Slot::Library, "Copy");
    user.got(&["copy picture"]);
    user.presses(Slot::Library, "Annotate");
    user.presses(Slot::Edit, "Cancel");
    user.double_presses(Slot::Library, &name);
    user.sees(&["Edit", "Home", "Library"]);
    user.presses(Slot::Edit, "Cancel");
    user.presses(Slot::Library, "Videos");
    assert!(!user.can_press(Slot::Library, &name));
    user.presses(Slot::Library, "All");
    user.types(Slot::Library, "escape ctrl-a");
    user.presses(Slot::Library, "Move to the bin");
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
    user.presses(Slot::Home, &name);
    user.sees(&["Edit", "Home"]);
    user.presses(Slot::Edit, "Cancel");
    // the two would have the same name, and the person of this test finds things by their names
    std::thread::sleep(Duration::from_secs(1));
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.presses(Slot::Done, "window-close");
    let name = newest(&mut user);
    assert!(!user.can_press(Slot::Home, "toast"), "it would lie over the tile");
    user.presses(Slot::Home, &name);
    user.sees(&["Done", "Home"]);
}

// ---- settings and the tray ----

#[gpui_kit::test]
fn change_the_settings(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-settings", cx, nothing_wrong);
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Preferences, "Ctrl + Shift + 1");
    user.types(Slot::Preferences, "ctrl-alt-k");
    assert!(user.can_press(Slot::Preferences, "Ctrl + Alt + K"));
    user.presses(Slot::Preferences, "Recording and export");
    user.presses(Slot::Preferences, "limit");
    user.presses(Slot::Preferences, "50 MB");
    user.presses(Slot::Preferences, "Files");
    user.presses(Slot::Preferences, "keep");
    user.presses(Slot::Preferences, "After 30 days");
    user.presses(Slot::Preferences, "General");
    user.presses(Slot::Preferences, "open-at-login");
    user.presses(Slot::Preferences, "appearance");
    user.presses(Slot::Preferences, "Light");
    user.presses(Slot::Preferences, "language");
    user.presses(Slot::Preferences, "Tiếng Việt");
    assert!(user.can_press(Slot::Home, "Chụp"), "the other windows change their language too");
    let settings = user.studio.read_with(user.cx, |studio, _| studio.settings().clone());
    assert_eq!((settings.limit_mb, settings.keep_days, settings.open_at_login), (50, 30, true));
    user.presses(Slot::Preferences, "window-close");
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
fn a_full_disk_is_told_and_the_picture_can_still_be_pasted(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-full", cx, |machine, _| machine.faults.disk_full.store(true, Ordering::Relaxed));
    user.has_a_picture();
    user.got(&["copy picture"]);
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
    user.presses(Slot::Home, "Capture");
    user.sees(&["Home", "Notice"]);
}

#[gpui_kit::test]
fn a_recording_that_cannot_start_leads_back(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-no-record", cx, |machine, _| machine.faults.no_recording.store(true, Ordering::Relaxed));
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.sees(&["Home", "Notice"]);
}

#[gpui_kit::test]
fn a_recording_that_ends_by_itself_is_kept(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-dies", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.machine.faults.recording_dies.store(true, Ordering::Relaxed);
    user.waits(1);
    user.sees(&["Done", "Notice"]);
}

/// The window lies at 240, 160 and is 800 x 420 large.
#[gpui_kit::test]
fn one_app_is_recorded_and_not_the_place_where_it_stands(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-app", cx, nothing_wrong);
    user.settings(|settings| settings.source = Source::Window);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (400.0, 300.0), (400.0, 300.0));
    user.sees(&["Bar", "Frame"]);
    user.presses(Slot::Bar, "Start");
    user.got(&["app 7 part Area { left: 0, top: 0, width: 800, height: 420 } own sound true", "record 800x420"]);
    *user.machine.health.lock().unwrap() = Health { hidden: true, ..Health::default() };
    user.waits(1);
    assert_eq!(user.studio.read_with(user.cx, |studio, _| studio.warning()), Some(Warning::AppHidden));
}

/// Pulling an edge of the frame before the start leaves a part of the app.
#[gpui_kit::test]
fn a_part_of_an_app_is_chosen_with_the_frame(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-app-part", cx, nothing_wrong);
    user.settings(|settings| settings.source = Source::Window);
    user.presses(Slot::Home, "Record");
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
    user.presses(Slot::Home, "Record");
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
    user.sees(&["Done", "Notice"]);
}

#[gpui_kit::test]
fn nothing_is_recorded_onto_a_full_disk(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-disk-start", cx, |machine, _| {
        *machine.health.lock().unwrap() = Health { free: Some(GB / 4), ..Health::default() };
    });
    user.presses(Slot::Home, "Record");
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
    "Window",
    "Region",
    "target",
    "delay",
    "No delay",
    "After 3 s",
    "After 5 s",
    "Pick when capturing",
    "Drag when capturing",
    "The window in use",
    "Last region",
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
    "Cancel (Esc)",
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
    "Annotate",
    "Join",
    "Folder",
    "Close the card",
    "Start",
    "Stop",
    "Pause",
    "Resume",
    "Stop the count",
    "Microphone",
    "System sound",
    "Keys",
    "Clicks",
    "Webcam",
    "Play",
    "GIF picture",
    "MP4 video",
    "fit",
    "1080p",
    "720p",
    "30",
    "15",
    "10",
    "Copy and save",
    "Record another video",
    "Open the folder",
    "Side by side",
    "Stacked",
    "None",
    "Medium",
    "Wide",
    "numbered",
    "Remove this picture",
    "Go on recording",
    "machine",
    "Add details of this machine",
    "Remove all steps",
    "Save as a folder",
    "Copy as Markdown",
    "remove step 1",
    "Turn on",
    "Turn off",
    "15 s",
    "30 s",
    "60 s",
    "Save the last 30 s",
    "View and trim",
    "All",
    "Pictures",
    "Videos",
    "Steps",
    "Copy",
    "Move to the bin",
    "Join pictures",
    "Hotkeys",
    "Recording and export",
    "Files",
    "General",
    "limit",
    "20 MB",
    "50 MB",
    "15 fps",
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
            let there: Vec<&str> = EVERYTHING.iter().copied().filter(|label| user.can_press(slot, label)).collect();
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
    user.presses(Slot::Home, "Open the library");
    let names = user
        .studio
        .read_with(user.cx, |studio, _| studio.entries().iter().map(|entry| entry.name.clone()).collect::<Vec<_>>());
    user.machine.did();
    user.draws_around(Slot::Library, &names[0], &names[1]);
    user.got_nothing_like("drag");
    user.presses(Slot::Library, "Copy");
    user.got(&["copy files png png"]);
    user.drags_onto(Slot::Library, &names[0], "All");
    user.got(&["drag png png with picture true"]);
}

#[gpui_kit::test]
fn put_joined_pictures_in_order(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-merge-order", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Join");
    user.presses(Slot::Merge, "Add a picture");
    user.cx.simulate_path_prompt_response(|_| Some(vec!["one.png".into(), "two.png".into()]));
    user.settle();
    user.drags_onto(Slot::Merge, "piece 1", "piece 3");
    assert!(user.can_press(Slot::Merge, "piece 3"));
    user.presses(Slot::Merge, "Remove this picture");
    assert!(!user.can_press(Slot::Merge, "piece 3"));
}

#[gpui_kit::test]
fn pull_the_region_and_the_tools_out_of_the_way(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-edit-drag", cx, nothing_wrong);
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.drags(Slot::Edit, (700.0, 350.0), (800.0, 350.0));
    let before = user.finds(Slot::Edit, "Done").unwrap();
    user.drags_onto(Slot::Edit, "grip", "Arrow");
    let after = user.finds(Slot::Edit, "Done").unwrap();
    assert_ne!(before.origin, after.origin);
    user.presses(Slot::Edit, "Done");
    user.got(&["copy picture 500x300"]);
}

#[gpui_kit::test]
fn drag_the_card_and_the_bar_out_of_the_way(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-move", cx, nothing_wrong);
    user.has_a_picture();
    user.machine.did();
    user.drags_onto(Slot::Card, "Folder", "Annotate");
    user.got(&["move the window"]);
    user.presses(Slot::Card, "Folder");
    user.got(&["reveal png"]);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.drags_onto(Slot::Bar, "Keys", "Clicks");
    user.got(&["move the window"]);
    user.presses(Slot::Bar, "Start");
    user.got(&["record 400x300"]);
}

#[gpui_kit::test]
fn pull_the_region_of_a_video_before_it_starts(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-frame-drag", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.drags(Slot::Frame, (700.0, 350.0), (800.0, 350.0));
    for switch in ["Microphone", "System sound", "Keys", "Clicks", "Webcam"] {
        user.presses(Slot::Bar, switch);
    }
    user.presses(Slot::Bar, "60 fps");
    user.presses(Slot::Bar, "Start");
    user.got(&["record 500x300 microphone false 60 fps"]);
    user.presses(Slot::Bar, "Stop");
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "15 fps");
    user.presses(Slot::Bar, "30 fps");
}

// ---- the rest of the settings, the library and the steps ----

#[gpui_kit::test]
fn put_a_step_into_other_words(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-step-words", cx, nothing_wrong);
    user.presses(Slot::Home, "Record steps");
    user.presses(Slot::Steps, "Start");
    user.machine.elsewhere(Action::Click { at: (400, 300), target: None });
    user.settle();
    user.presses(Slot::Steps, "Stop");
    user.presses(Slot::Steps, "step 1");
    user.types(Slot::Steps, "ctrl-a");
    user.writes(Slot::Steps, "Order twice");
    user.presses(Slot::Steps, "Copy as Markdown");
    user.got(&["Order twice"]);
    user.presses(Slot::Steps, "Save as a folder");
    user.presses(Slot::Steps, "window-close");
    user.presses(Slot::Home, "Open the library");
    let name = newest(&mut user);
    user.double_presses(Slot::Library, &name);
    user.got(&[&format!("show {name}")]);
}

#[gpui_kit::test]
fn open_a_video_from_the_library(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-library-video", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.presses(Slot::Done, "window-close");
    user.calls(Call::Open);
    user.presses(Slot::Home, "Open the library");
    let name = newest(&mut user);
    user.double_presses(Slot::Library, &name);
    user.sees(&["Done", "Home", "Library"]);
    user.presses(Slot::Done, "window-close");
    user.presses(Slot::Library, "window-close");
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn a_hotkey_that_is_taken_is_told(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-taken", cx, |_, tray| tray.refused.borrow_mut().push(Deed::Video));
    user.presses(Slot::Home, "Settings");
    // the keys of the video for the picture: refused, and nothing is lost
    user.presses(Slot::Preferences, "Ctrl + Shift + 1");
    user.types(Slot::Preferences, "ctrl-shift-2");
    assert!(user.can_press(Slot::Preferences, "Ctrl + Shift + 1"));
    // waiting for keys is ended with Escape
    user.presses(Slot::Preferences, "Ctrl + Shift + 1");
    user.types(Slot::Preferences, "escape");
    assert!(user.can_press(Slot::Preferences, "Ctrl + Shift + 1"));
}

#[gpui_kit::test]
fn choose_where_pictures_are_kept(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-folder", cx, nothing_wrong);
    let folder = std::env::temp_dir().join(format!("arrodes-chosen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Preferences, "Files");
    user.presses(Slot::Preferences, "pictures");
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
    for (button, slot) in
        [("Settings", Slot::Preferences), ("Open the library", Slot::Library), ("Record steps", Slot::Steps)]
    {
        for _ in 0..2 {
            user.presses(Slot::Home, button);
            assert!(user.windows().contains(&format!("{slot:?}")));
            user.presses(slot, "window-close");
            user.sees(&["Home"]);
        }
    }
}

#[gpui_kit::test]
fn the_main_window_holds_everything_it_shows(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-fit", cx, |_, tray| tray.refused.borrow_mut().push(Deed::Picture));
    user.has_a_picture();
    let name = newest(&mut user);
    user.presses(Slot::Home, &name);
}

// ---- the ways into and out of picking ----

fn settings(user: &mut User<'_>) -> arrodes_core::settings::Settings {
    user.studio.read_with(user.cx, |studio, _| studio.settings().clone())
}

#[gpui_kit::test]
fn pick_with_the_keyboard_and_give_up_with_the_right_button(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-pick-keys", cx, nothing_wrong);
    user.presses(Slot::Home, "Capture");
    user.clicks_right(PICK, (400.0, 300.0));
    user.sees(&["Home"]);
    user.presses(Slot::Home, "Capture");
    user.types(PICK, "enter");
    user.sees(&["Edit"]);
    user.types(Slot::Edit, "enter");
    user.got(&["copy picture 800x420"]);
    user.calls(Call::Deed(Deed::Picture));
    user.types(PICK, "space");
    user.sees(&["Edit"]);
}

#[gpui_kit::test]
fn everything_in_the_bar_of_the_picking_screen(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-pick-all", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    user.machine.did();
    user.calls(Call::Deed(Deed::Picture));
    user.presses(PICK, "Last region");
    user.presses(Slot::Edit, "Done");
    user.got(&["copy picture 400x300"]);
    user.presses(Slot::Card, "Close the card");
    user.calls(Call::Deed(Deed::Picture));
    user.presses(PICK, "Screen");
    user.presses(PICK, "Screen 2");
    user.presses(PICK, "With the mouse");
    user.presses(PICK, "All screens");
    user.got(&["copy picture 2560x800"]);
    user.calls(Call::Deed(Deed::Picture));
    user.presses(PICK, "Region");
    user.presses(PICK, "Record");
    user.presses(PICK, "Capture");
    user.drags(PICK, (300.0, 200.0), (500.0, 300.0));
    user.sees(&["Edit", "Home"]);
}

#[gpui_kit::test]
fn a_delay_with_every_kind_of_source(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-delay-all", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    user.cx.simulate_display_added(DisplayId::new(2), None);
    user.settings(|settings| settings.delay = 3);
    for (source, target, size) in [
        ("Window", "The window in use", "copy picture 800x420"),
        ("Screen", "Screen 1, 1280 × 800", "copy picture 1280x800"),
        ("Screen", "All screens", "copy picture 2560x800"),
    ] {
        user.presses(Slot::Home, source);
        user.presses(Slot::Home, "target");
        user.presses(Slot::Home, target);
        user.presses(Slot::Home, "Capture");
        user.sees(&["Wait"]);
        user.got_nothing_like("copy");
        user.waits(4);
        user.sees(&["Card"]);
        user.got(&[size]);
        user.presses(Slot::Card, "Close the card");
        user.calls(Call::Open);
    }
}

#[gpui_kit::test]
fn the_hotkey_ends_the_count_too(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-delay-key", cx, nothing_wrong);
    user.settings(|settings| settings.delay = 5);
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.calls(Call::Deed(Deed::Picture));
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn record_a_whole_screen_and_the_one_beside_it(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-record-screen", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    user.presses(Slot::Home, "Screen");
    user.presses(Slot::Home, "target");
    user.presses(Slot::Home, "Screen 1, 1280 × 800");
    user.presses(Slot::Home, "Record");
    user.studio.read_with(user.cx, |studio, _| assert_eq!(studio.plan().unwrap().area, MONITOR.area));
    user.calls(Call::Deed(Deed::Video));
    user.got(&["record 1280x800"]);
    user.calls(Call::Deed(Deed::Video));
    assert!(user.windows().contains("Done"));
}

// ---- marks, the other half ----

#[gpui_kit::test]
fn mark_with_the_keyboard_and_change_ones_mind(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-mark-keys", cx, |machine, _| machine.pointer.store(true, Ordering::Relaxed));
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    for key in ["l", "r", "a", "b", "v", "t"] {
        user.types(Slot::Edit, key);
    }
    user.clicks(Slot::Edit, (500.0, 300.0));
    user.writes(Slot::Edit, "no");
    user.types(Slot::Edit, "escape");
    user.clicks(Slot::Edit, (500.0, 300.0));
    user.writes(Slot::Edit, "yes");
    // a click elsewhere keeps what was written
    user.clicks(Slot::Edit, (600.0, 400.0));
    user.types(Slot::Edit, "escape");
    for color in ["Red", "Amber", "Blue", "Ink"] {
        user.presses(Slot::Edit, color);
    }
    user.presses(Slot::Edit, "S");
    user.presses(Slot::Edit, "M");
    user.presses(Slot::Edit, "Pointer");
    user.types(Slot::Edit, "ctrl-z ctrl-z ctrl-y");
    user.types(Slot::Edit, "ctrl-shift-z");
    user.types(Slot::Edit, "enter");
    user.sees(&["Card"]);
}

#[gpui_kit::test]
fn marks_that_cannot_be_dropped_by_accident_with_the_button(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-mark-drop", cx, nothing_wrong);
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.presses(Slot::Edit, "Box");
    user.drags(Slot::Edit, (400.0, 250.0), (600.0, 350.0));
    user.presses(Slot::Edit, "Cancel");
    user.sees(&["Edit"]);
    user.presses(Slot::Edit, "Cancel");
    user.sees(&["Home"]);
}

// ---- videos, the other half ----

#[gpui_kit::test]
fn a_video_that_is_too_long_for_the_limit(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-long", cx, |machine, _| machine.seconds.store(4 * 3600, Ordering::Relaxed));
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.drags_onto(Slot::Done, "trim-from", "Play");
    assert!(!user.can_press(Slot::Done, "Copy and save"), "it cannot fit, and the button says so");
    // the end to the start leaves a short piece, and that fits
    user.presses(Slot::Done, "GIF picture");
    user.presses(Slot::Done, "MP4 video");
    user.presses(Slot::Done, "fit");
    user.presses(Slot::Done, "1080p");
    user.presses(Slot::Done, "30");
    user.presses(Slot::Done, "10");
    user.presses(Slot::Done, "Copy and save");
    user.got(&["export 1080p 10 fps"]);
}

#[gpui_kit::test]
fn a_damaged_video_does_not_keep_the_person_waiting(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-damaged", cx, |machine, _| machine.faults.unreadable.store(true, Ordering::Relaxed));
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Done", "Notice"]);
    assert!(!user.can_press(Slot::Done, "Copied"));
    user.presses(Slot::Done, "Record another video");
    user.sees(&["Notice", "Pick(1)"]);
}

#[gpui_kit::test]
fn an_export_that_fails_can_be_tried_again(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-export-full", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.presses(Slot::Done, "GIF picture");
    user.machine.faults.disk_full.store(true, Ordering::Relaxed);
    user.presses(Slot::Done, "Copy and save");
    user.sees(&["Done", "Notice"]);
    user.machine.faults.disk_full.store(false, Ordering::Relaxed);
    user.presses(Slot::Done, "Copy and save");
    user.got(&["copy files gif"]);
}

#[gpui_kit::test]
fn a_video_that_cannot_be_written_is_told(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-video-full", cx, |machine, _| machine.faults.disk_full.store(true, Ordering::Relaxed));
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Home", "Notice"]);
}

#[gpui_kit::test]
fn turn_the_last_moments_off_again(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-replay-off", cx, nothing_wrong);
    user.calls(Call::Deed(Deed::Replay));
    user.presses(Slot::Replay, "Turn on");
    user.presses(Slot::Replay, "15 s");
    user.calls(Call::Deed(Deed::Replay));
    user.got(&["save the last 15 s"]);
    user.presses(Slot::Replay, "Folder");
    user.got(&["reveal mp4"]);
    user.presses(Slot::Replay, "Turn off");
    assert!(!settings(&mut user).replay);
    user.presses(Slot::Replay, "Close the card");
    assert!(user.can_press(Slot::Home, "Keep the last moments"));
}

// ---- the main window ----

#[gpui_kit::test]
fn every_switch_of_the_main_window(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-switches", cx, nothing_wrong);
    let before = settings(&mut user);
    for switch in ["mic", "sound", "keys", "clicks", "pointer", "webcam"] {
        user.presses(Slot::Home, switch);
    }
    let after = settings(&mut user);
    let all =
        |s: &arrodes_core::settings::Settings| [s.microphone, s.system_sound, s.keys, s.clicks, s.pointer, s.webcam];
    assert_eq!(all(&before).map(|on| !on), all(&after));
    assert!(user.can_press(Slot::Home, "window-minimize"));
}

#[gpui_kit::test]
fn what_was_set_is_still_set_after_a_restart(cx: &mut TestAppContext) {
    let name = "uc-restart";
    {
        let mut user = User::starts(name, cx, nothing_wrong);
        user.presses(Slot::Home, "webcam");
        user.presses(Slot::Home, "delay");
        user.presses(Slot::Home, "After 5 s");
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
    let pages: [(&str, &[(&str, &str)]); 3] = [
        ("Recording and export", &[("limit", "10 MB"), ("keys-place", "Bottom, right")]),
        ("Files", &[("naming", "Window name + time"), ("keep", "After 90 days"), ("keep", "Never")]),
        ("General", &[("card", "Until closed"), ("appearance", "As Windows"), ("appearance", "Dark")]),
    ];
    for (page, choices) in pages {
        user.presses(Slot::Preferences, page);
        for (select, option) in choices {
            user.presses(Slot::Preferences, select);
            user.presses(Slot::Preferences, option);
        }
    }
    let s = settings(&mut user);
    assert_eq!((s.limit_mb, s.keep_days, s.card_seconds), (10, 0, 0));
    user.has_a_picture();
    assert!(newest(&mut user).starts_with("Cart "));
    user.leaves(Slot::Card);
    user.waits(60);
    assert!(user.windows().contains("Card"), "it stays until it is closed");
}

#[gpui_kit::test]
fn a_dropdown_closes_when_it_is_pressed_again(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-dropdown", cx, nothing_wrong);
    user.presses(Slot::Home, "delay");
    assert!(user.can_press(Slot::Home, "After 3 s"));
    user.presses(Slot::Home, "delay");
    assert!(!user.can_press(Slot::Home, "After 3 s"));
}

#[gpui_kit::test]
fn a_folder_dialog_that_is_given_up_changes_nothing(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-folder-no", cx, nothing_wrong);
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Preferences, "Files");
    user.presses(Slot::Preferences, "videos");
    user.cx.simulate_path_prompt_response(|_| None);
    user.settle();
    assert!(user.can_press(Slot::Preferences, "videos"));
}

// ---- the library, the other half ----

#[gpui_kit::test]
fn search_filter_and_join_from_the_library(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-search", cx, nothing_wrong);
    for _ in 0..2 {
        user.has_a_picture();
        user.presses(Slot::Card, "Close the card");
    }
    user.presses(Slot::Home, "Open the library");
    let name = newest(&mut user);
    user.presses(Slot::Library, "Find by name");
    user.writes(Slot::Library, "zzz");
    assert!(!user.can_press(Slot::Library, &name));
    user.types(Slot::Library, "backspace backspace backspace");
    for (kind, there) in [("Pictures", true), ("Videos", false), ("Steps", false), ("All", true)] {
        user.presses(Slot::Library, kind);
        assert_eq!(user.can_press(Slot::Library, &name), there, "{kind}");
    }
    user.clicks(Slot::Library, (900.0, 500.0));
    user.types(Slot::Library, "ctrl-a");
    user.presses(Slot::Library, "Join pictures");
    assert!(user.can_press(Slot::Merge, "piece 2"));
    user.presses(Slot::Merge, "Add a picture");
    user.cx.simulate_path_prompt_response(|_| None);
    user.settle();
    user.presses(Slot::Merge, "Side by side");
    user.presses(Slot::Merge, "None");
    user.presses(Slot::Merge, "Medium");
    user.presses(Slot::Merge, "window-close");
    user.types(Slot::Library, "escape");
    user.presses(Slot::Library, &name);
    user.types(Slot::Library, "enter");
    assert!(user.windows().contains("Edit"));
}

#[gpui_kit::test]
fn a_file_that_is_gone_or_damaged_is_told(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-gone", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    user.presses(Slot::Home, "Open the library");
    let name = newest(&mut user);
    user.machine.faults.unreadable.store(true, Ordering::Relaxed);
    user.double_presses(Slot::Library, &name);
    user.sees(&["Home", "Library", "Notice"]);
}

#[gpui_kit::test]
fn a_busy_clipboard_is_told(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-clipboard", cx, |machine, _| machine.faults.no_clipboard.store(true, Ordering::Relaxed));
    user.has_a_picture();
    user.got(&["save picture"]);
    assert!(user.windows().contains("Notice"));
}

// ---- steps, the other half ----

#[gpui_kit::test]
fn steps_stop_when_their_window_is_closed(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-steps-close", cx, nothing_wrong);
    user.presses(Slot::Home, "Record steps");
    user.presses(Slot::Steps, "Start");
    user.machine.elsewhere(Action::Typing);
    user.machine.elsewhere(Action::Typing);
    user.settle();
    user.presses(Slot::Steps, "window-close");
    user.got(&["watch no more"]);
    // what was recorded is still there
    user.presses(Slot::Home, "Record steps");
    user.presses(Slot::Steps, "step 1");
    user.presses(Slot::Steps, "Add details of this machine");
    user.presses(Slot::Steps, "Copy as Markdown");
    user.got(&["Type the text"]);
    user.machine.faults.disk_full.store(true, Ordering::Relaxed);
    user.presses(Slot::Steps, "Save as a folder");
    assert!(user.windows().contains("Notice"));
}

// ---- what the measurement of the walks has found missing ----

#[gpui_kit::test]
fn the_count_of_a_video_runs_out_and_it_records(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-count-out", cx, nothing_wrong);
    user.settings(|settings| settings.delay = 1);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.got_nothing_like("record");
    // the count of a video goes by the real clock
    std::thread::sleep(Duration::from_secs(1) + POLL);
    user.waits(1);
    user.got(&["record 400x300"]);
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Done"]);
}

#[gpui_kit::test]
fn the_tools_find_a_place_wherever_the_region_is(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-places", cx, nothing_wrong);
    for (from, to) in [((300.0, 500.0), (700.0, 795.0)), ((2.0, 2.0), (1278.0, 798.0)), ((10.0, 10.0), (60.0, 60.0))] {
        user.presses(Slot::Home, "Capture");
        user.drags(PICK, from, to);
        user.fits_the_monitor(Slot::Edit);
        user.presses(Slot::Edit, "Arrow");
        user.presses(Slot::Edit, "Select");
        user.presses(Slot::Edit, "Cancel");
        user.sees(&["Home"]);
    }
}

#[gpui_kit::test]
fn every_corner_and_edge_of_the_region_is_pulled(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-corners", cx, nothing_wrong);
    user.presses(Slot::Home, "Capture");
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
    user.presses(Slot::Edit, "Done");
    user.got(&["copy picture 430x340"]);
}

#[gpui_kit::test]
fn the_app_in_vietnamese(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-vi", cx, |machine, _| machine.pointer.store(true, Ordering::Relaxed));
    user.settings(|settings| settings.language = arrodes_core::settings::Language::Vietnamese);
    user.presses(Slot::Home, "Chụp");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Edit, "Mũi tên");
    user.presses(Slot::Edit, "Đỏ");
    user.presses(Slot::Edit, "Xong");
    user.presses(Slot::Card, "Đóng thẻ");
    user.calls(Call::Open);
    user.presses(Slot::Home, "Quay");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Bắt đầu");
    user.presses(Slot::Bar, "Dừng");
    user.presses(Slot::Done, "window-close");
    user.calls(Call::Open);
    user.presses(Slot::Home, "Ghi từng bước");
    user.presses(Slot::Steps, "Bắt đầu");
    user.machine.elsewhere(Action::Click { at: (400, 300), target: None });
    user.machine.elsewhere(Action::Click { at: (400, 300), target: Some("Lưu".into()) });
    user.machine.elsewhere(Action::Shortcut("Ctrl + S".into()));
    user.machine.elsewhere(Action::Typing);
    user.settle();
    user.presses(Slot::Steps, "Dừng");
    user.presses(Slot::Steps, "Chép Markdown");
    user.got(&["Bấm vào chỗ được khoanh"]);
    user.presses(Slot::Steps, "window-close");
    user.presses(Slot::Home, "Giữ đoạn vừa xảy ra");
    user.presses(Slot::Replay, "Bật lên");
    user.presses(Slot::Home, "Cài đặt");
    user.presses(Slot::Preferences, "Quay và xuất");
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
    user.presses(Slot::Home, "Record");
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
    user.presses(Slot::Steps, "Start");
    assert!(user.windows().contains("Notice"));
    assert!(user.can_press(Slot::Steps, "Start"), "it can be tried again");
    user.presses(Slot::Steps, "window-close");
    user.presses(Slot::Notice, "Close the card");
    // the screen is refused when the count is over
    user.settings(|settings| settings.delay = 2);
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.machine.faults.no_screenshot.store(true, Ordering::Relaxed);
    user.waits(3);
    user.sees(&["Home", "Notice"]);
}

#[gpui_kit::test]
fn the_last_region_as_the_choice_of_the_main_window(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-last-target", cx, nothing_wrong);
    user.presses(Slot::Home, "target");
    user.presses(Slot::Home, "Last region");
    // there is none yet, so it is picked
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Edit, "Done");
    user.machine.did();
    user.presses(Slot::Card, "Close the card");
    user.calls(Call::Open);
    user.presses(Slot::Home, "Capture");
    user.sees(&["Card"]);
    user.got(&["copy picture 400x300"]);
}

#[gpui_kit::test]
fn take_the_named_screen_with_its_button(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-take", cx, |machine, _| machine.two_monitors.store(true, Ordering::Relaxed));
    user.presses(Slot::Home, "Screen");
    user.presses(Slot::Home, "Capture");
    user.types(PICK, "x");
    user.lets_go(PICK, (400.0, 300.0));
    user.sees(&["Pick(1)"]);
    user.presses(PICK, "Screen 1");
    user.presses(PICK, "Capture");
    user.presses(Slot::Edit, "Done");
    user.got(&["copy picture 1280x800"]);
    user.calls(Call::Open);
    user.presses(Slot::Home, "Record");
    user.presses(PICK, "Record");
    user.sees(&["Bar", "Frame"]);
}

#[gpui_kit::test]
fn every_hotkey_gets_new_keys(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-all-keys", cx, nothing_wrong);
    user.presses(Slot::Home, "Settings");
    let old: Vec<String> = user.studio.read_with(user.cx, |studio, _| {
        Deed::ALL.iter().map(|deed| hotkey_text(studio.settings().hotkeys.get(*deed))).collect()
    });
    for (keys, new) in old.iter().zip(["ctrl-alt-a", "ctrl-alt-b", "ctrl-alt-c", "ctrl-alt-d", "f9"]) {
        user.presses(Slot::Preferences, keys);
        // a hotkey that is pressed while new keys are awaited does nothing else
        user.calls(Call::Deed(Deed::Picture));
        user.types(Slot::Preferences, "a");
        user.types(Slot::Preferences, new);
    }
    for new in ["Ctrl + Alt + A", "Ctrl + Alt + B", "Ctrl + Alt + C", "Ctrl + Alt + D", "F9"] {
        assert!(user.can_press(Slot::Preferences, new), "{new}");
    }
    user.sees(&["Home", "Preferences"]);
}

#[gpui_kit::test]
fn the_rest_of_the_choices(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-rest", cx, |machine, _| machine.faults.no_microphone.store(true, Ordering::Relaxed));
    let folder = std::env::temp_dir().join(format!("arrodes-videos-{}", std::process::id()));
    user.presses(Slot::Home, "Settings");
    user.presses(Slot::Preferences, "Recording and export");
    user.presses(Slot::Preferences, "keys-place");
    user.presses(Slot::Preferences, "Bottom, left");
    user.presses(Slot::Preferences, "Files");
    user.presses(Slot::Preferences, "videos");
    let chosen = folder.clone();
    user.cx.simulate_path_prompt_response(move |_| Some(vec![chosen]));
    user.settle();
    user.presses(Slot::Preferences, "window-close");
    // the microphone cannot be heard: said in the frame, and the video is made all the same
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    user.presses(Slot::Done, "window-close");
    user.calls(Call::Open);
    user.presses(Slot::Home, "Open the library");
    let name = newest(&mut user);
    user.types(Slot::Library, "x");
    user.presses(Slot::Library, &name);
    user.presses(Slot::Library, "Copy");
    user.got(&["copy files mp4"]);
    user.presses(Slot::Library, "View and trim");
    assert!(user.windows().contains("Done"));
}

#[gpui_kit::test]
fn put_the_saved_moments_away_and_keep_the_card(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-hide", cx, nothing_wrong);
    user.settings(|settings| settings.replay = true);
    user.presses(Slot::Home, "Save the last moments");
    user.presses(Slot::Replay, "Hide this card");
    assert!(!user.can_press(Slot::Replay, "Hide this card"));
    user.sees(&["Home", "Replay"]);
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
    user.presses(Slot::Home, "Screen");
    user.presses(Slot::Home, "target");
    user.presses(Slot::Home, "Screen 2, 1280 × 800");
    user.presses(Slot::Home, "Record");
    user.sees(&["Bar"]);
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.sees(&["Done"]);
    user.presses(Slot::Done, "window-close");
    user.calls(Call::Open);
    user.presses(Slot::Home, "Capture");
    user.sees(&["Card"]);
    user.presses(Slot::Card, "Annotate");
    user.presses(Slot::Edit, "Done");
    user.sees(&["Card"]);
}

#[gpui_kit::test]
fn join_one_picture_after_the_other(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-join-more", cx, nothing_wrong);
    for _ in 0..2 {
        user.has_a_picture();
        user.presses(Slot::Card, "Join");
    }
    user.sees(&["Home", "Merge"]);
    assert!(user.can_press(Slot::Merge, "piece 2") && !user.can_press(Slot::Merge, "piece 3"));
}

/// Everything that is copied is answered where it was asked for, and nothing is said when it did not work.
#[gpui_kit::test]
fn every_copy_is_answered(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-answers", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    let name = newest(&mut user);
    let broken = |user: &User<'_>, broken: bool| user.machine.faults.no_clipboard.store(broken, Ordering::Relaxed);

    user.presses(Slot::Home, "Open the library");
    user.presses(Slot::Library, &name);
    broken(&user, true);
    user.presses(Slot::Library, "Copy");
    assert!(!user.can_press(Slot::Library, "toast"));
    broken(&user, false);
    user.presses(Slot::Library, "Copy");
    assert!(user.can_press(Slot::Library, "toast"));
    user.leaves(Slot::Library);
    user.waits(12);
    assert!(!user.can_press(Slot::Library, "toast"), "it goes by itself");
    user.types(Slot::Library, "escape ctrl-c");
    assert!(!user.can_press(Slot::Library, "toast"), "nothing was chosen, so nothing was copied");
    user.types(Slot::Library, "ctrl-a ctrl-c");
    assert!(user.can_press(Slot::Library, "toast"));

    user.presses(Slot::Home, "Record steps");
    user.presses(Slot::Steps, "Start");
    user.machine.elsewhere(Action::Typing);
    user.settle();
    user.presses(Slot::Steps, "Stop");
    broken(&user, true);
    user.presses(Slot::Steps, "Copy as Markdown");
    assert!(!user.can_press(Slot::Steps, "Copied"));
    broken(&user, false);
    user.presses(Slot::Steps, "Copy as Markdown");
    assert!(user.can_press(Slot::Steps, "Copied") && user.can_press(Slot::Steps, "toast"));
    user.presses(Slot::Steps, "Save as a folder");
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
    user.presses(Slot::Home, "Open the library");
    user.types(Slot::Library, "ctrl-a");
    user.presses(Slot::Library, "Move to the bin");
    assert_eq!(count(&mut user), 0);
    user.presses(Slot::Library, "Undo");
    assert_eq!(count(&mut user), 2);
    user.waits(20);
    user.got_nothing_like("bin");
    // what is thrown away just before the end of the app still goes
    let name = newest(&mut user);
    user.types(Slot::Library, "escape");
    user.presses(Slot::Library, &name);
    user.presses(Slot::Library, "Move to the bin");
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
fn drag_a_recent_thing_into_a_chat(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-drag-recent", cx, nothing_wrong);
    user.has_a_picture();
    user.presses(Slot::Card, "Close the card");
    let name = newest(&mut user);
    user.machine.did();
    user.drags_onto(Slot::Home, &name, "Capture");
    user.got(&["drag png with picture true"]);
    user.sees(&["Home"]);
}

#[gpui_kit::test]
fn a_changed_video_is_not_closed_by_accident(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-close-changed", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.presses(Slot::Done, "GIF picture");
    user.presses(Slot::Done, "window-close");
    user.sees(&["Done"]);
    user.presses(Slot::Done, "Copy and save");
    user.presses(Slot::Done, "Open the folder");
    user.presses(Slot::Done, "MP4 video");
    user.presses(Slot::Done, "window-close");
    user.presses(Slot::Done, "Close");
    user.sees(&[]);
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
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.got_nothing_like("Shutter");
    user.waits(3);
    user.got(&["sound Tick", "sound Shutter"]);
    user.presses(Slot::Edit, "Cancel");

    user.settings(|settings| settings.delay = 0);
    user.presses(Slot::Home, "Record");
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
    user.presses(Slot::Preferences, "General");
    user.presses(Slot::Preferences, "sounds");
    user.has_a_picture();
    user.got_nothing_like("sound");
}

#[gpui_kit::test]
fn a_notice_goes_by_itself_when_nobody_touches_it(cx: &mut TestAppContext) {
    let mut user =
        User::starts("uc-notice", cx, |machine, _| machine.faults.no_screenshot.store(true, Ordering::Relaxed));
    user.presses(Slot::Home, "Capture");
    user.sees(&["Home", "Notice"]);
    // the pointer lies on it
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
    for (to, shape) in
        [((700.0, 425.0), 9.0 / 16.0), ((400.0, 600.0), 1.0), ((1100.0, 240.0), 0.05), ((340.0, 240.0), 1.0)]
    {
        user.calls(Call::Deed(Deed::Picture));
        user.drags(PICK, (300.0, 200.0), to);
        user.presses(Slot::Edit, "Done");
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
    user.calls(Call::Deed(Deed::Picture));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    // "Done" without the rest that every other press takes
    user.desk.update(user.cx, |desk, cx| {
        let window = desk.windows[&Slot::Edit];
        let _ = cx.update_window(window, |_, window, cx| {
            window.dispatch_keystroke(gpui_kit::Keystroke::parse("enter").unwrap(), cx)
        });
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
    user.presses(Slot::Home, "Keep the last moments");
    user.machine.faults.no_clipboard.store(true, Ordering::Relaxed);
    user.has_a_picture();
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
    user.presses(Slot::Replay, "Close the card");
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
    user.presses(Slot::Home, "Open the library");
    let known = |user: &User<'_>| user.desk.read_with(user.cx, |desk, cx| desk.thumbs.read(cx).count());
    assert_eq!(known(&user), 60);
    assert!(user.finds(Slot::Library, "Show more").is_some());
    user.machine.did();
}

#[gpui_kit::test]
fn a_long_gif_is_warned_of(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-long-gif", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    user.presses(Slot::Done, "GIF picture");
    user.presses(Slot::Done, "Copy and save");
    user.got(&["copy files gif"]);
}

/// A video is copied only when the person presses Copy, and only then it is said.
#[gpui_kit::test]
fn a_video_is_copied_only_when_asked(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-honest", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.presses(Slot::Bar, "Start");
    user.presses(Slot::Bar, "Stop");
    assert!(user.can_press(Slot::Done, "Copy") && !user.can_press(Slot::Done, "Copied"));
    user.got_nothing_like("copy");
    user.presses(Slot::Done, "window-close");
    user.calls(Call::Open);
    user.machine.did();
    let name = newest(&mut user);
    user.presses(Slot::Home, &name);
    assert!(!user.can_press(Slot::Done, "Copied"));
    user.got_nothing_like("copy");
    user.presses(Slot::Done, "Copy");
    let did = user.machine.did();
    assert!(did.iter().any(|did| did == "copy files mp4") && !did.iter().any(|did| did.contains("export")), "{did:?}");
    assert!(user.can_press(Slot::Done, "Copied"));
    // looked at only, so it closes without a question
    user.presses(Slot::Done, "window-close");
    user.sees(&["Home"]);
}

/// It runs all the time and is felt on a slow machine, so it only runs when it was asked for since the start.
#[gpui_kit::test]
fn keeping_never_starts_by_itself(cx: &mut TestAppContext) {
    let name = "uc-keep-restart";
    {
        let mut user = User::starts(name, cx, nothing_wrong);
        user.presses(Slot::Home, "Keep the last moments");
        user.presses(Slot::Replay, "15 s");
        user.presses(Slot::Replay, "Turn on");
        user.got(&["keep 15 s"]);
        user.desk.update(user.cx, |desk, cx| {
            desk.close(Slot::Home, cx);
            desk.close(Slot::Replay, cx);
        });
        user.settle();
    }
    let mut user = User::starts_in(places_left(name), cx, nothing_wrong);
    user.got_nothing_like("keep");
    user.sees(&["Home"]);
    // how long is remembered, only not that it runs
    user.presses(Slot::Home, "Keep the last moments");
    user.presses(Slot::Replay, "Turn on");
    user.got(&["keep 15 s"]);
}

#[gpui_kit::test]
fn the_keys_everybody_knows(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-known-keys", cx, nothing_wrong);
    for done in ["ctrl-c", "ctrl-s"] {
        user.presses(Slot::Home, "Capture");
        user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
        user.types(Slot::Edit, "left ctrl-up shift-right ctrl-shift-down right down");
        user.machine.did();
        user.types(Slot::Edit, done);
        user.got(&["copy picture"]);
        user.presses(Slot::Card, "Close the card");
        user.calls(Call::Open);
    }
    user.presses(Slot::Home, "Open the library");
    user.types(Slot::Library, "delete");
    assert_eq!(count(&mut user), 2, "nothing was chosen");
    user.types(Slot::Library, "ctrl-a delete");
    assert_eq!(count(&mut user), 0);
    user.presses(Slot::Library, "Undo");
    assert_eq!(count(&mut user), 2);
}

#[gpui_kit::test]
fn a_mark_is_moved_and_taken_away(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-move-mark", cx, nothing_wrong);
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    user.presses(Slot::Edit, "Arrow");
    user.drags(Slot::Edit, (400.0, 300.0), (600.0, 300.0));
    user.presses(Slot::Edit, "Select");
    user.drags(Slot::Edit, (500.0, 300.0), (520.0, 400.0));
    user.types(Slot::Edit, "up escape");
    user.sees(&["Edit"]);
    user.clicks(Slot::Edit, (520.0, 399.0));
    user.types(Slot::Edit, "delete");
    // no mark is left, so nothing is asked
    user.types(Slot::Edit, "escape");
    assert!(!user.windows().contains("Edit"), "{:?}", user.windows());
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

/// An old picture is no new capture: it opens in a window with a title, that is closed like every other.
#[gpui_kit::test]
fn an_old_picture_opens_in_a_window(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-old-picture", cx, nothing_wrong);
    user.presses(Slot::Home, "Capture");
    user.drags(PICK, (240.0, 160.0), (1040.0, 560.0));
    assert!(!user.can_press(Slot::Edit, "window-close"), "a new one lies right where it was taken");
    user.presses(Slot::Edit, "Done");
    user.presses(Slot::Card, "Close the card");
    user.calls(Call::Open);
    let name = newest(&mut user);
    user.presses(Slot::Home, &name);
    user.sees(&["Edit", "Home"]);
    user.presses(Slot::Edit, "Arrow");
    user.presses(Slot::Edit, "Select");
    user.presses(Slot::Edit, "window-close");
    user.sees(&["Home"]);
}

/// While the file is being completed the bar says so. It does not offer to start again for the blink of an eye.
#[gpui_kit::test]
fn the_bar_says_that_the_video_is_being_saved(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-saving", cx, nothing_wrong);
    user.presses(Slot::Home, "Record");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert!(user.can_press(Slot::Bar, "Start"));
    user.presses(Slot::Bar, "Start");
    assert!(!user.can_press(Slot::Bar, "30 fps"), "it cannot be changed any more");
    // the moment in between, before anything else may go on
    user.studio.update(user.cx, |studio, cx| studio.stop_recording(cx));
    let bar = user.desk.read_with(user.cx, |desk, _| desk.windows[&Slot::Bar]);
    user.cx.update_window(bar, |_, window, cx| window.draw(cx).clear(cx)).unwrap();
    assert!(user.can_press(Slot::Bar, "Saving the video…") && !user.can_press(Slot::Bar, "Start"));
    user.settle();
    user.sees(&["Done"]);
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
    whole(&mut user, "Dừng");
    user.waits(70);
    whole(&mut user, "Dừng");
    user.presses(Slot::Bar, "Tạm dừng");
    whole(&mut user, "Dừng");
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
    user.presses(Slot::Home, "Keep the last moments");
    user.presses(Slot::Replay, "Turn on");
    user.got(&[&format!("keep 30 s of {}", size(main))]);
    let other = 1 - main;
    let name = user.studio.read_with(user.cx, |studio, _| studio.words().monitor_number(other + 1));
    user.presses(Slot::Replay, &name);
    user.got(&[&format!("keep 30 s of {}", size(other))]);
    // it has only just begun, and says so
    let title = user.studio.read_with(user.cx, |studio, _| studio.kept());
    assert_eq!(title, Some(0));
    // giving the choice up changes nothing
    user.presses(Slot::Replay, "Region");
    user.types(PICK, "escape");
    user.got_nothing_like("keep");
    user.presses(Slot::Replay, "Region");
    assert!(!user.can_press(PICK, "Record"), "only a place is asked for");
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    user.got(&["keep 30 s of 400x300"]);
    let settings = settings(&mut user);
    assert!(settings.replay_area.is_some() && settings.last_region.is_none());
    assert!(user.windows().contains("Replay") && !user.windows().contains("Edit"));
}

/// The monitor that was chosen is unplugged later: the main one takes its place.
#[gpui_kit::test]
fn the_last_moments_of_a_monitor_that_is_gone(cx: &mut TestAppContext) {
    let mut user = User::starts("uc-moments-gone", cx, nothing_wrong);
    let gone = Area { left: 9000, top: 0, width: 800, height: 600 };
    user.settings(|settings| settings.replay_area = Some(gone.into()));
    user.presses(Slot::Home, "Keep the last moments");
    user.presses(Slot::Replay, "Turn on");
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
        *user.machine.on_top.lock().unwrap() = None;
        user.waits(1);
        let bar = user.desk.read_with(user.cx, |desk, _| desk.windows[&Slot::Bar]);
        let number = isize::try_from(bar.window_id().as_u64() & 0xffff_ffff).unwrap();
        assert_eq!(*user.machine.on_top.lock().unwrap(), Some(number), "the bar comes over it again");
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
    let stands = |user: &mut User, slot: Slot| {
        let window = user.desk.read_with(user.cx, |desk, _| desk.windows[&slot]);
        let number = isize::try_from(window.window_id().as_u64() & 0xffff_ffff).unwrap();
        user.machine.places().get(&number).copied()
    };
    user.calls(Call::Deed(Deed::Picture));
    assert_eq!(stands(&mut user, PICK), Some(whole));
    // a window that nobody shows is there and cannot be seen: the picture was taken, and nothing came of it
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert_eq!(stands(&mut user, Slot::Edit), Some(whole), "the picture that was just taken is seen");
    user.presses(Slot::Edit, "Done");
    user.calls(Call::Deed(Deed::Video));
    user.drags(PICK, (300.0, 200.0), (700.0, 500.0));
    assert_eq!(stands(&mut user, Slot::Frame), Some(whole));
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
        ("edit", include_str!("../edit.rs")),
        ("card", include_str!("../card.rs")),
        ("bar", include_str!("../bar.rs")),
        ("done", include_str!("../done.rs")),
        ("merge", include_str!("../merge.rs")),
        ("steps", include_str!("../steps.rs")),
        ("library", include_str!("../library.rs")),
        ("preferences", include_str!("../preferences.rs")),
    ] {
        for (name, text) in words.all() {
            let control = ["Button::new(", "ToolButton::new(", "ActionTile::new(", "Segmented::new(", "Checkbox::new("]
                .iter()
                .flat_map(|control| code.split(control).skip(1))
                .any(|after| {
                    let end = after.char_indices().nth(220).map_or(after.len(), |(at, _)| at);
                    let head = after[..end].split(".on_click").next().unwrap_or_default();
                    head.contains(&format!("words.{name}()"))
                });
            if control && !cases.contains(&format!("\"{text}\"")) {
                missing.push(format!("{screen}: {text}"));
            }
        }
    }
    assert!(missing.is_empty(), "no use case presses {missing:#?}");
}

//! The studio with a system that only pretends, so its decisions are tested without a screen.

use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Mutex;

use arrodes_common::easel::Pen;
use arrodes_common::{Folders, SettingsFile};
use arrodes_core::camera::{
    Camera, CameraInfo, CameraMode, CameraState, Cameras, Control, ControlRange, Face, Flicker,
};
use arrodes_core::capability::{Capabilities, Support};
use arrodes_core::cue::Cue;
use arrodes_core::export::ExportPlan;
use arrodes_core::health::Health;
use arrodes_core::port::{
    Browser, Browsers, Clipboard, Files, Films, Microphone, OwnWindows, Program, Recorder, Screen, Seen, Speaker,
    TabRecording, TrayMenus, TrayState, Watcher,
};
use arrodes_core::settings::Hotkeys;
use gpui_kit::{AppContext, Entity, TestAppContext};

use super::*;

const LEFT: Area = Area { left: -100, top: 0, width: 100, height: 80 };
const MAIN: Area = Area { left: 0, top: 0, width: 200, height: 100 };

/// Everything that was asked of the pretended system.
#[derive(Default)]
pub struct Asked(Mutex<Vec<String>>);

impl Asked {
    fn note(&self, what: impl Into<String>) {
        self.0.lock().unwrap().push(what.into());
    }

    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

struct Pretend(Arc<Asked>);

impl Screen for Pretend {
    fn monitors(&self) -> Vec<Monitor> {
        let monitor = |id, area, primary| Monitor { id, area, scale: 1.0, primary };
        vec![monitor(1, LEFT, false), monitor(2, MAIN, true)]
    }

    fn windows(&self) -> Vec<Area> {
        vec![Area { left: 150, top: 50, width: 100, height: 100 }]
    }

    fn programs(&self) -> Vec<Program> {
        self.windows().into_iter().map(|area| Program { window: 7, process: 70, title: "App".into(), area }).collect()
    }

    fn capture(&self, area: Area) -> PortResult<Shot> {
        Ok(Shot { area, picture: Bitmap::filled(area.width, area.height, [1, 2, 3, 255]), pointer: None })
    }

    fn pointer(&self) -> (i32, i32) {
        (-10, 10)
    }

    fn front_title(&self) -> Option<String> {
        Some("Giỏ hàng: 2/3".into())
    }

    fn preview(&self, _: Seen, (width, height): (u32, u32)) -> Option<Bitmap> {
        Some(Bitmap::filled(width, height, [70, 60, 50, 255]))
    }
}

impl Clipboard for Pretend {
    fn put_picture(&self, picture: &Bitmap) -> PortResult<()> {
        self.0.note(format!("copy {}x{}", picture.width(), picture.height()));
        Ok(())
    }

    fn picture(&self) -> PortResult<Option<Bitmap>> {
        Ok(None)
    }

    fn put_files(&self, _: &[PathBuf]) -> PortResult<()> {
        self.0.note("copy file");
        Ok(())
    }

    fn put_text(&self, _: &str) -> PortResult<()> {
        self.0.note("copy text");
        Ok(())
    }
}

struct PretendTake(Arc<Asked>);

impl Take for PretendTake {
    fn pause(&mut self, paused: bool) {
        self.0.note(format!("pause {paused}"));
    }

    fn switch(&mut self, extras: Extras) {
        self.0.note(format!("keys {}", extras.keys));
    }

    fn has_ended(&self) -> bool {
        false
    }

    fn hide_app(&mut self, hide: bool) -> PortResult<()> {
        self.0.note(if hide { "hide the app" } else { "show the app" });
        Ok(())
    }

    fn draw_over(&mut self, drawing: Option<Arc<Bitmap>>) {
        self.0.note(if drawing.is_some() { "draw over" } else { "draw nothing" });
    }

    fn mark(&mut self) {
        self.0.note("mark");
    }

    fn show_face(&mut self, face: Option<Face>) {
        self.0.note(if face.is_some() { "show the face" } else { "no face" });
    }

    fn health(&self) -> Health {
        Health::default()
    }

    fn finish(self: Box<Self>) -> PortResult<Report> {
        self.0.note("finish");
        Ok(Report { path: "video.mp4".into(), length: Duration::from_secs(1), marks: Vec::new(), problems: Vec::new() })
    }
}

impl Recorder for Pretend {
    fn start(&self, plan: RecordPlan) -> PortResult<Box<dyn Take>> {
        self.0.note(format!("record {}x{}", plan.area.width, plan.area.height));
        Ok(Box::new(PretendTake(self.0.clone())))
    }

    fn start_to_edit(&self, plan: RecordPlan) -> PortResult<Box<dyn Take>> {
        Recorder::start(self, plan)
    }

    fn keep(&self, _: RecordPlan, _: Duration) -> PortResult<Box<dyn Replay>> {
        Err(PortError::Unsupported)
    }
}

/// A camera that shows one picture.
struct Still;

impl Camera for Still {
    fn state(&self) -> CameraState {
        CameraState::Running { mode: CameraMode { width: 64, height: 36, fps: 30 }, arriving: 30 }
    }

    fn newest(&self) -> Option<(u64, Arc<Bitmap>)> {
        Some((1, Arc::new(Bitmap::filled(64, 36, [40, 80, 160, 255]))))
    }

    fn controls(&self) -> Vec<ControlRange> {
        let range =
            |control, automatic| ControlRange { control, least: 0, most: 100, step: 1, usual: 50, now: 50, automatic };
        vec![range(Control::Brightness, None), range(Control::Focus, Some(true))]
    }

    fn set(&self, _: Control, _: Option<i32>) -> PortResult<()> {
        Ok(())
    }

    fn set_flicker(&self, _: Flicker) -> PortResult<()> {
        Ok(())
    }
}

impl Cameras for Pretend {
    fn all(&self) -> Vec<CameraInfo> {
        vec![CameraInfo { id: "one".into(), name: "HD webcam".into() }]
    }

    fn modes(&self, _: &str) -> PortResult<Vec<CameraMode>> {
        Ok(vec![CameraMode { width: 1280, height: 720, fps: 30 }, CameraMode { width: 1920, height: 1080, fps: 30 }])
    }

    fn open(&self, _: Option<&str>, _: Option<CameraMode>) -> Arc<dyn Camera> {
        Arc::new(Still)
    }
}

impl Microphone for Pretend {
    fn all(&self) -> Vec<(String, String)> {
        vec![("one".into(), "Built in".into()), ("two".into(), "USB headset".into())]
    }

    fn problem(&self, _: Option<&str>) -> Option<String> {
        None
    }
}

impl Browsers for Pretend {
    fn all(&self) -> Vec<Browser> {
        Vec::new()
    }

    fn open(&self, _: &Browser, _: &str) -> PortResult<()> {
        Err(PortError::Unsupported)
    }
}

impl TabRecording for Pretend {
    fn start(&self, _: &Browser, _: RecordPlan) -> PortResult<Box<dyn Take>> {
        Err(PortError::Unsupported)
    }
}

impl Films for Pretend {
    fn copy(&self, _: &[&Path], _: &Path) -> PortResult<Duration> {
        Err(PortError::Unsupported)
    }

    fn open(&self, _: &Path) -> PortResult<Film> {
        Ok(Film { length: Duration::from_secs(144), width: 1280, height: 720 })
    }

    fn edited_picture(&self, _: &Path, _: &Project, _: Duration, height: u32) -> PortResult<Bitmap> {
        Ok(Bitmap::filled(height * 16 / 9, height, [90, 120, 60, 255]))
    }

    fn export_edited(
        &self,
        _: &Path,
        project: &Project,
        plan: &ExportPlan,
        to: &Path,
        told: &dyn Fn(f32) -> bool,
    ) -> PortResult<()> {
        let _ = (project, plan, to, told);
        Err(PortError::Unsupported)
    }

    fn play(&self, _: &Path, _: &Project, from: Duration) -> Box<dyn Send> {
        let _ = from;
        Box::new(())
    }

    fn loudness(&self, _: &Path, count: usize) -> PortResult<Vec<f32>> {
        Ok(vec![0.4; count])
    }

    fn pictures(&self, _: &Path, moments: &[Duration], _: u32) -> PortResult<Vec<Bitmap>> {
        Ok(moments.iter().map(|_| Bitmap::filled(320, 180, [90, 120, 60, 255])).collect())
    }

    fn export(&self, _: &Path, _: &ExportPlan, _: &Path) -> PortResult<()> {
        Err(PortError::Unsupported)
    }
}

impl Watcher for Pretend {
    fn watch(&self, _: Box<dyn Fn(Action) + Send>) -> PortResult<Box<dyn Send>> {
        Ok(Box::new(()))
    }
}

impl Files for Pretend {
    fn save_picture(&self, _: &Bitmap, path: &Path) -> PortResult<()> {
        self.0.note("save");
        self.0.note(format!("name {}", path.file_name().unwrap().to_string_lossy()));
        Ok(())
    }

    fn load_picture(&self, _: &Path) -> PortResult<Bitmap> {
        Err(PortError::Unsupported)
    }

    fn show(&self, _: &Path) -> PortResult<()> {
        Ok(())
    }

    fn reveal(&self, _: &Path) -> PortResult<()> {
        Ok(())
    }

    fn discard(&self, _: &Path) -> PortResult<()> {
        Ok(())
    }

    fn drag_out(&self, _: &[PathBuf], _: Option<&Bitmap>) -> PortResult<bool> {
        Ok(false)
    }
}

impl Speaker for Pretend {
    fn play(&self, _: Cue, _: bool) {}
}

impl OwnWindows for Pretend {
    fn hide_from_capture(&self, _: isize) {}

    fn let_clicks_through(&self, _: isize, _: bool) {}

    fn place(&self, _: isize, _: Area) {}

    fn resize(&self, _: isize, _: u32, _: u32) {}

    fn show_quietly(&self, _: isize, _: Area) {}

    fn wants_motion(&self) -> bool {
        true
    }

    fn start_move(&self, _: isize) {}

    fn stand_still(&self, _: isize) {}

    fn put_on_top(&self, _: isize) {}
}

#[derive(Clone, Default)]
pub struct PretendShell(Rc<RefCell<VecDeque<Call>>>);

impl Shell for PretendShell {
    fn set_hotkeys(&mut self, _: &Hotkeys) -> Vec<Deed> {
        Vec::new()
    }

    fn set_menus(&mut self, _: TrayMenus) -> PortResult<()> {
        Ok(())
    }

    fn set_open_at_login(&mut self, _: bool) -> PortResult<()> {
        Ok(())
    }

    fn hear_escape(&mut self, _: bool) {}

    fn set_state(&mut self, _: TrayState) {}

    fn next_call(&mut self) -> Option<Call> {
        self.0.borrow_mut().pop_front()
    }
}

struct Stage {
    studio: Entity<Studio>,
    asked: Arc<Asked>,
    calls: PretendShell,
    events: Rc<RefCell<Vec<StudioEvent>>>,
}

/// A studio in a folder of its own, without a delay.
/// A system that only pretends, and notes what it is asked in `asked`.
pub fn system(asked: &Arc<Asked>) -> System {
    let pretend = Arc::new(Pretend(asked.clone()));
    let ready = Support::Ready;
    System {
        capabilities: Capabilities {
            window_capture: ready,
            wide_regions: ready,
            app_menus: ready,
            system_audio: ready,
            global_hotkeys: ready,
            input_overlay: ready,
            pointer_places: ready,
            click_places: ready,
            pointer_pictures: ready,
            own_windows: ready,
            tab_capture: ready,
            screen_drawing: ready,
        },
        screen: pretend.clone(),
        clipboard: pretend.clone(),
        cameras: pretend.clone(),
        writer: Arc::new(Pen::new("Geist", [])),
        recorder: pretend.clone(),
        microphone: pretend.clone(),
        browsers: pretend.clone(),
        tabs: pretend.clone(),
        library: Arc::new(Folders),
        settings: Arc::new(SettingsFile),
        films: pretend.clone(),
        watcher: pretend.clone(),
        files: pretend.clone(),
        own_windows: pretend.clone(),
        ring: Arc::new(arrodes_core::ring::NoEars),
        speaker: pretend,
    }
}

/// Empty folders of their own for a test.
pub fn places(name: &str) -> Places {
    let places = places_left(name);
    let _ = std::fs::remove_dir_all(places.settings.parent().unwrap());
    places
}

/// The folders as an earlier start of the app has left them.
pub fn places_left(name: &str) -> Places {
    let folder = std::env::temp_dir().join(format!("arrodes-studio-{name}-{}", std::process::id()));
    Places {
        settings: folder.join("settings.toml"),
        pictures: folder.join("pictures"),
        videos: folder.join("videos"),
        logs: folder.join("logs"),
        aside: folder.join("aside"),
        handed: folder.join("to-open.txt"),
        machine: "Test".into(),
    }
}

fn stage(name: &str, cx: &mut TestAppContext) -> Stage {
    let asked = Arc::new(Asked::default());
    let (system, places) = (system(&asked), places(name));
    let calls = PretendShell::default();
    let shell = Box::new(calls.clone());
    let studio = cx.new(|cx| Studio::new(system, shell, places, cx));
    let events = Rc::new(RefCell::new(Vec::new()));
    let heard = events.clone();
    cx.update(|cx| {
        cx.subscribe(&studio, move |_, event: &StudioEvent, _| heard.borrow_mut().push(event.clone())).detach();
        studio.update(cx, |studio, cx| studio.change_settings(|settings| settings.delay = 0, cx));
    });
    cx.run_until_parked();
    Stage { studio, asked, calls, events }
}

#[gpui_kit::test]
fn a_picked_area_is_kept_only_when_the_marks_are_done(cx: &mut TestAppContext) {
    let stage = stage("picture", cx);
    stage.studio.update(cx, |studio, cx| {
        studio.begin(Purpose::Picture, cx);
        // from the left monitor over to the main one
        studio.picked(Area { left: -20, top: 10, width: 50, height: 30 }, cx);
    });
    cx.run_until_parked();
    assert!(!stage.asked.all().iter().any(|a| a == "save" || a.starts_with("copy")), "{:?}", stage.asked.all());
    let work = stage.events.borrow().iter().find_map(|e| match e {
        StudioEvent::Captured { work, file: None, edit: true } => Some(work.clone()),
        _ => None,
    });
    let work = work.unwrap();
    stage.studio.update(cx, |studio, cx| {
        studio.copy_work(&work, cx);
        studio.save_work(&work, cx);
    });
    cx.run_until_parked();
    let asked = stage.asked.all();
    assert!(asked.contains(&"copy 50x30".to_owned()) && asked.contains(&"save".to_owned()), "{asked:?}");
}

#[gpui_kit::test]
fn the_delay_runs_after_the_choice_and_before_the_picture(cx: &mut TestAppContext) {
    let stage = stage("delay", cx);
    stage.studio.update(cx, |studio, cx| {
        studio.change_settings(|settings| settings.delay = 2, cx);
        studio.begin(Purpose::Picture, cx);
        assert!(studio.is_picking() && studio.waiting().is_none());
        studio.picked(MAIN, cx);
    });
    let captured = || stage.events.borrow().iter().any(|e| matches!(e, StudioEvent::Captured { edit: true, .. }));
    for left in [2, 1] {
        cx.run_until_parked();
        let waiting = stage.studio.read_with(cx, |studio, _| studio.waiting());
        assert_eq!(waiting, Some(Waiting { left, area: MAIN }));
        assert!(!captured());
        cx.executor().advance_clock(Duration::from_secs(1));
    }
    cx.run_until_parked();
    assert!(captured() && stage.studio.read_with(cx, |studio, _| studio.waiting().is_none()));
}

#[gpui_kit::test]
fn beginning_again_ends_the_count(cx: &mut TestAppContext) {
    let stage = stage("give-up", cx);
    stage.studio.update(cx, |studio, cx| {
        studio.change_settings(|settings| settings.delay = 2, cx);
        studio.begin(Purpose::Picture, cx);
        studio.picked(MAIN, cx);
    });
    cx.run_until_parked();
    stage.studio.update(cx, |studio, cx| studio.begin(Purpose::Picture, cx));
    cx.executor().advance_clock(Duration::from_secs(3));
    cx.run_until_parked();
    assert!(!stage.events.borrow().iter().any(|e| matches!(e, StudioEvent::Captured { .. })));
}

#[gpui_kit::test]
fn a_picture_can_be_taken_while_a_video_is_recorded(cx: &mut TestAppContext) {
    let stage = stage("both", cx);
    stage.studio.update(cx, |studio, cx| {
        studio.begin(Purpose::Video, cx);
        studio.picked(MAIN, cx);
        studio.begin(Purpose::Picture, cx);
        assert!(!studio.is_picking(), "a recording that waits for its start comes first");
        studio.start_recording(cx);
    });
    cx.run_until_parked();
    stage.studio.update(cx, |studio, cx| {
        studio.begin(Purpose::Picture, cx);
        assert!(!studio.is_picking(), "the picking screen would stand in the way of the work that is recorded");
        assert!(studio.session().recorded(Instant::now()).is_some());
    });
    cx.run_until_parked();
    let events = stage.events.borrow();
    let taken = events.iter().find_map(|e| match e {
        StudioEvent::Captured { work, .. } => Some(work.kept()),
        _ => None,
    });
    assert_eq!(taken.map(|frame| (frame.width, frame.height)), Some((MAIN.width, MAIN.height)));
}

#[gpui_kit::test]
fn a_video_with_a_delay_starts_by_itself(cx: &mut TestAppContext) {
    let stage = stage("video-delay", cx);
    stage.studio.update(cx, |studio, cx| {
        studio.change_settings(|settings| settings.delay = 5, cx);
        studio.begin(Purpose::Video, cx);
        studio.picked(MAIN, cx);
        assert_eq!(studio.session().countdown(Instant::now()), Some(5));
    });
}

#[gpui_kit::test]
fn a_click_takes_the_window_cut_to_its_monitor(cx: &mut TestAppContext) {
    let stage = stage("window", cx);
    stage.studio.update(cx, |studio, cx| studio.begin(Purpose::Picture, cx));
    let events = stage.events.borrow();
    let picking = events.iter().find_map(|e| match e {
        StudioEvent::PickingStarted(picking) => Some(picking),
        _ => None,
    });
    let picking = picking.unwrap();
    assert_eq!(picking.frame_at((160, 60)), Some(Area { left: 150, top: 50, width: 50, height: 50 }));
    assert_eq!(picking.frame_at((-50, 5)), Some(LEFT));
    assert_eq!(picking.frame_at((900, 900)), None);
}

#[gpui_kit::test]
fn a_video_over_two_monitors_is_whole(cx: &mut TestAppContext) {
    let stage = stage("video", cx);
    stage.studio.update(cx, |studio, cx| {
        studio.begin(Purpose::Video, cx);
        studio.picked(Area { left: -20, top: 0, width: 100, height: 50 }, cx);
        studio.start_recording(cx);
    });
    cx.run_until_parked();
    assert!(stage.asked.all().contains(&"record 100x50".to_owned()), "{:?}", stage.asked.all());
}

#[gpui_kit::test]
fn a_recording_is_paused_switched_and_finished(cx: &mut TestAppContext) {
    let stage = stage("life", cx);
    stage.studio.update(cx, |studio, cx| {
        studio.begin(Purpose::Video, cx);
        studio.picked(MAIN, cx);
        studio.start_recording(cx);
    });
    cx.run_until_parked();
    stage.studio.update(cx, |studio, cx| {
        studio.toggle_pause(cx);
        studio.perform(Deed::HideKeys, cx);
        studio.perform(Deed::Video, cx);
    });
    cx.run_until_parked();
    let asked = stage.asked.all();
    let order: Vec<&str> = asked.iter().map(String::as_str).filter(|a| !a.starts_with("record")).collect();
    assert_eq!(order, ["pause false", "no face", "pause true", "keys false", "finish"]);
    assert!(stage.studio.read_with(cx, |studio, _| studio.session().is_idle() && studio.plan().is_none()));
}

#[gpui_kit::test]
fn a_recording_stopped_while_it_opens_is_still_closed(cx: &mut TestAppContext) {
    let stage = stage("early", cx);
    stage.studio.update(cx, |studio, cx| {
        studio.begin(Purpose::Video, cx);
        studio.picked(MAIN, cx);
        studio.start_recording(cx);
        studio.stop_recording(cx);
    });
    cx.run_until_parked();
    assert!(stage.asked.all().contains(&"finish".to_owned()), "{:?}", stage.asked.all());
}

#[gpui_kit::test]
fn a_known_target_needs_no_picking(cx: &mut TestAppContext) {
    let stage = stage("target", cx);
    stage.studio.update(cx, |studio, cx| {
        studio.change_settings(|settings| settings.after_picture = AfterPicture::Save, cx);
        studio.set_source(Purpose::Picture, Source::Monitor, cx);
        studio.set_target(Target::Monitor(1), cx);
        studio.begin(Purpose::Picture, cx);
        studio.set_target(Target::Everything, cx);
        studio.begin(Purpose::Picture, cx);
    });
    cx.run_until_parked();
    let (asked, events) = (stage.asked.all(), stage.events.borrow());
    assert!(!asked.iter().any(|a| a.starts_with("copy")), "nobody asked for a copy: {asked:?}");
    let names: HashSet<&String> = asked.iter().filter(|a| a.starts_with("name ")).collect();
    assert_eq!(names.len(), 2, "two pictures in one second are two files: {asked:?}");
    assert!(!events.iter().any(|e| matches!(e, StudioEvent::PickingStarted(_))));
}

#[gpui_kit::test]
fn a_file_can_be_named_after_the_window(cx: &mut TestAppContext) {
    let stage = stage("name", cx);
    stage.studio.update(cx, |studio, cx| {
        studio.change_settings(
            |settings| (settings.naming, settings.after_picture) = (Naming::WindowAndTime, AfterPicture::Save),
            cx,
        );
        studio.set_source(Purpose::Picture, Source::Monitor, cx);
        studio.set_target(Target::Monitor(2), cx);
        studio.begin(Purpose::Picture, cx);
    });
    cx.run_until_parked();
    let asked = stage.asked.all();
    assert!(asked.iter().any(|a| a.starts_with("name Giỏ hàng- 2-3 ") && a.contains(".png")), "{asked:?}");
}

#[gpui_kit::test]
fn hotkeys_and_the_tray_reach_the_studio(cx: &mut TestAppContext) {
    let stage = stage("calls", cx);
    stage.calls.0.borrow_mut().extend([Call::Deed(Deed::Picture), Call::Open]);
    cx.executor().advance_clock(POLL);
    cx.run_until_parked();
    let events = stage.events.borrow();
    assert!(events.iter().any(|e| matches!(e, StudioEvent::PickingStarted(_))));
    assert!(events.iter().any(|e| matches!(e, StudioEvent::OpenRequested)));
}

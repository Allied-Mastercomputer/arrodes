//! A machine that only pretends: a desktop, a clipboard, a disk, sound and cameras. It notes everything it is asked for and
//! can be made to fail, so whole use cases are walked through without Windows.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arrodes_common::easel::Pen;
use arrodes_common::{Folders, SettingsFile};
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::{
    Camera, CameraInfo, CameraMode, CameraState, Cameras, Control, ControlRange, Face, Flicker,
};
use arrodes_core::capability::{Capabilities, Support};
use arrodes_core::cue::Cue;
use arrodes_core::drawing::work::Work;
use arrodes_core::export::ExportPlan;
use arrodes_core::health::Health;
use arrodes_core::library::Entry;
use arrodes_core::port::{
    Browser, Browsers, Call, Clipboard, Extras, Files, Film, Films, Microphone, Monitor, OwnWindows, PortError,
    PortResult, Program, RecordPlan, Recorder, Replay, Report, Screen, Seen, Shell, Shot, Speaker, System,
    TabRecording, Take, TrayMenus, TrayState, Watcher,
};
use arrodes_core::project::{Project, SCREEN};
use arrodes_core::repository::LibraryRepository;
use arrodes_core::ring::{Beck, RingEar, RingEars};
use arrodes_core::settings::{Deed, Held, Hotkeys};
use arrodes_core::steps::Action;

use super::tests::{Desktop, MONITOR, REGION};

type Tell = Box<dyn Fn(Action) + Send>;

/// What can go wrong with it.
#[derive(Default)]
pub struct Faults {
    /// Another program has the keys of the ring.
    pub ring_taken: AtomicBool,
    pub no_microphone: AtomicBool,
    pub disk_full: AtomicBool,
    pub no_recording: AtomicBool,
    pub no_screenshot: AtomicBool,
    /// The recording ends by itself, as when its monitor is unplugged.
    pub recording_dies: AtomicBool,
    pub unreadable: AtomicBool,
    pub no_clipboard: AtomicBool,
    pub no_hooks: AtomicBool,
}

type Beckon = Box<dyn Fn(Beck) + Send>;

#[derive(Default)]
pub struct Machine {
    did: Mutex<Vec<String>>,
    tell: Mutex<Option<Tell>>,
    /// What another program has put on the clipboard, and how often.
    pub copied_elsewhere: Mutex<(u32, Option<Bitmap>)>,
    /// Who wants to hear the keys of the ring.
    beckon: Mutex<Option<Beckon>>,
    /// Whether the ring can be called here. Its windows are there all the time, which most tests know nothing of.
    pub rings: AtomicBool,
    /// Whether there is a line on the edge of the screen here.
    pub edges: AtomicBool,
    pub faults: Faults,
    /// How a running recording is doing.
    pub health: Mutex<Health>,
    pub two_monitors: AtomicBool,
    /// The title of the window in front.
    pub front: Mutex<Option<String>>,
    /// Whether the mouse pointer is seen in pictures.
    pub pointer: AtomicBool,
    /// What a trial of an edited video says; zero on a machine that cannot try.
    pub weighs: AtomicU64,
    /// Whether another program takes what is dragged to it.
    pub taken: AtomicBool,
    /// The person has switched animations off.
    pub calm: AtomicBool,
    /// Whether videos are small and slow: 720 lines, and 24 pictures a second.
    pub small: AtomicBool,
    /// Whether the windows of the app are kept out of a recording now.
    pub kept_out: AtomicBool,
    /// The windows that are there and not seen yet, and those that were veiled at any time.
    pub veiled: Mutex<(HashSet<isize>, usize)>,
    /// How many of them there were when the screen was looked at last.
    pub veiled_in_shot: AtomicUsize,
    /// How long videos are; the usual length when zero.
    pub seconds: AtomicU64,
    /// Where the pointer is on the desktop; somewhere in the middle when nobody says.
    pub pointed: Mutex<Option<(i32, i32)>>,
    /// How large every video is; 0 for as large as its file.
    pub bytes: AtomicU64,
    /// What a recording has to say about itself in the end.
    pub problems: Mutex<Vec<String>>,
    /// The title bars the system draws, by the number of their window, and whether each is dark.
    pub bars: Mutex<HashMap<isize, bool>>,
    places: Mutex<HashMap<isize, Area>>,
    placed_last: Mutex<Option<Area>>,
    /// The window that was put over every other one last; whoever presses a window clears it.
    pub on_top: Mutex<Vec<isize>>,
    /// The windows that were brought in front of the ordinary ones, in that order.
    pub forward: Mutex<Vec<isize>>,
}

fn is(flag: &AtomicBool) -> bool {
    flag.load(Ordering::Relaxed)
}

impl Machine {
    fn note(&self, what: impl Into<String>) {
        self.did.lock().unwrap().push(what.into());
    }

    /// What it was asked for since the last time.
    pub fn did(&self) -> Vec<String> {
        std::mem::take(&mut *self.did.lock().unwrap())
    }

    /// Where it has put the window it placed last.
    pub fn placed_last(&self) -> Option<Area> {
        *self.placed_last.lock().unwrap()
    }

    /// Where the app has put its windows last, by their numbers.
    pub fn places(&self) -> HashMap<isize, Area> {
        self.places.lock().unwrap().clone()
    }

    /// The person does something in another program.
    /// The hand does something with the ring.
    pub fn beckons(&self, beck: Beck) {
        self.beckon.lock().unwrap().as_ref().expect("nobody hears the ring")(beck);
    }

    pub fn elsewhere(&self, action: Action) {
        if let Some(tell) = &*self.tell.lock().unwrap() {
            tell(action);
        }
    }

    fn write(&self, path: &Path) -> PortResult<()> {
        if is(&self.faults.disk_full) {
            return Err(PortError::failed("file", "the disk is full"));
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "made by a test").unwrap();
        Ok(())
    }

    pub fn system(self: &Arc<Self>) -> System {
        let (all, ready) = (Arc::new(Parts(self.clone())), Support::Ready);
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
            screen: all.clone(),
            clipboard: all.clone(),
            cameras: all.clone(),
            writer: Arc::new(Pen::new("Geist", [])),
            recorder: all.clone(),
            microphone: all.clone(),
            browsers: all.clone(),
            tabs: all.clone(),
            library: all.clone(),
            settings: Arc::new(SettingsFile),
            films: all.clone(),
            watcher: all.clone(),
            files: all.clone(),
            own_windows: all.clone(),
            ring: all.clone(),
            speaker: all,
        }
    }
}

fn names(paths: &[PathBuf]) -> String {
    let kinds = paths.iter().map(|path| path.extension().unwrap_or_default().to_string_lossy().into_owned());
    kinds.collect::<Vec<_>>().join(" ")
}

struct Parts(Arc<Machine>);

impl Parts {
    fn can_copy(&self) -> PortResult<()> {
        if is(&self.0.faults.no_clipboard) {
            return Err(PortError::failed("clipboard", "busy"));
        }
        Ok(())
    }
}

impl Screen for Parts {
    fn monitors(&self) -> Vec<Monitor> {
        let right = Area { left: MONITOR.area.width.cast_signed(), ..MONITOR.area };
        let second = Monitor { id: 2, area: right, primary: false, ..MONITOR };
        if is(&self.0.two_monitors) {
            vec![MONITOR, second]
        } else {
            vec![MONITOR]
        }
    }

    fn windows(&self) -> Vec<Area> {
        vec![REGION]
    }

    fn programs(&self) -> Vec<Program> {
        self.windows().into_iter().map(|area| Program { window: 7, process: 70, title: "App".into(), area }).collect()
    }

    fn capture(&self, area: Area) -> PortResult<Shot> {
        if is(&self.0.faults.no_screenshot) {
            return Err(PortError::failed("screenshot", "refused"));
        }
        self.0.note("look");
        self.0.veiled_in_shot.store(self.0.veiled.lock().unwrap().0.len(), Ordering::Relaxed);
        let picture = Bitmap::filled(area.width, area.height, [9, 9, 9, 255]);
        let pointer = is(&self.0.pointer).then(|| (Bitmap::filled(16, 16, [255; 4]), (420, 300)));
        Ok(Shot { area, picture, pointer })
    }

    fn pointer(&self) -> (i32, i32) {
        self.0.pointed.lock().unwrap().unwrap_or((420, 300))
    }

    fn front_title(&self) -> Option<String> {
        self.0.front.lock().unwrap().clone()
    }

    fn preview(&self, _: Seen, (width, height): (u32, u32)) -> Option<Bitmap> {
        Some(Bitmap::filled(width, height, [70, 60, 50, 255]))
    }
}

impl Clipboard for Parts {
    fn put_picture(&self, picture: &Bitmap) -> PortResult<()> {
        self.can_copy()?;
        self.0.note(format!("copy picture {}x{}", picture.width(), picture.height()));
        Ok(())
    }

    fn picture(&self) -> PortResult<Option<Bitmap>> {
        Ok(self.0.copied_elsewhere.lock().unwrap().1.clone())
    }

    fn turn(&self) -> Option<u32> {
        Some(self.0.copied_elsewhere.lock().unwrap().0)
    }

    fn put_files(&self, paths: &[PathBuf]) -> PortResult<()> {
        self.can_copy()?;
        self.0.note(format!("copy files {}", names(paths)));
        Ok(())
    }

    fn put_text(&self, text: &str) -> PortResult<()> {
        self.can_copy()?;
        self.0.note(format!("copy text {text}"));
        Ok(())
    }
}

struct Recording(Arc<Machine>, PathBuf);

impl Take for Recording {
    fn pause(&mut self, paused: bool) {
        self.0.note(if paused { "pause" } else { "go on" });
    }

    fn switch(&mut self, extras: Extras) {
        self.0.note(format!("switch microphone {} keys {}", extras.microphone, extras.keys));
    }

    fn has_ended(&self) -> bool {
        is(&self.0.faults.recording_dies)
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
        *self.0.health.lock().unwrap()
    }

    fn finish(self: Box<Self>) -> PortResult<Report> {
        self.0.note("finish");
        if !self.1.is_dir() {
            self.0.write(&self.1)?;
        }
        Ok(Report {
            path: self.1,
            length: Duration::from_secs(144),
            marks: Vec::new(),
            problems: self.0.problems.lock().unwrap().clone(),
        })
    }
}

struct Keeping(Arc<Machine>);

impl Replay for Keeping {
    fn save(&mut self, length: Duration, to: &Path) -> PortResult<Report> {
        self.0.note(format!("save the last {} s", length.as_secs()));
        self.0.write(to)?;
        Ok(Report { path: to.to_owned(), length, marks: Vec::new(), problems: Vec::new() })
    }
}

impl Recorder for Parts {
    fn start(&self, plan: RecordPlan) -> PortResult<Box<dyn Take>> {
        if is(&self.0.faults.no_recording) {
            return Err(PortError::failed("screen capture", "refused"));
        }
        if let Some(app) = plan.app {
            self.0.note(format!(
                "app {} part {:?} own sound {}",
                app.window,
                app.part.in_window((800, 420)),
                app.own_sound
            ));
        }
        self.0.note(format!(
            "record {}x{} microphone {} {} fps with {}",
            plan.area.width,
            plan.area.height,
            plan.extras.microphone,
            plan.fps,
            plan.microphone.as_deref().unwrap_or("the usual one")
        ));
        Ok(Box::new(Recording(self.0.clone(), plan.path)))
    }

    fn start_to_edit(&self, plan: RecordPlan) -> PortResult<Box<dyn Take>> {
        self.0.note("record to edit");
        let project = Project::new(plan.area.width, plan.area.height, plan.fps, 144_000);
        Folders.save_text(&Project::file(&plan.path), &project.to_text())?;
        self.0.write(&plan.path.join(SCREEN))?;
        Ok(Box::new(Recording(self.0.clone(), plan.path)))
    }

    fn keep(&self, plan: RecordPlan, keep: Duration) -> PortResult<Box<dyn Replay>> {
        self.0.note(format!(
            "keep {} s of {}x{} at {}",
            keep.as_secs(),
            plan.area.width,
            plan.area.height,
            plan.area.left
        ));
        Ok(Box::new(Keeping(self.0.clone())))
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

impl Cameras for Parts {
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

impl Microphone for Parts {
    fn all(&self) -> Vec<(String, String)> {
        vec![("one".into(), "Built in".into()), ("two".into(), "USB headset".into())]
    }

    fn problem(&self, _: Option<&str>) -> Option<String> {
        is(&self.0.faults.no_microphone).then(|| "none".to_owned())
    }
}

impl Browsers for Parts {
    fn all(&self) -> Vec<Browser> {
        vec![Browser { name: "Chrome", program: "chrome.exe".into(), windows: vec!["Shop".into()] }]
    }

    fn open(&self, browser: &Browser, _: &str) -> PortResult<()> {
        self.0.note(format!("open {}", browser.name));
        Ok(())
    }
}

impl TabRecording for Parts {
    fn start(&self, browser: &Browser, plan: RecordPlan) -> PortResult<Box<dyn Take>> {
        self.0.note(format!("record a tab of {}", browser.name));
        Ok(Box::new(Recording(self.0.clone(), plan.path)))
    }
}

/// Real files in the folders of a test, on a disk with as much room as the test wants.
impl LibraryRepository for Parts {
    fn make_folder(&self, folder: &Path) -> PortResult<()> {
        Folders.make_folder(folder)
    }

    fn copy_folder(&self, from: &Path, to: &Path) -> PortResult<()> {
        self.0.note("copy a folder");
        Folders.copy_folder(from, to)
    }

    fn all(&self, folders: &[PathBuf]) -> Vec<Entry> {
        Folders.all(folders)
    }

    fn cut_off(&self, folder: &Path) -> Vec<PathBuf> {
        Folders.cut_off(folder)
    }

    fn free_path(&self, folder: &Path, name: &str, extension: &str) -> PathBuf {
        Folders.free_path(folder, name, extension)
    }

    fn read_text(&self, path: &Path) -> PortResult<String> {
        Folders.read_text(path)
    }

    fn save_text(&self, path: &Path, text: &str) -> PortResult<()> {
        Folders.save_text(path, text)
    }

    fn remove(&self, path: &Path) -> PortResult<()> {
        Folders.remove(path)
    }

    fn rename(&self, path: &Path, name: &str) -> PortResult<PathBuf> {
        self.0.note("rename");
        Folders.rename(path, name)
    }

    fn size(&self, path: &Path) -> u64 {
        match self.0.bytes.load(Ordering::Relaxed) {
            bytes if bytes > 0 && path.extension().is_some_and(|kind| kind == "mp4") => bytes,
            _ => Folders.size(path),
        }
    }

    fn count(&self, folder: &Path) -> usize {
        Folders.count(folder)
    }

    fn free(&self, _: &Path) -> Option<u64> {
        self.0.health.lock().unwrap().free
    }
}

impl Films for Parts {
    fn weigh_edited(&self, _: &Path, _: &Project, plan: &ExportPlan, goes_on: &dyn Fn() -> bool) -> PortResult<u64> {
        match self.0.weighs.load(Ordering::Relaxed) {
            bytes if bytes > 0 && goes_on() => {
                self.0.note(format!("weigh at {}p {} fps", plan.quality.max_height, plan.quality.fps));
                Ok(bytes)
            }
            _ => Err(PortError::Unsupported),
        }
    }

    fn copy(&self, parts: &[&Path], to: &Path) -> PortResult<Duration> {
        self.0.note("rescue a video");
        if parts.iter().all(|part| std::fs::read(part).is_ok_and(|bytes| bytes == b"whole")) {
            self.0.write(to)?;
            return Ok(Duration::from_secs(60));
        }
        Err(PortError::failed("video file", "nothing in it"))
    }

    fn open(&self, _: &Path) -> PortResult<Film> {
        if is(&self.0.faults.unreadable) {
            return Err(PortError::failed("video", "damaged"));
        }
        let seconds = match self.0.seconds.load(Ordering::Relaxed) {
            0 => 144,
            seconds => seconds,
        };
        let (width, height) = if is(&self.0.small) { (1280, 720) } else { (1920, 1080) };
        Ok(Film { length: Duration::from_secs(seconds), width, height })
    }

    fn rate(&self, _: &Path) -> Option<u32> {
        is(&self.0.small).then_some(24)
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
        let _ = told(0.5);
        self.0.note(format!(
            "export {} clips at {}p {} fps",
            project.edit.clips.len(),
            plan.quality.max_height,
            plan.quality.fps
        ));
        self.0.write(to)
    }

    fn play(&self, _: &Path, _: &Project, from: Duration) -> Box<dyn Send> {
        self.0.note(format!("play from {} s", from.as_secs()));
        Box::new(())
    }

    fn loudness(&self, _: &Path, count: usize) -> PortResult<Vec<f32>> {
        Ok(vec![0.4; count])
    }

    fn pictures(&self, _: &Path, moments: &[Duration], _: u32) -> PortResult<Vec<Bitmap>> {
        Ok(moments.iter().map(|_| Bitmap::filled(320, 180, [90, 120, 60, 255])).collect())
    }

    fn export(&self, _: &Path, plan: &ExportPlan, to: &Path) -> PortResult<()> {
        let (quality, seconds) = (plan.quality, plan.cut.length().as_secs());
        self.0.note(format!("export {}p {} fps {seconds} s", quality.max_height, quality.fps));
        self.0.write(to)
    }
}

impl RingEars for Parts {
    fn listen(&self, keys: &str, _: bool, tell: Box<dyn Fn(Beck) + Send>) -> PortResult<Box<dyn RingEar>> {
        if is(&self.0.faults.ring_taken) {
            return Err(PortError::failed("the ring", "another program has its keys"));
        }
        assert_ne!(keys, "");
        *self.0.beckon.lock().unwrap() = Some(tell);
        Ok(Box::new(Listening(self.0.clone())))
    }

    fn hears(&self) -> bool {
        is(&self.0.rings)
    }
}

struct Listening(Arc<Machine>);

impl RingEar for Listening {
    fn rest(&self) {
        self.0.note("the ring rests");
    }

    fn call(&self) {
        let (at, since) = ((420, 300), std::time::Instant::now());
        self.0.beckons(Beck::Called { at, since, beyond: false });
        self.0.beckons(Beck::LetGo { at, since });
    }
}

impl Watcher for Parts {
    fn watch(&self, tell: Tell) -> PortResult<Box<dyn Send>> {
        if is(&self.0.faults.no_hooks) {
            return Err(PortError::failed("mouse and keys", "refused"));
        }
        *self.0.tell.lock().unwrap() = Some(tell);
        self.0.note("watch");
        Ok(Box::new(Watching(self.0.clone())))
    }
}

struct Watching(Arc<Machine>);

impl Drop for Watching {
    fn drop(&mut self) {
        *self.0.tell.lock().unwrap() = None;
        self.0.note("watch no more");
    }
}

impl Files for Parts {
    fn save_picture(&self, _: &Bitmap, path: &Path) -> PortResult<()> {
        self.0.write(path)?;
        self.0.note("save picture");
        Ok(())
    }

    fn load_picture(&self, _: &Path) -> PortResult<Bitmap> {
        if is(&self.0.faults.unreadable) {
            return Err(PortError::failed("picture file", "damaged"));
        }
        Ok(Desktop::whole().picture)
    }

    fn save_layers(&self, work: &Work, path: &Path) -> PortResult<()> {
        arrodes_common::layers::save(work, path, &Pen::new("Geist", []))
    }

    fn load_layers(&self, path: &Path) -> PortResult<Work> {
        arrodes_common::layers::load(path)
    }

    fn show(&self, path: &Path) -> PortResult<()> {
        self.0.note(format!("show {}", path.file_name().unwrap().to_string_lossy()));
        Ok(())
    }

    fn reveal(&self, path: &Path) -> PortResult<()> {
        self.0.note(format!("reveal {}", path.extension().unwrap().to_string_lossy()));
        Ok(())
    }

    fn discard(&self, path: &Path) -> PortResult<()> {
        self.0.note("bin");
        let gone = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
        gone.map_err(|e| PortError::failed("bin", e))
    }

    fn drag_out(&self, paths: &[PathBuf], picture: Option<&Bitmap>) -> PortResult<bool> {
        self.0.note(format!("drag {} with picture {}", names(paths), picture.is_some()));
        Ok(is(&self.0.taken))
    }
}

impl Speaker for Parts {
    fn play(&self, cue: Cue, wait: bool) {
        self.0.note(format!("sound {cue:?}{}", if wait { " to its end" } else { "" }));
    }
}

impl OwnWindows for Parts {
    fn hide_from_capture(&self, _: isize) {}

    fn set_recorded(&self, records: bool) {
        self.0.kept_out.store(records, Ordering::Relaxed);
    }

    fn veil(&self, window: isize, veiled: bool) {
        let mut now = self.0.veiled.lock().unwrap();
        if veiled {
            now.0.insert(window);
            now.1 += 1;
        } else {
            now.0.remove(&window);
        }
    }

    fn waits_unseen(&self) -> bool {
        is(&self.0.edges)
    }

    fn stays_out_of_pictures(&self) -> bool {
        true
    }

    fn let_clicks_through(&self, _: isize, _: bool) {}

    fn place(&self, window: isize, area: Area) {
        self.0.places.lock().unwrap().insert(window, area);
        *self.0.placed_last.lock().unwrap() = Some(area);
    }

    fn resize(&self, _: isize, _: u32, _: u32) {}

    fn show_quietly(&self, window: isize, area: Area) {
        self.place(window, area);
    }

    fn wants_motion(&self) -> bool {
        !is(&self.0.calm)
    }

    fn start_move(&self, _: isize) {
        self.0.note("move the window");
    }

    fn stand_still(&self, _: isize) {}

    fn shade_title_bar(&self, window: isize, dark: bool) {
        self.0.bars.lock().unwrap().insert(window, dark);
    }

    fn bring_forward(&self, window: isize) {
        self.0.forward.lock().unwrap().push(window);
    }

    fn put_on_top(&self, window: isize) {
        self.0.on_top.lock().unwrap().push(window);
    }
}

/// Hotkeys and the tray, pressed by the test.
#[derive(Clone, Default)]
pub struct Tray {
    calls: Rc<RefCell<VecDeque<Call>>>,
    /// Hotkeys that another program holds.
    pub refused: Rc<RefCell<Vec<Deed>>>,
    /// Whether the app asked for Escape from everywhere.
    pub escape: Rc<Cell<bool>>,
    /// Keys that no window is told of.
    pub typed: Rc<RefCell<VecDeque<(Held, &'static str)>>>,
    /// Whether the system opens a snipping tool of its own with Print Screen.
    pub snips: Rc<Cell<bool>>,
}

impl Tray {
    pub fn call(&self, call: Call) {
        self.calls.borrow_mut().push_back(call);
    }
}

impl Shell for Tray {
    fn typed_key(&mut self) -> Option<(Held, &'static str)> {
        self.typed.borrow_mut().pop_front()
    }

    fn has_print_screen_itself(&self) -> bool {
        self.snips.get()
    }

    fn take_print_screen(&mut self, take: bool) -> PortResult<()> {
        self.snips.set(!take);
        Ok(())
    }

    fn set_hotkeys(&mut self, _: &Hotkeys) -> Vec<Deed> {
        self.refused.borrow().clone()
    }

    fn set_menus(&mut self, _: TrayMenus) -> PortResult<()> {
        Ok(())
    }

    fn set_open_at_login(&mut self, _: bool) -> PortResult<()> {
        Ok(())
    }

    fn hear_escape(&mut self, hear: bool) {
        self.escape.set(hear);
    }

    fn set_state(&mut self, _: TrayState) {}

    fn next_call(&mut self) -> Option<Call> {
        self.calls.borrow_mut().pop_front()
    }
}

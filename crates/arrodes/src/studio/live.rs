//! What is chosen to be recorded, and what can be done while it is recorded: the face, drawing on the screen, marked moments, and
//! the app that is put out of sight.

use std::sync::Arc;

use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::{Camera, CameraInfo, CameraState, Control, Face, Flicker};
use arrodes_core::part::Part;
use arrodes_core::port::{Browser, Host, Monitor, PortError, Program, RecordPlan, Seen};
use arrodes_core::settings::{AppSound, CameraTuning, FaceSettings, Settings, Source};
use gpui_kit::Context;

use super::{Notice, Purpose, Studio, StudioEvent};

/// What was chosen in the window for it.
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    Monitor(Monitor),
    App {
        program: Program,
        /// Only this part of it, in pixels of the desktop.
        part: Option<Area>,
        /// It goes out of sight when the recording begins.
        hide: bool,
    },
    /// The browser asks which of its tabs.
    Tab(Browser),
    /// It is drawn on the screen.
    Region,
}

/// Where the face stands in a video of this size. It is never cut off at an edge.
#[must_use]
pub fn face_in(video: (u32, u32), face: &FaceSettings) -> Area {
    let part = |of: u32, thousandths: u32| u32::try_from(u64::from(of) * u64::from(thousandths) / 1000).unwrap_or(of);
    let width = part(video.0, face.width).clamp(16.min(video.0), video.0);
    let height = face.look.shape.height(width).min(video.1);
    let along = |of: u32, middle: u32, length: u32| {
        let begin = i64::from(part(of, middle)) - i64::from(length / 2);
        i32::try_from(begin.clamp(0, i64::from(of - length))).unwrap_or_default()
    };
    Area { left: along(video.0, face.across, width), top: along(video.1, face.down, height), width, height }
}

/// The camera that is open, and whether what was set for it has reached it.
#[derive(Default)]
pub(super) struct Eye {
    camera: Option<Arc<dyn Camera>>,
    tuned: bool,
    /// Screens that show it. It stays open for them although nothing is recorded.
    watched: usize,
    told: Option<CameraState>,
}

impl Studio {
    // ---- what is recorded ----

    /// Begins to record what was chosen, after the count when one is set.
    pub fn record(&mut self, choice: Choice, cx: &mut Context<'_, Self>) {
        if self.recording.plan.is_some() {
            return;
        }
        self.front = self.system.screen.front_title();
        let monitors = self.system.screen.monitors();
        let main = monitors.iter().find(|monitor| monitor.primary).or(monitors.first()).copied();
        let plan = match choice {
            Choice::Region => {
                self.settings.source = Source::Region;
                self.begin(Purpose::Video, cx);
                return;
            }
            Choice::Monitor(monitor) => Some(self.plan_for(monitor, monitor.area, 0)),
            Choice::App { program, part, hide } => {
                self.recording.hide = hide;
                let seen = |m: &&Monitor| program.area.within(m.area).map_or(0, |part| part.width * part.height);
                let monitor = monitors.iter().max_by_key(seen).copied().or(main);
                let area = part.unwrap_or(program.area);
                monitor.zip(Part::new(area, program.area)).map(|(monitor, part)| {
                    let own_sound = self.settings.app_sound == AppSound::ThisApp;
                    let host =
                        Host { window: program.window, process: program.process, frame: program.area, part, own_sound };
                    RecordPlan { app: Some(host), ..self.plan_for(monitor, area, 0) }
                })
            }
            Choice::Tab(browser) => {
                self.recording.browser = Some(browser);
                main.map(|monitor| self.plan_for(monitor, monitor.area, 0))
            }
        };
        let Some(plan) = plan else {
            self.recording = super::Recording::default();
            Self::report::<()>(Err(PortError::EmptyArea), cx);
            return;
        };
        self.recording.plan = Some(plan);
        self.check_microphone(cx);
        cx.emit(StudioEvent::RecordingChanged);
        // the browser asks for the tab first, and the recording begins with the answer
        let count = if self.recording.browser.is_some() { 0 } else { self.settings.delay };
        self.count_down(count, cx);
    }

    /// Whether the tab of a browser is recorded, which has no frame on the screen.
    #[must_use]
    pub fn records_tab(&self) -> bool {
        self.recording.browser.is_some()
    }

    /// Whether the person still has to choose the tab in the browser.
    #[must_use]
    pub fn chooses_tab(&self) -> bool {
        self.recording.take.as_ref().is_some_and(|take| take.health().choosing)
    }

    /// The app that is recorded, for its small picture.
    #[must_use]
    pub fn recorded_app(&self) -> Option<Seen> {
        self.recording.plan.as_ref()?.app.map(|app| Seen::Window(app.window))
    }

    #[must_use]
    pub fn is_app_hidden(&self) -> bool {
        self.recording.hidden
    }

    /// Puts the recorded app out of sight, or brings it back.
    pub fn hide_app(&mut self, hide: bool, cx: &mut Context<'_, Self>) {
        let Some(take) = self.recording.take.as_mut() else { return };
        let done = take.hide_app(hide);
        if Self::report(done, cx).is_some() {
            self.recording.hidden = hide;
            cx.emit(StudioEvent::RecordingChanged);
        }
    }

    /// Marks this moment, to find it again when the video is cut.
    pub fn mark_moment(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(take) = self.recording.take.as_mut() {
            take.mark();
            self.recording.marks += 1;
            cx.emit(StudioEvent::RecordingChanged);
        }
    }

    /// How many moments were marked in the recording that runs.
    #[must_use]
    pub fn marks(&self) -> u32 {
        self.recording.marks
    }

    // ---- drawing on the screen ----

    #[must_use]
    pub fn draws(&self) -> bool {
        self.recording.draws
    }

    /// Shows or takes away the tools for drawing on the screen while it is recorded.
    pub fn set_drawing(&mut self, on: bool, cx: &mut Context<'_, Self>) {
        let can = self.system.capabilities.screen_drawing.is_ready() && self.recording.plan.is_some();
        // an app or a tab is not where it stands on the screen, so nothing drawn there would fit
        let screen = self.recording.browser.is_none() && self.recording.plan.as_ref().is_some_and(|p| p.app.is_none());
        self.recording.draws = on && can && screen;
        if !self.recording.draws {
            self.draw_over(None);
        }
        cx.emit(StudioEvent::RecordingChanged);
    }

    /// What is drawn on the screen now, as large as the video.
    pub fn draw_over(&mut self, drawing: Option<Arc<Bitmap>>) {
        if let Some(take) = self.recording.take.as_mut() {
            take.draw_over(drawing);
        }
    }

    // ---- the camera ----

    /// The camera that is set, opened when it is not yet.
    pub fn camera(&mut self) -> Arc<dyn Camera> {
        if let Some(camera) = &self.eye.camera {
            return camera.clone();
        }
        let id = Some(self.settings.camera.as_str()).filter(|id| !id.is_empty());
        let camera = self.system.cameras.open(id, self.tuning().mode);
        (self.eye.camera, self.eye.tuned) = (Some(camera.clone()), false);
        camera
    }

    /// A screen shows the camera from now on, until it says otherwise.
    pub fn watch_camera(&mut self, on: bool) {
        self.eye.watched = if on { self.eye.watched + 1 } else { self.eye.watched.saturating_sub(1) };
        self.let_camera_go();
    }

    /// Its light must not burn when nobody needs it.
    pub(super) fn let_camera_go(&mut self) {
        let needed = self.eye.watched > 0 || self.settings.webcam && self.recording.plan.is_some();
        if !needed {
            self.eye = Eye::default();
        }
    }

    #[must_use]
    pub fn cameras(&self) -> Vec<CameraInfo> {
        self.system.cameras.all()
    }

    /// The name under which the settings of the camera are kept.
    fn camera_key(&self) -> String {
        if self.settings.camera.is_empty() { "first".to_owned() } else { self.settings.camera.clone() }
    }

    #[must_use]
    pub fn tuning(&self) -> CameraTuning {
        self.settings.cameras.get(&self.camera_key()).cloned().unwrap_or_default()
    }

    /// Changes what is kept for this camera.
    pub fn change_tuning(&mut self, change: impl FnOnce(&mut CameraTuning), cx: &mut Context<'_, Self>) {
        let key = self.camera_key();
        let mut tuning = self.tuning();
        let mode = tuning.mode;
        change(&mut tuning);
        let reopen = tuning.mode != mode;
        self.change_settings(|settings| drop(settings.cameras.insert(key, tuning)), cx);
        if reopen {
            self.reopen_camera(cx);
        }
    }

    /// Takes another camera.
    pub fn choose_camera(&mut self, id: String, cx: &mut Context<'_, Self>) {
        self.change_settings(|settings| settings.camera = id, cx);
        self.reopen_camera(cx);
    }

    fn reopen_camera(&mut self, cx: &mut Context<'_, Self>) {
        // the old one is let go first: a camera can only be open once
        self.eye.camera = None;
        self.follow_face(cx);
        cx.emit(StudioEvent::SettingsChanged);
    }

    /// Sets one thing of the camera; `None` leaves it to the camera.
    pub fn set_control(&mut self, control: Control, value: Option<i32>, cx: &mut Context<'_, Self>) {
        let set = self.camera().set(control, value);
        if Self::report(set, cx).is_none() {
            return;
        }
        let key = CameraTuning::key(control);
        self.change_tuning(
            |tuning| match value {
                Some(value) => drop(tuning.values.insert(key, value)),
                None => drop(tuning.values.remove(&key)),
            },
            cx,
        );
    }

    pub fn set_flicker(&mut self, flicker: Flicker, cx: &mut Context<'_, Self>) {
        let set = self.camera().set_flicker(flicker);
        if Self::report(set, cx).is_some() {
            self.change_tuning(|tuning| tuning.flicker = flicker, cx);
        }
    }

    /// Everything as the camera has it from its maker.
    pub fn reset_camera(&mut self, cx: &mut Context<'_, Self>) {
        let camera = self.camera();
        for range in camera.controls() {
            let value = if range.automatic.is_some() { None } else { Some(range.usual) };
            if let Err(error) = camera.set(range.control, value) {
                arrodes_core::log::note(format_args!("{:?}: {error}", range.control));
            }
        }
        self.change_tuning(|tuning| tuning.values.clear(), cx);
    }

    /// What was set for the camera reaches it as soon as it sends pictures. Asked at every turn.
    pub(super) fn look_after_camera(&mut self, cx: &mut Context<'_, Self>) {
        let Some(camera) = self.eye.camera.clone() else { return };
        let state = camera.state();
        if self.eye.told != Some(state) {
            self.eye.told = Some(state);
            cx.emit(StudioEvent::CameraChanged);
        }
        if self.eye.tuned || camera.newest().is_none() {
            return;
        }
        self.eye.tuned = true;
        let tuning = self.tuning();
        for range in camera.controls() {
            if let Some(value) = tuning.values.get(&CameraTuning::key(range.control)) {
                let value = (*value).clamp(range.least, range.most);
                if let Err(error) = camera.set(range.control, Some(value)) {
                    arrodes_core::log::note(format_args!("{:?}: {error}", range.control));
                }
            }
        }
        if tuning.flicker != Flicker::default() {
            let _ = camera.set_flicker(tuning.flicker);
        }
    }

    #[must_use]
    pub fn camera_state(&self) -> Option<CameraState> {
        self.eye.camera.as_ref().map(|camera| camera.state())
    }

    // ---- the face in the video ----

    /// Where the face stands in the video that is recorded or about to be.
    #[must_use]
    pub fn face_place(&self) -> Option<Area> {
        let plan = self.recording.plan.as_ref()?;
        self.settings.webcam.then(|| face_in((plan.area.width, plan.area.height), &self.settings.face))
    }

    /// Gives the running recording the face as it is set now.
    pub(super) fn follow_face(&mut self, cx: &mut Context<'_, Self>) {
        let face = self.face_place().map(|place| {
            let look = self.settings.face.look;
            Face { camera: self.camera(), place, look }
        });
        if let Some(take) = self.recording.take.as_mut() {
            take.show_face(face);
        }
        self.let_camera_go();
        cx.emit(StudioEvent::CameraChanged);
    }

    /// The face was dragged: `middle` in thousandths of the video.
    pub fn move_face(&mut self, middle: (u32, u32), cx: &mut Context<'_, Self>) {
        let keep = self.settings.face.remember;
        let place = |settings: &mut Settings| (settings.face.across, settings.face.down) = middle;
        if keep {
            self.change_settings(place, cx);
        } else {
            // for this recording only: it is not written
            place(&mut self.settings);
        }
        self.follow_face(cx);
    }

    /// Changes how the face looks, also while it is recorded.
    pub fn change_face(&mut self, change: impl FnOnce(&mut FaceSettings), cx: &mut Context<'_, Self>) {
        self.change_settings(|settings| change(&mut settings.face), cx);
        self.follow_face(cx);
    }

    /// Something of a recording that did not work, said without ending it.
    pub(super) fn tell_of_camera(&mut self, cx: &mut Context<'_, Self>) {
        let words = self.words();
        let text = match self.camera_state() {
            Some(CameraState::Missing) => words.camera_unplugged(),
            Some(CameraState::Busy) => words.camera_is_busy(),
            Some(CameraState::Forbidden) => words.camera_is_forbidden(),
            Some(CameraState::Failed) => words.camera_failed(),
            _ => return,
        };
        cx.emit(StudioEvent::Notice(Notice::Failed(text.to_owned())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_face_stays_inside_of_the_video() {
        let face = FaceSettings { across: 0, down: 1000, width: 200, ..FaceSettings::default() };
        let area = face_in((1000, 500), &face);
        assert_eq!((area.left, area.top, area.width, area.height), (0, 300, 200, 200));
        let large = FaceSettings { width: 1000, ..face };
        assert!(face_in((1000, 500), &large).within(Area { left: 0, top: 0, width: 1000, height: 500 }).is_some());
    }
}

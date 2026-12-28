//! Everything about the camera, with its picture beside it: which one, how it sees, how the face looks in the video and where it
//! stands. Every change is seen at once and kept for this camera.

use std::sync::Arc;
use std::time::Duration;

use allied_gpui::{
    Button, ButtonSize, Chip, ChipGroup, Icon, Look, MediaPlaceholder, NoteTone, OptionList, OptionRow, PanelSide,
    PlacePicker, ScreenNote, Segmented, SliderRow, Styling, Switch, Tone, WindowBar, WindowFrame, WindowPanel,
    WindowStage,
};
use arrodes_common::mixer::face_picture;
use arrodes_core::area::Area;
use arrodes_core::camera::{Camera, CameraInfo, CameraMode, CameraState, Control, ControlRange, FaceShape, Flicker};
use arrodes_core::port::{Seen, GLANCE};
use arrodes_core::settings::FaceSettings;
use gpui_kit::{
    div, img, AnyElement, App, Context, Entity, EventEmitter, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Render, RenderImage, StatefulInteractiveElement, Styled, StyledImage, Task, Window,
};

use super::support::{act, change, hint, title_bar, to_clear_image, to_image, Titled};
use crate::studio::{face_in, Studio, StudioEvent};
use crate::words::Words;

const TURN: Duration = GLANCE;
/// The picture of the desktop behind the face.
const DESKTOP: (u32, u32) = (1280, 800);
/// The face is between a twentieth and half of the width of the video.
const WIDTHS: (f32, f32) = (50.0, 500.0);
/// The nine places, in thousandths of the video, row by row from the upper left one.
const PLACES: [u32; 3] = [110, 500, 890];

pub struct CameraClosed;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Camera,
    Picture,
    Look,
    Place,
}

const PAGES: [Page; 4] = [Page::Camera, Page::Picture, Page::Look, Page::Place];

pub struct CameraScreen {
    studio: Entity<Studio>,
    page: Page,
    cameras: Vec<CameraInfo>,
    modes: Vec<CameraMode>,
    camera: Arc<dyn Camera>,
    controls: Vec<ControlRange>,
    /// The number of the picture of the camera that is shown, and what is shown of it.
    shown: Option<(u64, Arc<RenderImage>)>,
    desktop: Option<Arc<RenderImage>>,
    /// The picture is made again, and the old one stays until then.
    stale: bool,
    told: Option<std::mem::Discriminant<CameraState>>,
    gone: Vec<Arc<RenderImage>>,
    _turn: Task<()>,
}

impl EventEmitter<CameraClosed> for CameraScreen {}

impl CameraScreen {
    pub fn new(studio: Entity<Studio>, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |screen: &mut Self, _, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::CameraChanged | StudioEvent::SettingsChanged) {
                screen.camera = screen.studio.update(cx, |studio, _| studio.camera());
                screen.stale = true;
                // the rate it sends with changes all the time, and is no reason to ask for everything again
                let state = std::mem::discriminant(&screen.camera.state());
                if screen.told.replace(state) != Some(state) || matches!(event, StudioEvent::SettingsChanged) {
                    screen.ask(cx);
                }
                cx.notify();
            }
        })
        .detach();
        let camera = studio.update(cx, |studio, _| {
            studio.watch_camera(true);
            studio.camera()
        });
        cx.on_release(|screen, cx| screen.studio.update(cx, |studio, _| studio.watch_camera(false))).detach();
        let turn = cx.spawn(async move |screen, cx| loop {
            cx.background_executor().timer(TURN).await;
            if screen.update(cx, Self::look).is_err() {
                break;
            }
        });
        let screen = Self {
            studio,
            page: Page::Camera,
            cameras: Vec::new(),
            modes: Vec::new(),
            camera,
            controls: Vec::new(),
            shown: None,
            desktop: None,
            stale: false,
            told: None,
            gone: Vec::new(),
            _turn: turn,
        };
        screen.ask(cx);
        screen
    }

    /// Turns to a page, for its picture.
    #[cfg(test)]
    pub(super) fn turn_to(&mut self, page: usize, cx: &mut Context<'_, Self>) {
        self.page = PAGES[page];
        cx.notify();
    }

    /// Asks the system for the cameras and what the chosen one can do. It may take a moment.
    fn ask(&self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let (system, camera, chosen) = (studio.system().clone(), self.camera.clone(), studio.settings().camera.clone());
        let job = cx.background_executor().spawn(async move {
            let cameras = system.cameras.all();
            let id = if chosen.is_empty() { cameras.first().map(|camera| camera.id.clone()) } else { Some(chosen) };
            let modes = id.and_then(|id| system.cameras.modes(&id).ok()).unwrap_or_default();
            let main = system.screen.monitors().into_iter().max_by_key(|monitor| monitor.primary);
            let desktop = main.and_then(|main| system.screen.preview(Seen::Monitor(main.id), DESKTOP));
            (cameras, modes, camera.controls(), desktop)
        });
        cx.spawn(async move |screen, cx| {
            let (cameras, modes, controls, desktop) = job.await;
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                (screen.cameras, screen.modes, screen.controls) = (cameras, modes, controls);
                if let Some(desktop) = desktop {
                    screen.gone.extend(screen.desktop.replace(to_image(&desktop)));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn look(&mut self, cx: &mut Context<'_, Self>) {
        let Some((number, picture)) = self.camera.newest() else {
            if let Some((_, old)) = self.shown.take() {
                self.gone.push(old);
                cx.notify();
            }
            return;
        };
        if !std::mem::take(&mut self.stale) && self.shown.as_ref().is_some_and(|(shown, _)| *shown == number) {
            return;
        }
        if self.controls.is_empty() {
            // they are only known once the camera runs
            self.controls = self.camera.controls();
        }
        let image = if matches!(self.page, Page::Camera | Page::Picture) {
            Some(to_image(&picture))
        } else {
            let face = self.studio.read(cx).settings().face;
            let place = Area { left: 0, top: 0, ..face_in(DESKTOP, &face) };
            face_picture(&picture, place, face.look, 1.0).map(|face| to_clear_image(&face))
        };
        if let Some(image) = image {
            self.gone.extend(self.shown.replace((number, image)).map(|(_, old)| old));
        }
        cx.notify();
    }

    // ---- the picture ----

    /// How the picture comes now, or why there is none.
    fn note(&self, words: Words) -> ScreenNote {
        match self.camera.state() {
            CameraState::Running { mode, arriving } => {
                let text = words.camera_runs(mode.width, mode.height, arriving);
                ScreenNote::new(text).mark(Icon::VideoCamera, NoteTone::Success)
            }
            CameraState::Starting => ScreenNote::new(words.starting_camera()).mark(Icon::Timer, NoteTone::Info),
            CameraState::Missing => ScreenNote::new(words.no_camera()).mark(Icon::VideoCamera, NoteTone::Warning),
            CameraState::Busy => ScreenNote::new(words.camera_is_busy()).mark(Icon::VideoCamera, NoteTone::Warning),
            CameraState::Forbidden => {
                ScreenNote::new(words.camera_is_forbidden()).mark(Icon::VideoCamera, NoteTone::Warning)
            }
            CameraState::Failed => ScreenNote::new(words.camera_failed()).mark(Icon::VideoCamera, NoteTone::Warning),
        }
    }

    /// The camera alone, or the face on the desktop as it will be in the video.
    fn stage(&self, words: Words, cx: &Context<'_, Self>) -> WindowStage {
        let look = Look::of(cx);
        let shown = self.shown.as_ref().map(|(_, image)| image.clone());
        let content: AnyElement = if matches!(self.page, Page::Camera | Page::Picture) {
            match shown {
                Some(image) => img(image).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                None => MediaPlaceholder(Icon::VideoCamera).into_any_element(),
            }
        } else {
            let place = face_in(DESKTOP, &self.studio.read(cx).settings().face);
            #[allow(clippy::cast_precision_loss, reason = "a part of a picture")]
            let part = |at: u32, of: u32| gpui_kit::relative(at as f32 / of as f32);
            let face = shown.map(|image| {
                img(image)
                    .absolute()
                    .left(part(place.left.unsigned_abs(), DESKTOP.0))
                    .top(part(place.top.unsigned_abs(), DESKTOP.1))
                    .w(part(place.width, DESKTOP.0))
                    .h(part(place.height, DESKTOP.1))
            });
            #[allow(clippy::cast_precision_loss, reason = "a shape")]
            let shape = DESKTOP.0 as f32 / DESKTOP.1 as f32;
            div()
                .relative()
                .w_full()
                .aspect_ratio(shape)
                .overflow_hidden()
                .bg(look.color.surface_overlay)
                .children(self.desktop.clone().map(|desktop| img(desktop).size_full()))
                .children(face)
                .into_any_element()
        };
        WindowStage::new(content).tools(self.note(words))
    }

    // ---- the pages ----

    fn section(title: &'static str, content: impl IntoElement, cx: &Context<'_, Self>) -> AnyElement {
        let look = Look::of(cx);
        div()
            .flex()
            .flex_col()
            .gap(look.density.row_gap)
            .child(div().text(&look.text.label_13_strong).child(title))
            .child(content)
            .into_any_element()
    }

    /// Which camera, how many pixels, and how many pictures a second: only what this one offers.
    fn camera_page(&self, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let studio = self.studio.read(cx);
        let (chosen, mode) = (studio.settings().camera.clone(), studio.tuning().mode);
        let at = self.cameras.iter().position(|camera| camera.id == chosen).unwrap_or_default();
        let ids: Vec<String> = self.cameras.iter().map(|camera| camera.id.clone()).collect();
        let pick = change(cx, move |screen: &mut Self, to: &usize, _, cx| {
            if let Some(id) = ids.get(*to).cloned() {
                screen.studio.update(cx, |studio, cx| studio.choose_camera(id, cx));
            }
        });
        let names: Vec<String> = self.cameras.iter().map(|camera| camera.name.clone()).collect();
        let which: AnyElement = if names.is_empty() {
            hint(words.no_camera(), cx).into_any_element()
        } else {
            ChipGroup::new("camera", names, at, pick).into_any_element()
        };
        let mut sizes: Vec<(u32, u32)> = self.modes.iter().map(|mode| (mode.width, mode.height)).collect();
        sizes.sort_unstable_by(|a, b| b.cmp(a));
        sizes.dedup();
        let mut rates: Vec<u32> = self
            .modes
            .iter()
            .filter(|other| mode.is_none_or(|mode| (mode.width, mode.height) == (other.width, other.height)))
            .map(|mode| mode.fps)
            .collect();
        rates.sort_unstable_by(|a, b| b.cmp(a));
        rates.dedup();
        let size_names: Vec<String> = std::iter::once(words.automatic().to_owned())
            .chain(sizes.iter().map(|(w, h)| words.size(*w, *h)))
            .collect();
        let size_at = mode.and_then(|mode| sizes.iter().position(|size| *size == (mode.width, mode.height)));
        let rate_names: Vec<String> =
            std::iter::once(words.automatic().to_owned()).chain(rates.iter().map(u32::to_string)).collect();
        let rate_at = mode.and_then(|mode| rates.iter().position(|rate| *rate == mode.fps));
        let (all, wanted) = (self.modes.clone(), mode);
        let pick_size = change(cx, move |screen: &mut Self, to: &usize, _, cx| {
            let size = to.checked_sub(1).and_then(|to| sizes.get(to)).copied();
            let fps = wanted.map_or(30, |mode| mode.fps);
            let mode = size.map(|(width, height)| CameraMode { width, height, fps });
            // the rate may not be offered with this size: then the nearest one is
            let mode = mode.and_then(|mode| arrodes_core::camera::nearest(&all, Some(mode)));
            screen.studio.update(cx, |studio, cx| studio.change_tuning(|tuning| tuning.mode = mode, cx));
        });
        let all = self.modes.clone();
        let pick_rate = change(cx, move |screen: &mut Self, to: &usize, _, cx| {
            let fps = to.checked_sub(1).and_then(|to| rates.get(to)).copied();
            let mode = fps.and_then(|fps| {
                let (width, height) = wanted.map_or((1280, 720), |mode| (mode.width, mode.height));
                arrodes_core::camera::nearest(&all, Some(CameraMode { width, height, fps }))
            });
            screen.studio.update(cx, |studio, cx| studio.change_tuning(|tuning| tuning.mode = mode, cx));
        });
        vec![
            Self::section(words.webcam(), which, cx),
            Self::section(
                words.resolution(),
                ChipGroup::new("size", size_names, size_at.map_or(0, |at| at + 1), pick_size),
                cx,
            ),
            Self::section(
                words.pictures_a_second(),
                ChipGroup::new("rate", rate_names, rate_at.map_or(0, |at| at + 1), pick_rate),
                cx,
            ),
            hint(words.camera_offers(), cx).into_any_element(),
        ]
    }

    /// What the camera itself can change. A control it does not have is not shown.
    fn picture_page(&self, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        const LAMPS: [Flicker; 2] = [Flicker::Hz50, Flicker::Hz60];
        let mut rows: Vec<AnyElement> =
            self.controls.iter().map(|range| Self::control(*range, words, cx).into_any_element()).collect();
        if rows.is_empty() {
            rows.push(hint(words.nothing_to_set(), cx).into_any_element());
        }
        let now = self.studio.read(cx).tuning().flicker;
        let chosen = LAMPS.iter().position(|lamp| *lamp == now).unwrap_or_default();
        let lamps = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let lamp = LAMPS[*to];
            screen.studio.update(cx, |studio, cx| studio.set_flicker(lamp, cx));
        });
        let reset = act(cx, |screen: &mut Self, _, cx| {
            screen.studio.update(cx, Studio::reset_camera);
            screen.controls = screen.camera.controls();
            cx.notify();
        });
        rows.push(Self::section(words.flicker(), ChipGroup::new("lamps", ["50 Hz", "60 Hz"], chosen, lamps), cx));
        rows.push(
            Button::new("reset", words.back_to_defaults())
                .tone(Tone::Secondary)
                .icon(Icon::RotateCcw)
                .on_click(reset)
                .into_any_element(),
        );
        rows
    }

    fn control(range: ControlRange, words: Words, cx: &Context<'_, Self>) -> SliderRow {
        let span = f64::from(range.most) - f64::from(range.least);
        #[allow(clippy::cast_possible_truncation, reason = "a part between 0 and 1")]
        let value = ((f64::from(range.now) - f64::from(range.least)) / span.max(1.0)) as f32;
        let automatic = range.automatic == Some(true);
        let shown = if automatic { String::new() } else { format!("{:.0}", value * 100.0) };
        let slide = change(cx, move |screen: &mut Self, to: &f32, _, cx| {
            let step = f64::from(range.step.max(1));
            #[allow(clippy::cast_possible_truncation, reason = "inside of the range the camera told")]
            let wanted = ((f64::from(*to) * span / step).round() * step + f64::from(range.least)) as i32;
            screen.set(range.control, Some(wanted.clamp(range.least, range.most)), cx);
        });
        let row = SliderRow::new(format!("{:?}", range.control), words.control(range.control), shown, value, slide);
        if range.automatic.is_none() {
            return row;
        }
        let flip = change(cx, move |screen: &mut Self, on: &bool, _, cx| {
            screen.set(range.control, (!*on).then_some(range.now), cx);
        });
        row.automatic(Chip::new(format!("auto-{:?}", range.control), words.automatic(), automatic, flip))
    }

    fn set(&mut self, control: Control, value: Option<i32>, cx: &mut Context<'_, Self>) {
        self.studio.update(cx, |studio, cx| studio.set_control(control, value, cx));
        if let Some(range) = self.controls.iter_mut().find(|range| range.control == control) {
            range.now = value.unwrap_or(range.now);
            range.automatic = range.automatic.map(|_| value.is_none());
        }
        cx.notify();
    }

    fn switch(id: &'static str, on: bool, set: fn(&mut FaceSettings, bool), cx: &Context<'_, Self>) -> Switch {
        let flip = change(cx, move |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.shown = None;
            screen.studio.update(cx, |studio, cx| studio.change_face(|face| set(face, on), cx));
        });
        Switch::new(id, on, flip)
    }

    fn look_page(&self, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        const SHAPES: [FaceShape; 3] = [FaceShape::Round, FaceShape::Square, FaceShape::Wide];
        let face = self.studio.read(cx).settings().face;
        let shape = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let shape = SHAPES[*to];
            screen.studio.update(cx, |studio, cx| studio.change_face(|face| face.look.shape = shape, cx));
        });
        let chosen = SHAPES.iter().position(|shape| *shape == face.look.shape).unwrap_or_default();
        let shapes = ChipGroup::new("shape", [words.round(), words.square(), words.wide()], chosen, shape);
        #[allow(clippy::cast_precision_loss, reason = "a few hundred")]
        let (width, corners) = (face.width as f32, face.look.corners as f32);
        let size = change(cx, |screen: &mut Self, to: &f32, _, cx| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a few hundred")]
            let width = (WIDTHS.0 + to * (WIDTHS.1 - WIDTHS.0)).round() as u32;
            screen.studio.update(cx, |studio, cx| studio.change_face(|face| face.width = width, cx));
        });
        let part = (width - WIDTHS.0) / (WIDTHS.1 - WIDTHS.0);
        let mut rows = vec![
            Self::section(words.shape(), shapes, cx),
            SliderRow::new("width", words.size_of_it(), format!("{:.0} %", width / 10.0), part, size)
                .into_any_element(),
        ];
        if face.look.shape != FaceShape::Round {
            let round = change(cx, |screen: &mut Self, to: &f32, _, cx| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "hundredths")]
                let corners = (to * 100.0).round() as u32;
                screen.studio.update(cx, |studio, cx| studio.change_face(|face| face.look.corners = corners, cx));
            });
            let row = SliderRow::new("corners", words.corners(), format!("{corners:.0}"), corners / 100.0, round);
            rows.push(row.into_any_element());
        }
        let look = face.look;
        rows.push(
            OptionList::new([
                OptionRow::new(
                    words.mirrored(),
                    Self::switch("mirrored", look.mirrored, |face, on| face.look.mirrored = on, cx),
                )
                .detail(words.mirrored_hint()),
                OptionRow::new(
                    words.upside_down(),
                    Self::switch("turned", look.upside_down, |face, on| face.look.upside_down = on, cx),
                ),
                OptionRow::new(
                    words.border(),
                    Self::switch("border", look.border, |face, on| face.look.border = on, cx),
                ),
                OptionRow::new(
                    words.shadow(),
                    Self::switch("shadow", look.shadow, |face, on| face.look.shadow = on, cx),
                ),
            ])
            .into_any_element(),
        );
        rows
    }

    fn place_page(&self, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let face = self.studio.read(cx).settings().face;
        let near = |at: u32| (0..3usize).min_by_key(|i| PLACES[*i].abs_diff(at)).unwrap_or_default();
        let chosen = near(face.down) * 3 + near(face.across);
        let pick = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let middle = (PLACES[*to % 3], PLACES[(*to / 3).min(2)]);
            screen.studio.update(cx, |studio, cx| studio.change_face(|face| (face.across, face.down) = middle, cx));
        });
        let remember = Self::switch("remember", face.remember, |face, on| face.remember = on, cx);
        vec![
            Self::section(words.where_it_stands(), PlacePicker::new("place", chosen, pick), cx),
            OptionList::new([OptionRow::new(words.remember_place(), remember)]).into_any_element(),
            hint(words.drag_it_while_recording(), cx).into_any_element(),
        ]
    }
}

impl Titled for CameraScreen {
    fn title(&self, cx: &App) -> String {
        self.studio.read(cx).words().webcam().to_owned()
    }

    fn closing(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        cx.emit(CameraClosed);
    }
}

impl Render for CameraScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        for old in self.gone.drain(..) {
            let _ = window.drop_image(old);
        }
        let look = Look::of(cx).clone();
        let words = self.studio.read(cx).words();
        let close = act(cx, |_: &mut Self, _, cx| cx.emit(CameraClosed));
        let tabs = Segmented::new(
            "page",
            [words.webcam(), words.picture(), words.look(), words.place()],
            PAGES.iter().position(|page| *page == self.page).unwrap_or_default(),
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                screen.page = PAGES[*chosen];
                screen.gone.extend(screen.shown.take().map(|(_, old)| old));
                cx.notify();
            }),
        )
        .fill();
        let rows = match self.page {
            Page::Camera => self.camera_page(words, cx),
            Page::Picture => self.picture_page(words, cx),
            Page::Look => self.look_page(words, cx),
            Page::Place => self.place_page(words, cx),
        };
        let panel = WindowPanel::new(PanelSide::End).child(tabs).child(
            div()
                .id("camera-page")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .gap(look.density.region_gap)
                .children(rows),
        );
        let done = Button::new("done", words.done())
            .icon(Icon::Check)
            .tone(Tone::Accent)
            .size(ButtonSize::Large)
            .on_click(close);
        WindowFrame::new()
            .children(title_bar(self, window, cx))
            .child(div().flex().flex_1().min_h_0().child(self.stage(words, cx)).child(panel))
            .child(WindowBar::bottom().child(hint(words.kept_for_camera(), cx)).end(done))
    }
}

//! The person's own face on the screen while it is recorded. No recording sees this window: the video gets the face laid over its
//! pictures, at the same place and made by the same hand, so it looks the same.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use allied_gpui::{
    Button, ButtonSize, CameraBubble, CameraShape, CameraSize, Icon, Look, Tone, ToolButton, Toolbar, ToolbarSeparator,
};
use arrodes_common::mixer::face_picture;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::{Camera, CameraState, FaceLook, FaceShape};
use arrodes_core::port::{Monitor, GLANCE, POLL};
use gpui_kit::{
    div, img, AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, RenderImage, Styled,
    Task, Window,
};

use super::place::physical;
use super::support::{act, keep_out, over, stay_in_front, to_clear_image, Floating};
use crate::studio::{Studio, StudioEvent};
use crate::words::Words;

/// The window stands still that long before its place is taken over.
const SETTLED: Duration = POLL.saturating_mul(6);
/// The widths the button goes through, in thousandths of the video.
const WIDTHS: [u32; 3] = [110, 160, 240];

pub struct FaceScreen {
    studio: Entity<Studio>,
    monitor: Monitor,
    camera: Arc<dyn Camera>,
    /// The number of the picture that is shown, and the picture.
    shown: Option<(u64, Arc<RenderImage>)>,
    /// The look, the place or the camera has changed: the picture is made again. Until then the old one stays, so nothing flickers.
    stale: bool,
    gone: Vec<Arc<RenderImage>>,
    over: bool,
    floating: Rc<Floating>,
    /// Where the window was put; a place it has by itself was given to it by the person.
    settle: Rc<Cell<Option<Task<()>>>>,
    _turn: Task<()>,
    _front: Task<()>,
}

impl FaceScreen {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        cx.subscribe(&studio, |screen: &mut Self, _, event: &StudioEvent, cx| {
            if matches!(
                event,
                StudioEvent::CameraChanged | StudioEvent::RecordingChanged | StudioEvent::SettingsChanged
            ) {
                screen.camera = screen.studio.update(cx, |studio, _| studio.camera());
                screen.stale = true;
                cx.notify();
            }
        })
        .detach();
        let camera = studio.update(cx, |studio, _| {
            studio.watch_camera(true);
            studio.camera()
        });
        cx.on_release(|screen, cx| screen.studio.update(cx, |studio, _| studio.watch_camera(false))).detach();
        cx.observe_window_bounds(window, |screen, window, cx| screen.moved(window, cx)).detach();
        let turn = cx.spawn(async move |screen, cx| loop {
            cx.background_executor().timer(GLANCE).await;
            let Ok(newest) = screen.update(cx, Self::newest) else { break };
            let Some((number, picture, place, look, scale)) = newest else { continue };
            // away from the interface: a busy window would make the face stumble
            let job = cx
                .background_executor()
                .spawn(async move { face_picture(&picture, place, look, scale).map(|face| to_clear_image(&face)) });
            let Some(face) = job.await else { continue };
            let shown = screen.update(cx, |screen: &mut Self, cx| {
                screen.gone.extend(screen.shown.replace((number, face)).map(|(_, old)| old));
                cx.notify();
            });
            if shown.is_err() {
                break;
            }
        });
        let front = stay_in_front(window, &system, cx);
        Self {
            floating: Floating::new(&system, monitor),
            studio,
            monitor,
            camera,
            shown: None,
            stale: false,
            gone: Vec::new(),
            over: false,
            settle: Rc::default(),
            _turn: turn,
            _front: front,
        }
    }

    /// The newest picture of the camera and how the face is made of it; nothing when that is shown already.
    fn newest(&mut self, cx: &mut Context<'_, Self>) -> Option<(u64, Arc<Bitmap>, Area, FaceLook, f64)> {
        let studio = self.studio.read(cx);
        let place = studio.face_place()?;
        let look = studio.settings().face.look;
        let Some((number, picture)) = self.camera.newest() else {
            if let Some((_, old)) = self.shown.take() {
                self.gone.push(old);
                cx.notify();
            }
            return None;
        };
        let stale = std::mem::take(&mut self.stale);
        if !stale && self.shown.as_ref().is_some_and(|(shown, _)| *shown == number) {
            return None;
        }
        Some((number, picture, Area { left: 0, top: 0, ..place }, look, f64::from(self.monitor.scale)))
    }

    /// The person dragged the window: the face in the video goes with it, and stays there when it is let go.
    fn moved(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if !self.floating.was_moved() {
            return;
        }
        let bounds = window.bounds();
        let studio = self.studio.read(cx);
        let Some((video, place)) = studio.plan().map(|plan| plan.area).zip(studio.face_place()) else { return };
        let (left, top) = (physical(&self.monitor, bounds.origin.x), physical(&self.monitor, bounds.origin.y));
        let along = |at: i32, start: i32, length: u32, whole: u32| {
            let middle = i64::from(at - start) + i64::from(length / 2);
            u32::try_from((middle * 1000 / i64::from(whole.max(1))).clamp(0, 1000)).unwrap_or_default()
        };
        let across = along(left, video.left, place.width, video.width);
        let down = along(top, video.top, place.height, video.height);
        self.settle.set(Some(cx.spawn(async move |screen, cx| {
            cx.background_executor().timer(SETTLED).await;
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                screen.floating.settle();
                screen.studio.update(cx, |studio, cx| studio.move_face((across, down), cx));
                cx.notify();
            });
        })));
    }

    /// What stands in for the picture while there is none.
    fn stand_in(&self, state: CameraState, words: Words, cx: &Context<'_, Self>) -> CameraBubble {
        let shape = match self.studio.read(cx).settings().face.look.shape {
            FaceShape::Round => CameraShape::Round,
            FaceShape::Square => CameraShape::Square,
            FaceShape::Wide => CameraShape::Wide,
        };
        // of the three sizes the one nearest to the face in the video
        #[allow(clippy::cast_precision_loss, reason = "the size of a face on the screen")]
        let wanted = self.studio.read(cx).face_place().unwrap_or_default().width as f32 / self.monitor.scale;
        let far = |size: &CameraSize| (f32::from(CameraBubble::bounds(shape, *size, cx).0) - wanted).abs();
        let sizes = [CameraSize::Small, CameraSize::Default, CameraSize::Large];
        let size = sizes.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or_default();
        let bubble = CameraBubble::new(shape, size);
        let again = || {
            let again = act(cx, |screen: &mut Self, _, cx| {
                let id = screen.studio.read(cx).settings().camera.clone();
                screen.studio.update(cx, |studio, cx| studio.choose_camera(id, cx));
            });
            let button = Button::new("again", words.try_again()).size(ButtonSize::Small).tone(Tone::Secondary);
            Some(button.on_click(again).into_any_element())
        };
        match state {
            CameraState::Starting | CameraState::Running { .. } => bubble.state(Icon::Timer, words.starting_camera()),
            CameraState::Missing => bubble.trouble(Icon::VideoCamera, words.no_camera(), None),
            CameraState::Busy => bubble.trouble(Icon::VideoCamera, words.camera_is_busy(), again()),
            CameraState::Forbidden => {
                let open = act(cx, |screen: &mut Self, _, cx| {
                    screen.studio.update(cx, Studio::open_camera_privacy);
                });
                let button = Button::new("privacy", words.open_privacy()).size(ButtonSize::Small).tone(Tone::Secondary);
                let open = button.on_click(open);
                bubble.trouble(Icon::VideoCamera, words.camera_is_forbidden(), Some(open.into_any_element()))
            }
            CameraState::Failed => bubble.trouble(Icon::VideoCamera, words.camera_failed(), again()),
        }
    }

    fn tools(&self, words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let face = self.studio.read(cx).settings().face;
        let shape = |id: &'static str, icon, name: &'static str, shape: FaceShape| {
            let choose = act(cx, move |screen: &mut Self, _, cx| {
                screen.studio.update(cx, |studio, cx| studio.change_face(|face| face.look.shape = shape, cx));
            });
            ToolButton::new(id, icon, name, choose).pressed(face.look.shape == shape)
        };
        let size = act(cx, |screen: &mut Self, _, cx| {
            screen.studio.update(cx, |studio, cx| {
                studio.change_face(
                    |face| {
                        let next = WIDTHS.iter().find(|width| **width > face.width);
                        face.width = *next.unwrap_or(&WIDTHS[0]);
                    },
                    cx,
                );
            });
        });
        let mirror = act(cx, |screen: &mut Self, _, cx| {
            screen.studio.update(cx, |studio, cx| {
                studio.change_face(|face| face.look.mirrored = !face.look.mirrored, cx);
            });
        });
        let off = act(cx, |screen: &mut Self, _, cx| {
            screen.studio.update(cx, |studio, cx| studio.change_settings(|settings| settings.webcam = false, cx));
        });
        Toolbar::new()
            .framed()
            .child(shape("round", Icon::Round, words.round(), FaceShape::Round))
            .child(shape("square", Icon::Square, words.square(), FaceShape::Square))
            .child(shape("wide", Icon::Wide, words.wide(), FaceShape::Wide))
            .child(ToolbarSeparator)
            .child(ToolButton::new("size", Icon::Resize, words.small_or_large(), size))
            .child(ToolButton::new("mirror", Icon::Mirror, words.mirrored(), mirror).pressed(face.look.mirrored))
            .child(ToolButton::new("off", Icon::Close, words.turn_camera_off(), off))
    }
}

impl Render for FaceScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        for old in self.gone.drain(..) {
            let _ = window.drop_image(old);
        }
        let look = Look::of(cx).clone();
        let studio = self.studio.read(cx);
        let words = studio.words();
        let paused = studio.session().is_paused();
        let video = studio.plan().map_or(self.monitor.area, |plan| plan.area);
        let place = studio.face_place().unwrap_or_default();
        #[allow(clippy::cast_precision_loss, reason = "the size of a face on the screen")]
        let side = |pixels: u32| gpui_kit::px(pixels as f32 / self.monitor.scale);
        let face: AnyElement = match &self.shown {
            Some((_, picture)) if !paused => {
                let picture = img(picture.clone()).w(side(place.width)).h(side(place.height));
                div().cursor_grab().child(picture).into_any_element()
            }
            Some((_, picture)) => {
                let picture = picture.clone();
                self.stand_in(CameraState::Starting, words, cx)
                    .picture(move |corner| img(picture).size_full().rounded(corner).into_any_element())
                    .state(Icon::Pause, words.paused())
                    .into_any_element()
            }
            None => self.stand_in(self.camera.state(), words, cx).into_any_element(),
        };
        let content = div()
            .id("face")
            .flex()
            .flex_col()
            .items_start()
            .gap(look.density.row_gap)
            .child(over(cx, |screen: &mut Self, over, cx| {
                if screen.over != over {
                    screen.over = over;
                    cx.notify();
                }
            }))
            .child(face)
            .children(self.over.then(|| self.tools(words, cx)));
        self.floating.hold(div().child(content), move |content, _| Area {
            left: video.left + place.left,
            top: video.top + place.top,
            ..content
        })
    }
}

//! A small picture of the app that is recorded, while the person works elsewhere: it shows that the recording goes on, also when the
//! app is covered or out of sight.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use allied_gpui::{Badge, Button, ButtonSize, FloatingCard, Icon, Look, MediaPlaceholder, NoteTone, ScreenNote, Tone};
use am_tokens::window::RATIO;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::port::{Monitor, Seen, POLL};
use gpui_kit::{
    div, img, Context, Entity, IntoElement, ObjectFit, ParentElement, Render, RenderImage, Styled, StyledImage, Task,
    Window,
};

use super::place::physical;
use super::support::{act, keep_out, to_image, Floating};
use crate::studio::{Studio, Warning};

/// Often enough to see that it lives, seldom enough to cost nothing.
const TURN: Duration = POLL.saturating_mul(18);
/// How large the picture of the whole app is made before its part is cut out.
const SIZE: (u32, u32) = (1280, 800);

pub struct AppScreen {
    studio: Entity<Studio>,
    monitor: Monitor,
    picture: Option<Arc<RenderImage>>,
    /// Those it has shown. A window keeps every picture until it is told that it is over.
    gone: Vec<Arc<RenderImage>>,
    /// The title the window of the app has now.
    title: Option<String>,
    floating: Rc<Floating>,
    _turn: Task<()>,
}

/// The part that is recorded, cut out of a smaller picture of the whole app.
fn part_of(picture: &Bitmap, area: Area, frame: Area) -> Option<Bitmap> {
    let scaled = |at: i64, whole: u32, small: u32| {
        i32::try_from(at * i64::from(small) / i64::from(whole.max(1))).unwrap_or_default()
    };
    let across = |x: i32| scaled(i64::from(x - frame.left), frame.width, picture.width());
    let down = |y: i32| scaled(i64::from(y - frame.top), frame.height, picture.height());
    let (right, bottom) =
        (area.left.saturating_add_unsigned(area.width), area.top.saturating_add_unsigned(area.height));
    let part = Area::between((across(area.left), down(area.top)), (across(right), down(bottom)));
    picture.crop(part.within(picture.bounds())?)
}

impl AppScreen {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &Window, cx: &mut Context<'_, Self>) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        cx.subscribe(&studio, |_, _, _, cx| cx.notify()).detach();
        let turn = cx.spawn(async move |screen, cx| loop {
            let Ok(wanted) = screen.update(cx, |screen: &mut Self, cx| {
                if screen.studio.read(cx).records_tab() {
                    screen.title = screen.studio.update(cx, |studio, _| studio.name_tab());
                    if let Some((_, picture)) = screen.studio.read(cx).tab_look() {
                        screen.gone.extend(screen.picture.replace(to_image(&picture)));
                        cx.notify();
                        return None;
                    }
                }
                let studio = screen.studio.read(cx);
                let screen = studio.system().screen.clone();
                if studio.records_tab() {
                    // the page alone, without the bars of the browser
                    let (window, area) = studio.tab_window().zip(studio.drawing_place())?;
                    return Some((screen, Seen::Window(window.window), area.1, window.area));
                }
                let (area, app) = studio.plan().and_then(|plan| Some((plan.area, plan.app?)))?;
                Some((screen, Seen::Window(app.window), area, app.frame))
            }) else {
                break;
            };
            if let Some((desktop, what, area, frame)) = wanted {
                let job = cx.background_executor().spawn(async move {
                    let title = desktop.programs().into_iter().find(|program| Seen::Window(program.window) == what);
                    let picture = desktop.preview(what, SIZE).and_then(|picture| part_of(&picture, area, frame));
                    (title.map(|program| program.title), picture)
                });
                let (title, picture) = job.await;
                let _ = screen.update(cx, |screen: &mut Self, cx| {
                    // one that is out of sight is in no list, and its last title still names it
                    if !screen.studio.read(cx).records_tab() {
                        screen.title = title.or(screen.title.take());
                    }
                    if let Some(picture) = picture {
                        screen.gone.extend(screen.picture.replace(to_image(&picture)));
                    }
                    cx.notify();
                });
            }
            cx.background_executor().timer(TURN).await;
        });
        Self {
            floating: Floating::new(&system, monitor),
            studio,
            monitor,
            picture: None,
            gone: Vec::new(),
            title: None,
            _turn: turn,
        }
    }
}

impl Render for AppScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        for old in self.gone.drain(..) {
            let _ = window.drop_image(old);
        }
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let words = studio.words();
        let hidden = studio.is_app_hidden();
        let still = studio.warning() == Some(Warning::AppHidden);
        let part = studio.plan().is_some_and(|plan| plan.app.is_some_and(|app| app.frame != plan.area));
        let detail = match (still, hidden, part) {
            (true, false, _) => words.stops_when_covered(),
            (_, true, _) => words.out_of_sight(),
            (_, _, true) => words.only_this_in_video(),
            _ => words.whole_app_in_video(),
        };
        let picture = self.picture.clone();
        let flip = act(cx, move |screen: &mut Self, _, cx| {
            screen.studio.update(cx, |studio, cx| studio.hide_app(!hidden, cx));
        });
        let label = if hidden { words.show_the_app() } else { words.hide_the_app() };
        let tab = studio.tab_window();
        let (title, detail) = if let Some(window) = &tab {
            (
                words.tab_named(self.title.as_ref().unwrap_or(&window.title)),
                words.recorded_behind_others(studio.tab_browser().unwrap_or_default()),
            )
        } else {
            let title = self.title.clone().unwrap_or_else(|| words.recorded_app().to_owned());
            (title, detail.to_owned())
        };
        let go = act(cx, |screen: &mut Self, _, cx| screen.studio.read(cx).show_tab());
        let button = if tab.is_some() {
            Button::new("go", words.go_to_the_tab()).icon(Icon::PanelTop).on_click(go)
        } else {
            Button::new("hide", label).icon(Icon::Window).on_click(flip)
        };
        let covered = still && !hidden;
        let button = button.size(ButtonSize::Small).tone(if covered { Tone::Accent } else { Tone::Secondary });
        let (inset, state) = (look.density.inset, if covered { words.still_picture() } else { words.live() });
        let card = FloatingCard::new(title, detail)
            .framed()
            .media(move |corner| {
                let room = div().relative().w_full().aspect_ratio(RATIO.screen_ratio);
                let state = div().absolute().right(inset).bottom(inset).child(Badge::new(state).small());
                let room = match picture {
                    Some(picture) => {
                        // out of the flow, so that a picture of another shape does not make the room higher
                        let picture = img(picture).absolute().top_0().left_0().size_full();
                        room.overflow_hidden().child(picture.object_fit(ObjectFit::Contain).rounded_t(corner))
                    }
                    None => room.child(MediaPlaceholder::new(Icon::Window)),
                };
                room.child(state).into_any_element()
            })
            .children(covered.then(|| ScreenNote::new(words.hidden_goes_on()).mark(Icon::Alert, NoteTone::Warning)))
            .action(button);
        let (monitor, gap) = (self.monitor.area, physical(&self.monitor, look.density.region_gap));
        self.floating.hold(div().p(look.border.default).child(card), move |content, _| {
            let right = monitor.left.saturating_add_unsigned(monitor.width);
            Area { left: right - content.width.cast_signed() - gap, top: monitor.top + gap, ..content }
        })
    }
}

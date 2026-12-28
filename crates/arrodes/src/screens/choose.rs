//! Choosing what is recorded: a screen, an app or a part of it, a tab of a browser, or a region. Each is seen before it is taken.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use allied_gpui::{
    Button, ButtonSize, Chip, ChipGroup, EmptyState, Icon, Look, MarkHandles, MediaPlaceholder, MediaTile, Note,
    NoteTone, ScreenNote, Segmented, SelectionFrame, Styling, Tone, WindowBar, WindowFrame, WindowStage,
};
use arrodes_core::area::Area;
use arrodes_core::export::RATES;
use arrodes_core::port::{Browser, Monitor, Program, Seen};
use arrodes_core::settings::{AppSound, Settings, Source};
use gpui_kit::{
    canvas, div, img, AnyElement, App, Bounds, Context, Entity, EventEmitter, FocusHandle, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement,
    Pixels, Point, Render, RenderImage, StatefulInteractiveElement, Styled, StyledImage, Task, Window,
};
use kurbo::Rect;

use super::draw::pull_frame;
use super::ink;
use super::place::View;
use super::support::{act, change, everywhere, hint, title_bar, to_image, Titled};
use crate::studio::{Choice, Studio};
use crate::words::Words;

/// How large a small picture is made, in pixels: enough for a tile on a sharp screen.
const SMALL: (u32, u32) = (640, 400);
/// The picture on which a part is chosen.
const LARGE: (u32, u32) = (1920, 1200);
/// The small pictures follow what happens on the screen, without asking much of the machine.
const AGAIN: Duration = Duration::from_secs(2);
/// A part of an app is at least so large, in pixels.
const LEAST: u32 = 32;

/// What the person wants.
pub enum ChooseEvent {
    Record(Choice),
    /// The same choice, made by pointing at it.
    OnTheScreen(Source),
    Closed,
}

/// Which kind is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Screens,
    Apps,
    Tab,
    Region,
}

const KINDS: [Kind; 4] = [Kind::Screens, Kind::Apps, Kind::Tab, Kind::Region];

/// One app, looked at more closely.
struct Closer {
    program: Program,
    picture: Option<Arc<RenderImage>>,
    /// Only this part, in pixels of the app from its upper left corner.
    part: Option<Rect>,
    /// The handle that is held, where it was taken hold of, and the part at that moment.
    pull: Option<(Option<usize>, Point<Pixels>, Rect)>,
    room: Bounds<Pixels>,
}

pub struct ChooseScreen {
    studio: Entity<Studio>,
    kind: Kind,
    monitors: Vec<Monitor>,
    programs: Vec<Program>,
    browsers: Vec<Browser>,
    /// `None` for one that shows nothing now.
    pictures: HashMap<Seen, Option<Arc<RenderImage>>>,
    chosen: Option<usize>,
    closer: Option<Closer>,
    hide: bool,
    focus: FocusHandle,
    _again: Task<()>,
}

impl EventEmitter<ChooseEvent> for ChooseScreen {}

/// Whether two lists of windows show the same ones, whatever their titles say now.
fn same(a: &[Program], b: &[Program]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.window == b.window)
}

/// The window of a browser with this title.
fn window_of<'a>(programs: &'a [Program], title: &str) -> Option<&'a Program> {
    programs.iter().find(|program| program.title == title)
}

/// The middle half of an app, to begin with.
fn middle(program: &Program) -> Rect {
    let (width, height) = (f64::from(program.area.width), f64::from(program.area.height));
    Rect::new(width / 4.0, height / 4.0, width * 0.75, height * 0.75)
}

impl ChooseScreen {
    /// `part`: the app of which only a part is wanted.
    pub fn new(
        studio: Entity<Studio>,
        source: Source,
        part: Option<Program>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        cx.subscribe(&studio, |_, _, _, cx| cx.notify()).detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let kind = match source {
            Source::Monitor => Kind::Screens,
            Source::Window => Kind::Apps,
            Source::Tab => Kind::Tab,
            Source::Region => Kind::Region,
        };
        let again = cx.spawn(async move |screen, cx| {
            while screen.update(cx, Self::look).is_ok() {
                cx.background_executor().timer(AGAIN).await;
            }
        });
        Self {
            studio,
            kind,
            monitors: Vec::new(),
            programs: Vec::new(),
            browsers: Vec::new(),
            pictures: HashMap::new(),
            chosen: None,
            closer: part.map(|program| Closer {
                part: Some(middle(&program)),
                program,
                picture: None,
                pull: None,
                room: Bounds::default(),
            }),
            hide: false,
            focus,
            _again: again,
        }
    }

    /// Looks what there is, and makes the small pictures of it, all away from the interface.
    fn look(&mut self, cx: &mut Context<'_, Self>) {
        let system = self.studio.read(cx).system().clone();
        let (kind, closer) = (self.kind, self.closer.as_ref().map(|closer| closer.program.window));
        let job = cx.background_executor().spawn(async move {
            let screen = &system.screen;
            let (monitors, programs) = (screen.monitors(), screen.programs());
            let browsers = if kind == Kind::Tab { system.browsers.all() } else { Vec::new() };
            let seen: Vec<Seen> = match (closer, kind) {
                (Some(window), _) => vec![Seen::Window(window)],
                (None, Kind::Screens) => monitors.iter().map(|monitor| Seen::Monitor(monitor.id)).collect(),
                (None, Kind::Apps) => programs.iter().map(|program| Seen::Window(program.window)).collect(),
                (None, Kind::Tab) => {
                    let titles = browsers.iter().flat_map(|browser| &browser.windows);
                    titles.filter_map(|title| Some(Seen::Window(window_of(&programs, title)?.window))).collect()
                }
                (None, Kind::Region) => Vec::new(),
            };
            let size = if closer.is_some() { LARGE } else { SMALL };
            let pictures: Vec<_> = seen.into_iter().map(|what| (what, screen.preview(what, size))).collect();
            (monitors, programs, browsers, pictures)
        });
        cx.spawn(async move |screen, cx| {
            let (monitors, programs, browsers, pictures) = job.await;
            let _ = screen.update(cx, |screen, cx| {
                // a list that stands still can be pressed; it only changes when something was opened or closed
                if !same(&screen.programs, &programs) {
                    let kept = screen.chosen.filter(|_| screen.kind == Kind::Apps);
                    let kept = kept.and_then(|chosen| screen.programs.get(chosen)).map(|program| program.window);
                    if screen.kind == Kind::Apps {
                        screen.chosen = kept.and_then(|window| programs.iter().position(|p| p.window == window));
                    }
                    screen.programs = programs;
                }
                screen.monitors = monitors;
                if screen.kind == Kind::Tab {
                    screen.browsers = browsers;
                }
                for (what, picture) in pictures {
                    let picture = picture.map(|picture| to_image(&picture));
                    if let Some(closer) = screen.closer.as_mut().filter(|c| Seen::Window(c.program.window) == what) {
                        closer.picture = picture.clone().or(closer.picture.take());
                    }
                    // the last picture of a window that shows nothing now is better than none
                    if let Some(picture) = picture {
                        screen.pictures.insert(what, Some(picture));
                    } else {
                        screen.pictures.entry(what).or_insert(None);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show(&mut self, kind: Kind, cx: &mut Context<'_, Self>) {
        (self.kind, self.chosen, self.closer) = (kind, None, None);
        self.look(cx);
        cx.notify();
    }

    fn look_closer(&mut self, program: Program, cx: &mut Context<'_, Self>) {
        let picture = self.pictures.get(&Seen::Window(program.window)).cloned().flatten();
        self.closer = Some(Closer { program, picture, part: None, pull: None, room: Bounds::default() });
        self.look(cx);
        cx.notify();
    }

    /// The open windows of the browsers, each with its browser and its number there.
    fn browser_windows(&self) -> Vec<(&Browser, usize, &String)> {
        let windows = self
            .browsers
            .iter()
            .flat_map(|browser| browser.windows.iter().enumerate().map(move |(i, title)| (browser, i + 1, title)));
        windows.collect()
    }

    /// What would be recorded now; `None` as long as nothing is chosen.
    fn choice(&self) -> Option<Choice> {
        if let Some(closer) = &self.closer {
            let part = closer.part.map(|part| {
                #[allow(clippy::cast_possible_truncation, reason = "a place in a window")]
                let (left, top, right, bottom) =
                    (part.x0.round() as i32, part.y0.round() as i32, part.x1.round() as i32, part.y1.round() as i32);
                let from = closer.program.area;
                Area::between((from.left + left, from.top + top), (from.left + right, from.top + bottom))
            });
            return Some(Choice::App { program: closer.program.clone(), part, hide: self.hide });
        }
        match self.kind {
            Kind::Screens => {
                let only = (self.monitors.len() == 1).then_some(0);
                self.monitors.get(self.chosen.or(only)?).copied().map(Choice::Monitor)
            }
            Kind::Apps => {
                let program = self.programs.get(self.chosen?)?.clone();
                Some(Choice::App { program, part: None, hide: self.hide })
            }
            // the browser asks for the tab itself, so the first one is as good as any
            Kind::Tab => {
                let windows = self.browser_windows();
                windows.get(self.chosen.unwrap_or_default()).map(|(browser, ..)| Choice::Tab((*browser).clone()))
            }
            Kind::Region => Some(Choice::Region),
        }
    }

    fn start(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(choice) = self.choice() {
            cx.emit(ChooseEvent::Record(choice));
        }
    }

    fn picture_of(&self, what: Seen, cx: &App) -> impl FnOnce(Pixels) -> AnyElement + 'static {
        let picture = self.pictures.get(&what).cloned();
        let ground = Look::of(cx).color.surface_sunken;
        move |corner| match picture {
            Some(Some(picture)) => {
                img(picture).size_full().object_fit(ObjectFit::Contain).rounded(corner).bg(ground).into_any_element()
            }
            // minimised, or it does not let itself be looked at
            Some(None) => MediaPlaceholder(Icon::Window).into_any_element(),
            None => MediaPlaceholder(Icon::Timer).into_any_element(),
        }
    }

    fn tiles(&self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let look = Look::of(cx);
        let choose = |index: usize| {
            act(cx, move |screen: &mut Self, _, cx| {
                screen.chosen = Some(index);
                cx.notify();
            })
        };
        let start = || act(cx, |screen: &mut Self, _, cx| screen.start(cx));
        let (columns, tiles): (u16, Vec<MediaTile>) = match self.kind {
            Kind::Screens => {
                let only = self.monitors.len() == 1;
                let tiles = self.monitors.iter().enumerate().map(|(i, monitor)| {
                    let size = words.size(monitor.area.width, monitor.area.height);
                    let detail = if monitor.primary { format!("{size}, {}", words.main()) } else { size };
                    let picture = self.picture_of(Seen::Monitor(monitor.id), cx);
                    MediaTile::new(("screen", i), picture, words.screen_number(i + 1), choose(i))
                        .detail(detail)
                        .selected(only || self.chosen == Some(i))
                        .on_open(start())
                });
                (2, tiles.collect())
            }
            Kind::Apps => {
                let tiles = self.programs.iter().enumerate().map(|(i, program)| {
                    let picture = self.picture_of(Seen::Window(program.window), cx);
                    let closer = program.clone();
                    let closer = act(cx, move |screen: &mut Self, _, cx| screen.look_closer(closer.clone(), cx));
                    MediaTile::new(("app", i), picture, program.title.clone(), choose(i))
                        .detail(words.size(program.area.width, program.area.height))
                        .selected(self.chosen == Some(i))
                        .on_open(closer)
                });
                (3, tiles.collect())
            }
            Kind::Tab => {
                let tiles = self.browser_windows().into_iter().enumerate().map(|(i, (browser, number, title))| {
                    let seen = window_of(&self.programs, title).map(|program| Seen::Window(program.window));
                    let picture = seen.and_then(|seen| self.pictures.get(&seen)).cloned().flatten();
                    let picture = move |corner| match picture {
                        Some(picture) => {
                            img(picture).size_full().object_fit(ObjectFit::Cover).rounded(corner).into_any_element()
                        }
                        None => MediaPlaceholder(Icon::PanelTop).into_any_element(),
                    };
                    MediaTile::new(("browser", i), picture, words.browser_window(browser.name, number), choose(i))
                        .detail(words.shows_now(title))
                        .selected(self.chosen.unwrap_or_default() == i)
                        .on_open(start())
                });
                (3, tiles.collect())
            }
            Kind::Region => (1, Vec::new()),
        };
        if tiles.is_empty() {
            let (title, hint) = match self.kind {
                Kind::Region => (words.region(), words.region_hint()),
                Kind::Tab => (words.no_browser(), words.no_browser_hint()),
                _ => (words.nothing_open(), words.nothing_open_hint()),
            };
            return EmptyState { title: title.into(), hint: hint.into() }.into_any_element();
        }
        div().grid().grid_cols(columns).gap(look.density.section_gap).children(tiles).into_any_element()
    }

    /// The browsers: the windows that are open, the ones that can be opened, and what comes next.
    fn tabs(&self, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let look = Look::of(cx);
        let part = |title: &'static str, kid: AnyElement| {
            let title = div().text(&look.text.label_13_strong).child(title);
            div().flex().flex_col().gap(look.density.row_gap).child(title).child(kid)
        };
        let shut = self.browsers.iter().filter(|browser| browser.windows.is_empty()).map(|browser| {
            let wanted = browser.clone();
            let open = act(cx, move |_: &mut Self, _, cx| {
                cx.emit(ChooseEvent::Record(Choice::Tab(wanted.clone())));
            });
            Button::new(browser.name, browser.name).icon(Icon::Globe).tone(Tone::Secondary).on_click(open)
        });
        let shut: Vec<Button> = shut.collect();
        let open = if self.browsers.is_empty() || !self.browser_windows().is_empty() {
            self.tiles(words, cx)
        } else {
            EmptyState { title: words.no_browser_open().into(), hint: words.no_browser_open_hint().into() }
                .into_any_element()
        };
        let shut = (!shut.is_empty()).then(|| {
            part(words.not_open(), div().flex().flex_wrap().gap(look.density.row_gap).children(shut).into_any_element())
        });
        div()
            .flex()
            .flex_col()
            .gap(look.density.region_gap)
            .child(part(words.open_now(), open))
            .children(shut)
            .child(hint(words.tab_hint(), cx))
            .into_any_element()
    }

    /// One app: the whole of it or a part, right on its picture.
    fn closer(closer: &Closer, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let area = closer.program.area;
        let whole = Rect::new(0.0, 0.0, f64::from(area.width), f64::from(area.height));
        let view = View::fitted(whole, closer.room.size, 1.0);
        let shown = ink::bounds(view, whole);
        let screen = cx.weak_entity();
        let measure = move |bounds: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            let _ = screen.update(cx, |screen: &mut Self, cx| {
                if let Some(closer) = screen.closer.as_mut().filter(|closer| closer.room != bounds) {
                    closer.room = bounds;
                    let screen = cx.weak_entity();
                    cx.defer(move |cx| drop(screen.update(cx, |_, cx| cx.notify())));
                }
            });
        };
        let picture = closer.picture.clone().map(|picture| {
            img(picture).absolute().left(shown.origin.x).top(shown.origin.y).w(shown.size.width).h(shown.size.height)
        });
        let frame = closer.part.map(|part| {
            let bounds = ink::bounds(view, part);
            let screen = cx.weak_entity();
            let handles = MarkHandles::sides("part", bounds, move |grab, _, cx| {
                let (handle, from) = (grab.handle, grab.press.position);
                let _ = screen.update(cx, |screen: &mut Self, _| {
                    if let Some(closer) = screen.closer.as_mut() {
                        closer.pull = Some((Some(handle), from, part));
                    }
                });
            });
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "the size of a window")]
            let (width, height) = (part.width().round() as u32, part.height().round() as u32);
            let note = div().absolute().left(bounds.origin.x).top(bounds.bottom() + look.density.row_gap);
            [
                // the dots of the frame lie over the handles that are taken hold of
                handles.into_any_element(),
                SelectionFrame::new(bounds).handles(true).shade().into_any_element(),
                note.child(ScreenNote::new(words.only_this_part(width, height))).into_any_element(),
            ]
        });
        let press = cx.listener(|screen: &mut Self, event: &MouseDownEvent, _, _| {
            if let Some(closer) = screen.closer.as_mut() {
                closer.pull = closer.part.map(|part| (None, event.position, part));
            }
        });
        let stage = div()
            .id("closer")
            .relative()
            .size_full()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, press)
            .child(canvas(measure, |_, (), _, _| {}).absolute().top_0().left_0().size_full())
            .children(picture)
            .children(frame.into_iter().flatten());
        WindowStage::new(stage)
    }

    fn pull(&mut self, event: &MouseMoveEvent, cx: &mut Context<'_, Self>) {
        let Some(closer) = self.closer.as_mut() else { return };
        let Some((side, from, before)) = closer.pull else { return };
        let area = closer.program.area;
        let whole = Rect::new(0.0, 0.0, f64::from(area.width), f64::from(area.height));
        let view = View::fitted(whole, closer.room.size, 1.0);
        let way = event.position - from;
        let way = kurbo::Vec2::new(f64::from(f32::from(way.x) / view.zoom), f64::from(f32::from(way.y) / view.zoom));
        let part = pull_frame(before, side, way, 0, whole);
        if part.width() >= f64::from(LEAST) && part.height() >= f64::from(LEAST) {
            closer.part = Some(part);
            cx.notify();
        }
    }

    /// Above the picture of one app: back to all, its name, and how much of it is taken.
    fn closer_bar(closer: &Closer, words: Words, cx: &Context<'_, Self>) -> WindowBar {
        let look = Look::of(cx);
        let back = act(cx, |screen: &mut Self, _, cx| {
            screen.closer = None;
            screen.look(cx);
            cx.notify();
        });
        let much = change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
            if let Some(closer) = screen.closer.as_mut() {
                closer.part = (*chosen == 1).then(|| middle(&closer.program));
                cx.notify();
            }
        });
        WindowBar::top()
            .child(Button::new("back", words.all_apps()).icon(Icon::Undo2).tone(Tone::Ghost).on_click(back))
            .child(div().min_w_0().truncate().text(&look.text.label_13_strong).child(closer.program.title.clone()))
            .child(div().flex_none().child(hint(words.size(closer.program.area.width, closer.program.area.height), cx)))
            .end(Segmented::new(
                "much",
                [words.whole_app(), words.only_a_part()],
                usize::from(closer.part.is_some()),
                much,
            ))
    }

    fn flag(
        id: &'static str,
        icon: Icon,
        label: &'static str,
        on: bool,
        field: fn(&mut Settings) -> &mut bool,
        cx: &Context<'_, Self>,
    ) -> Chip {
        let flip = change(cx, move |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.studio.update(cx, |studio, cx| {
                studio.change_settings(|settings| *field(settings) = on, cx);
            });
        });
        Chip::new(id, label, on, flip).icon(icon)
    }

    fn foot(&self, words: Words, cx: &Context<'_, Self>) -> WindowBar {
        let studio = self.studio.read(cx);
        let settings = studio.settings();
        let mut bar = WindowBar::bottom();
        if self.closer.is_some() {
            const SOUNDS: [AppSound; 3] = [AppSound::ThisApp, AppSound::Everything, AppSound::Off];
            let chosen = SOUNDS.iter().position(|sound| *sound == settings.app_sound).unwrap_or_default();
            let sound = change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                let sound = SOUNDS[*chosen];
                screen.studio.update(cx, |studio, cx| studio.change_settings(|s| s.app_sound = sound, cx));
            });
            let names = [words.this_app(), words.everything_heard(), words.off()];
            let hide = change(cx, |screen: &mut Self, on: &bool, _, cx| {
                screen.hide = *on;
                cx.notify();
            });
            bar = bar
                .child(hint(words.sound(), cx))
                .child(ChipGroup::new("app-sound", names, chosen, sound))
                .end(Chip::new("hide", words.hide_the_app(), self.hide, hide).icon(Icon::Window));
        }
        let source = match self.kind {
            Kind::Screens => Some(Source::Monitor),
            Kind::Apps => Some(Source::Window),
            Kind::Region => Some(Source::Region),
            // a tab cannot be pointed at on the screen
            Kind::Tab => None,
        };
        if let Some(source) = source.filter(|_| self.closer.is_none()) {
            let point = act(cx, move |_: &mut Self, _, cx| cx.emit(ChooseEvent::OnTheScreen(source)));
            let rates = change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                let fps = RATES[*chosen];
                screen.studio.update(cx, |studio, cx| studio.change_settings(|s| s.fps = fps, cx));
            });
            let [slow, middle, fast] = RATES;
            let names = [slow.to_string(), middle.to_string(), format!("{fast} fps")];
            let chosen = RATES.iter().position(|rate| *rate == settings.fps);
            bar = bar
                .child(
                    Button::new("point", words.pick_on_the_screen())
                        .icon(Icon::Pointer)
                        .tone(Tone::Link)
                        .on_click(point),
                )
                .end(ChipGroup::new("fps", names, chosen, rates));
        }
        bar = bar
            .end(Self::flag("camera", Icon::VideoCamera, words.webcam(), settings.webcam, |s| &mut s.webcam, cx))
            .end(Self::flag(
                "mic",
                Icon::Microphone,
                words.microphone(),
                settings.microphone,
                |s| &mut s.microphone,
                cx,
            ));
        if self.kind == Kind::Apps && self.closer.is_none() {
            // an app is recorded with its own sound, or with none; its page has more
            let flip = change(cx, |screen: &mut Self, on: &bool, _, cx| {
                let sound = if *on { AppSound::ThisApp } else { AppSound::Off };
                screen.studio.update(cx, |studio, cx| studio.change_settings(|s| s.app_sound = sound, cx));
            });
            let on = settings.app_sound != AppSound::Off;
            bar = bar.end(Chip::new("sound", words.system_sound(), on, flip).icon(Icon::Sound));
        } else if self.closer.is_none() {
            let flag = Self::flag(
                "sound",
                Icon::Sound,
                words.system_sound(),
                settings.system_sound,
                |s| &mut s.system_sound,
                cx,
            );
            bar = bar.end(flag);
        }
        let begin = act(cx, |screen: &mut Self, _, cx| screen.start(cx));
        let button = if self.kind == Kind::Tab {
            Button::new("start", words.go_to_the_browser()).icon(Icon::PanelTop).tone(Tone::Accent)
        } else {
            Button::new("start", words.start_recording()).icon(Icon::Record).tone(Tone::Danger)
        };
        bar.end(button.size(ButtonSize::Large).disabled(self.choice().is_none()).on_click(begin))
    }
}

impl Titled for ChooseScreen {
    fn title(&self, cx: &App) -> String {
        self.studio.read(cx).words().choose_what().to_owned()
    }

    fn closing(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) {
        cx.emit(ChooseEvent::Closed);
    }
}

impl Render for ChooseScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx).clone();
        let studio = self.studio.read(cx);
        let words = studio.words();
        let can = studio.system().capabilities;
        // what the system cannot do is not offered
        let kinds: Vec<Kind> = KINDS
            .into_iter()
            .filter(|kind| match kind {
                Kind::Apps => can.window_capture.is_ready(),
                Kind::Tab => can.tab_capture.is_ready(),
                Kind::Screens | Kind::Region => true,
            })
            .collect();
        let names = kinds.iter().map(|kind| match kind {
            Kind::Screens => words.screens(),
            Kind::Apps => words.apps(),
            Kind::Tab => words.browser_tab(),
            Kind::Region => words.region(),
        });
        let chosen = kinds.iter().position(|kind| *kind == self.kind).unwrap_or_default();
        let tabs = Segmented::new(
            "kind",
            names.collect::<Vec<_>>(),
            chosen,
            change(cx, move |screen: &mut Self, chosen: &usize, _, cx| screen.show(kinds[*chosen], cx)),
        )
        .fill();
        let title = title_bar(self, window, cx);
        let menus =
            (!can.app_menus.is_ready()).then(|| Note::new(words.menus_may_be_missing()).tone(NoteTone::Warning));
        let mut frame = WindowFrame::new().children(title);
        frame = if let Some(closer) = &self.closer {
            frame
                .child(Self::closer_bar(closer, words, cx))
                .child(Self::closer(closer, words, cx))
                .children(menus.map(|note| div().flex_none().p(look.density.panel_padding).child(note)))
        } else {
            let tab = self.kind == Kind::Tab;
            frame.child(
                div()
                    .id("choices")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(look.density.region_gap)
                    .p(look.density.card_padding)
                    .child(tabs)
                    .child(if tab { self.tabs(words, cx) } else { self.tiles(words, cx) }),
            )
        };
        let screen = cx.weak_entity();
        let (moves, ends) = (screen.clone(), screen);
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(
                |screen: &mut Self, event: &KeyDownEvent, _, cx| match event.keystroke.key.as_str() {
                    "escape" if screen.closer.take().is_some() => cx.notify(),
                    "escape" => cx.emit(ChooseEvent::Closed),
                    "enter" => screen.start(cx),
                    _ => {}
                },
            ))
            .child(everywhere(move |event: &MouseMoveEvent, _, cx| {
                let _ = moves.update(cx, |screen: &mut Self, cx| screen.pull(event, cx));
            }))
            .child(everywhere(move |_: &MouseUpEvent, _, cx| {
                let _ = ends.update(cx, |screen: &mut Self, _| {
                    if let Some(closer) = screen.closer.as_mut() {
                        closer.pull = None;
                    }
                });
            }))
            .child(frame.child(self.foot(words, cx)))
    }
}

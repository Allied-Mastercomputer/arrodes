//! Draws every screen without a monitor and leaves the pictures in `target/pictures`, to be held against the boards.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use allied_gpui::Look;
use am_tokens::window::{theme, COMFORTABLE};
use am_tokens::Shade;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::compose::Direction;
use arrodes_core::markup::{Document, Ink, Mark, Shape, Weight};
use arrodes_core::port::{Monitor, PortResult, Program, Screen, Shot};
use arrodes_core::settings::{Language, Source};
use arrodes_core::steps::Action;
use gpui_kit::{
    size, App, AppContext, Entity, HeadlessAppContext, Modifiers, MouseButton, Pixels, Render, Size, TestAppContext,
    VisualTestContext, Window,
};

use super::edit::EditEvent;
use super::place::View;
use super::{bar, card, done, edit, home, library, merge, pick, preferences, steps, thumbs};
use crate::studio::tests::{places, system, Asked, PretendShell};
use crate::studio::{Picking, Purpose, Studio};

const DESKTOP: Area = Area { left: 0, top: 0, width: 1280, height: 800 };
pub const REGION: Area = Area { left: 240, top: 160, width: 800, height: 420 };
pub const MONITOR: Monitor = Monitor { id: 1, area: DESKTOP, scale: 1.0, primary: true };

/// Something that looks like a page, so that shades and frames can be told from it.
fn page() -> Bitmap {
    let mut page = Bitmap::filled(DESKTOP.width, DESKTOP.height, [0xec, 0xf0, 0xee, 0xff]);
    page.put(&Bitmap::filled(DESKTOP.width, 72, [0x2c, 0x3b, 0x17, 0xff]), 0, 0);
    page.put(&Bitmap::filled(360, 260, [0xff, 0xff, 0xff, 0xff]), 280, 220);
    page.put(&Bitmap::filled(240, 48, [0x2c, 0x3b, 0x17, 0xff]), 740, 420);
    page
}

/// One large monitor with a page on it.
pub struct Desktop;

impl Desktop {
    pub fn whole() -> Shot {
        Shot { area: DESKTOP, picture: page(), pointer: None }
    }
}

impl Screen for Desktop {
    fn monitors(&self) -> Vec<Monitor> {
        vec![MONITOR]
    }

    fn windows(&self) -> Vec<Area> {
        vec![REGION]
    }

    fn programs(&self) -> Vec<Program> {
        self.windows().into_iter().map(|area| Program { window: 7, process: 70, title: "App".into(), area }).collect()
    }

    fn capture(&self, area: Area) -> PortResult<Shot> {
        Ok(Shot { area, picture: page(), pointer: None })
    }

    fn pointer(&self) -> (i32, i32) {
        (420, 300)
    }

    fn front_title(&self) -> Option<String> {
        None
    }
}

struct Album {
    cx: HeadlessAppContext,
    studio: Entity<Studio>,
    name: &'static str,
}

impl Album {
    fn new(shade: Shade, name: &'static str) -> Self {
        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(crate::brand::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(allied_gpui::init).unwrap();
        let theme = theme("github").unwrap();
        cx.update(|cx| Look::set(Look::new(theme, shade, &COMFORTABLE), cx));
        let (mut system, places) = (system(&Arc::new(Asked::default())), places(name));
        system.screen = Arc::new(Desktop);
        std::fs::create_dir_all(&places.pictures).unwrap();
        for file in ["2026-12-26 14.02.11.png", "2026-12-26 11.15.40.png", "2026-12-25 16.20.03.png"] {
            std::fs::write(places.pictures.join(file), "x").unwrap();
        }
        let studio = cx.new(|cx| Studio::new(system, Box::new(PretendShell::default()), places, cx));
        cx.run_until_parked();
        Self { cx, studio, name }
    }

    /// Draws a screen and keeps the picture. A screen of one flat colour has drawn nothing.
    fn take<V: Render + 'static>(
        &mut self,
        screen: &str,
        size: Size<Pixels>,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
    ) {
        let window = self.cx.open_window(size, build).unwrap();
        self.cx.run_until_parked();
        let picture = self.cx.capture_screenshot(window.into()).unwrap();
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/pictures").join(self.name);
        std::fs::create_dir_all(&folder).unwrap();
        picture.save(folder.join(format!("{screen}.png"))).unwrap();
        let first = picture.get_pixel(0, 0);
        assert!(picture.pixels().any(|pixel| pixel != first), "{screen} is empty");
    }
}

fn document() -> Document {
    let shot = Shot { area: DESKTOP, picture: page(), pointer: None };
    let mut document = Document::new(Arc::new(shot), REGION, true).unwrap();
    let mark = |shape, from, to| Mark { shape, from, to, ink: Ink::Red, weight: Weight::Medium };
    document.add(mark(Shape::Frame, (730.0, 410.0), (990.0, 480.0)));
    document.add(mark(Shape::Arrow, (560.0, 520.0), (720.0, 450.0)));
    document.add(mark(Shape::Text("Out of its card".into()), (420.0, 500.0), (420.0, 500.0)));
    document.add(mark(Shape::Blur, (300.0, 240.0), (460.0, 300.0)));
    document
}

fn draw_all(album: &mut Album) {
    let look = album.cx.update(|cx| Look::of(cx));
    let part = &look.part;
    let dialog = size(part.window_dialog_width, part.window_dialog_height);
    let page_size = size(part.window_page_width, part.window_page_height);
    let desktop = View::of_monitor(&MONITOR, (0, 0)).bounds(DESKTOP).size;
    let studio = album.studio.clone();
    let system = album.cx.update(|cx| studio.read(cx).system().clone());
    let small = album.cx.new(|_| thumbs::Thumbs::new(system));

    let (s, t) = (studio.clone(), small.clone());
    album.take("01-home", dialog, |window, cx| cx.new(|cx| home::HomeScreen::new(s, t, window, cx)));
    for (name, source, at) in [("02-pick", Source::Region, (420, 300)), ("12-monitors", Source::Monitor, (420, 300))] {
        let other = Monitor { id: 2, area: Area { left: 1280, ..DESKTOP }, primary: false, ..MONITOR };
        let picking = Picking {
            purpose: Purpose::Picture,
            source,
            shot: Arc::new(Shot { area: DESKTOP, picture: page(), pointer: None }),
            monitors: vec![MONITOR, other],
            windows: vec![REGION],
        };
        let s = studio.clone();
        album.take(name, desktop, |window, cx| {
            let state = cx.new(|_| pick::PickState::new(s, picking, at, false));
            cx.new(|cx| pick::PickScreen::new(state, MONITOR, window, cx))
        });
    }
    let s = studio.clone();
    album.take("03-edit", desktop, |window, cx| {
        cx.new(|cx| edit::EditScreen::new(s, document(), None, &MONITOR, window, cx))
    });
    let s = studio.clone();
    album.take("04-card", page_size, |window, cx| {
        let letters = s.read(cx).system().letters.clone();
        let pictures = card::CardPictures::of(&document(), &*letters);
        cx.new(|cx| card::PictureCard::new(s, document(), pictures, "a.png".into(), false, MONITOR, window, cx))
    });
    let s = studio.clone();
    album.take("06-done", page_size, |_, cx| {
        cx.new(|cx| done::DoneScreen::new(s, "2026-12-26 13.40.22.mp4".into(), cx))
    });
    let s = studio.clone();
    album.take("07-merge", page_size, |_, cx| {
        let screen = cx.new(|_| merge::MergeScreen::new(s));
        screen.update(cx, |screen, cx| {
            screen.add(page(), cx);
            screen.add(page(), cx);
        });
        screen
    });
    album.cx.update(|cx| {
        studio.update(cx, |studio, cx| {
            studio.edit_steps(
                |steps| {
                    let click = Action::Click { at: (860, 440), target: Some("Order".into()) };
                    steps.add(click, page(), DESKTOP, Language::English);
                    steps.add(Action::Shortcut("Ctrl + S".into()), page(), DESKTOP, Language::English);
                },
                cx,
            );
        });
    });
    let s = studio.clone();
    album.take("08-steps", page_size, |window, cx| cx.new(|cx| steps::StepsScreen::new(s, window, cx)));
    let s = studio.clone();
    album.take("04-notice", page_size, |window, cx| {
        let told =
            card::Told { title: "That did not work".into(), lines: vec!["clipboard: busy".into()], folder: true };
        let told = cx.new(|_| told);
        cx.new(|cx| card::NoticeCard::new(s, told, MONITOR, window, cx))
    });
    let s = studio.clone();
    album.take("09-replay", page_size, |window, cx| cx.new(|cx| card::ReplayCard::new(s, MONITOR, window, cx)));
    let (s, t) = (studio.clone(), small);
    album.take("10-library", page_size, |window, cx| cx.new(|cx| library::LibraryScreen::new(s, t, window, cx)));
    let s = studio.clone();
    album.take("11-settings", page_size, |window, cx| cx.new(|cx| preferences::PreferencesScreen::new(s, window, cx)));
    // a region is chosen, and nothing records yet
    album.cx.update(|cx| {
        studio.update(cx, |studio, cx| {
            studio.begin(Purpose::Video, cx);
            studio.picked(REGION, cx);
        });
    });
    album.cx.run_until_parked();
    let s = studio.clone();
    album.take("05-bar", page_size, |window, cx| cx.new(|cx| bar::RecordBar::new(s, MONITOR, window, cx)));
    let s = studio.clone();
    album.take("05-frame", desktop, |window, cx| cx.new(|cx| bar::RecordFrame::new(s, MONITOR, window, cx)));
}

#[test]
fn every_screen_draws_in_dark() {
    draw_all(&mut Album::new(Shade::Dark, "dark"));
}

#[test]
fn every_screen_draws_in_light() {
    draw_all(&mut Album::new(Shade::Light, "light"));
}

/// The marking screen in a window, with what it told in the end.
fn marking(cx: &mut TestAppContext) -> (Rc<RefCell<Vec<EditEvent>>>, &mut VisualTestContext) {
    let studio = cx.update(|cx| {
        allied_gpui::init(cx).unwrap();
        let (mut system, places) = (system(&Arc::new(Asked::default())), places("marking"));
        system.screen = Arc::new(Desktop);
        cx.new(|cx| Studio::new(system, Box::new(PretendShell::default()), places, cx))
    });
    let shot = Shot { area: DESKTOP, picture: page(), pointer: None };
    let document = Document::new(Arc::new(shot), REGION, true).unwrap();
    let (screen, cx) =
        cx.add_window_view(|window, cx| edit::EditScreen::new(studio, document, None, &MONITOR, window, cx));
    let told = Rc::new(RefCell::new(Vec::new()));
    let heard = told.clone();
    cx.update(|_, cx| {
        cx.subscribe(&screen, move |_, event: &EditEvent, _| heard.borrow_mut().push(event.clone())).detach();
    });
    cx.run_until_parked();
    (told, cx)
}

fn drag(cx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32)) {
    let view = View::of_monitor(&MONITOR, (0, 0));
    let (from, to, held) = (view.to_window(from), view.to_window(to), Modifiers::default());
    cx.simulate_mouse_move(from, None, held);
    cx.simulate_mouse_down(from, MouseButton::Left, held);
    cx.simulate_mouse_move(to, MouseButton::Left, held);
    cx.simulate_mouse_up(to, MouseButton::Left, held);
}

#[gpui_kit::test]
fn a_chosen_region_is_resized_and_moved_with_the_mouse(cx: &mut TestAppContext) {
    let (told, cx) = marking(cx);
    // the right edge outwards, the upper left corner inwards, then the whole frame
    drag(cx, (1040.0, 370.0), (1140.0, 370.0));
    drag(cx, (240.0, 160.0), (300.0, 200.0));
    drag(cx, (700.0, 400.0), (680.0, 390.0));
    cx.simulate_keystrokes("enter");
    let told = told.borrow();
    let Some(EditEvent::Done { document, .. }) = told.last() else { panic!("Enter did not finish") };
    assert_eq!(document.frame(), Area { left: 280, top: 190, width: 840, height: 380 });
}

#[gpui_kit::test]
fn escape_gives_the_picture_up(cx: &mut TestAppContext) {
    let (told, cx) = marking(cx);
    cx.simulate_keystrokes("escape");
    assert!(matches!(told.borrow().as_slice(), [EditEvent::Cancel]));
}

#[gpui_kit::test]
fn escape_puts_the_tool_down_before_it_gives_up(cx: &mut TestAppContext) {
    let (told, cx) = marking(cx);
    cx.simulate_keystrokes("a escape");
    assert!(told.borrow().is_empty());
    cx.simulate_keystrokes("escape");
    assert_eq!(told.borrow().len(), 1);
}

#[gpui_kit::test]
fn marks_are_not_dropped_by_one_press(cx: &mut TestAppContext) {
    let (told, cx) = marking(cx);
    cx.simulate_keystrokes("a");
    drag(cx, (400.0, 300.0), (600.0, 400.0));
    cx.simulate_keystrokes("escape escape");
    assert!(told.borrow().is_empty());
    cx.simulate_keystrokes("escape");
    assert_eq!(told.borrow().len(), 1);
}

/// Pictures that are joined stand beside or below each other, whatever their shape: none reaches into the next.
#[gpui_kit::test]
fn joined_pictures_never_cover_each_other(cx: &mut TestAppContext) {
    let studio = cx.update(|cx| {
        allied_gpui::init(cx).unwrap();
        let (system, places) = (system(&Arc::new(Asked::default())), places("joining"));
        cx.new(|cx| Studio::new(system, Box::new(PretendShell::default()), places, cx))
    });
    let (screen, cx) = cx.add_window_view(|_, _| merge::MergeScreen::new(studio));
    let page_size = cx.update(|_, cx| {
        let part = &Look::of(cx).part;
        size(part.window_page_width, part.window_page_height)
    });
    cx.simulate_resize(page_size);
    screen.update(cx, |screen, cx| {
        for (width, height) in [(1920, 1080), (400, 1200), (1600, 300), (1920, 1080)] {
            screen.add(Bitmap::filled(width, height, [90, 90, 90, 255]), cx);
        }
    });
    for direction in [Direction::Row, Direction::Column] {
        screen.update(cx, |screen, cx| {
            screen.stand(direction);
            cx.notify();
        });
        cx.run_until_parked();
        let pictures = ["picture 1", "picture 2", "picture 3", "picture 4"].map(|name| cx.debug_bounds(name).unwrap());
        for pair in pictures.windows(2) {
            assert!(!pair[0].is_empty());
            assert!(!pair[0].intersects(&pair[1]), "{direction:?}: {:?} covers {:?}", pair[0], pair[1]);
        }
    }
}

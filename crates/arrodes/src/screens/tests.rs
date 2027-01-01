//! Draws every screen without a monitor and leaves the pictures in `target/pictures`, to be held against the boards.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use allied_gpui::Look;
use am_tokens::window::{theme, COMFORTABLE};
use am_tokens::Shade;
use arrodes_common::easel::Pen;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::drawing::mark::{
    block_at, block_between, ArrowLook, HideLook, Kind, Mark, ShapeLook, Sign, Style, TextLook,
};
use arrodes_core::drawing::scene::{sign_size, text_size};
use arrodes_core::drawing::work::Work;
use arrodes_core::port::{Monitor, PortResult, Program, Screen, Seen, Shot};
use arrodes_core::project::{Event, Happening, Project, Stretch, Veil, VeilLook, Zoom, CAMERA, EVENTS};
use arrodes_core::reshape::Block;
use arrodes_core::settings::{Language, Source};
use arrodes_core::steps::Action;
use gpui_kit::{
    size, App, AppContext, Context, Entity, HeadlessAppContext, Modifiers, MouseButton, Pixels, Render, Size,
    TestAppContext, VisualTestContext, Window,
};

use super::draw::DrawEvent;
use super::place::View;
use super::{
    bar, camera, card, choose, done, draw, editor, face, home, live, pick, pin, preferences, shortcuts, steps, thumbs,
    welcome,
};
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

    fn preview(&self, _: Seen, (width, height): (u32, u32)) -> Option<Bitmap> {
        Some(page().fitted(width, height))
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
    ) -> image::RgbaImage {
        self.take_then(screen, size, build, |_, _| {})
    }

    /// The same, after something was done on the screen once it had all it reads.
    fn take_then<V: Render + 'static>(
        &mut self,
        screen: &str,
        size: Size<Pixels>,
        build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
        then: impl FnOnce(&mut V, &mut Context<'_, V>),
    ) -> image::RgbaImage {
        let window = self.cx.open_window(size, build).unwrap();
        self.cx.run_until_parked();
        window.update(&mut self.cx, |screen, _, cx| then(screen, cx)).unwrap();
        self.cx.run_until_parked();
        let picture = self.cx.capture_screenshot(window.into()).unwrap();
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/pictures").join(self.name);
        std::fs::create_dir_all(&folder).unwrap();
        picture.save(folder.join(format!("{screen}.png"))).unwrap();
        let first = picture.get_pixel(0, 0);
        assert!(picture.pixels().any(|pixel| pixel != first), "{screen} is empty");
        picture
    }
}

fn block(from: (f64, f64), to: (f64, f64)) -> Block {
    block_between(from.into(), to.into())
}

fn work() -> Work {
    let shot = Shot { area: DESKTOP, picture: page(), pointer: None };
    let mut work = Work::of_shot(Arc::new(shot), REGION, true).unwrap();
    let writer = Pen::new("Geist", []);
    let sheet = &mut work.hand.sheet;
    let marks = [
        Kind::Hide { look: HideLook::Blur, block: block((300.0, 240.0), (460.0, 300.0)) },
        Kind::Shape { look: ShapeLook::Rounded, block: block((730.0, 410.0), (990.0, 480.0)) },
        Kind::Arrow {
            look: ArrowLook::Curved,
            from: (560.0, 540.0).into(),
            to: (720.0, 450.0).into(),
            bend: Some((600.0, 460.0).into()),
        },
        Kind::Text {
            look: TextLook::Rounded,
            text: "Out of its card".into(),
            block: block_at((420.0, 540.0).into(), text_size(&writer, "Out of its card", &Style::default())),
        },
        Kind::Sign {
            sign: Sign::Number(1),
            block: block_at((1000.0, 390.0).into(), sign_size(Style::default().words)),
        },
    ];
    for kind in marks {
        sheet.add(Mark::new(kind, Style::default()));
    }
    work
}

fn recording() -> Project {
    let mut project = Project::new(1280, 720, 30, 144_000);
    project.edit.split(95_000);
    project.edit.zooms.push(Zoom::new(Stretch { from: 20_000, to: 56_000 }, 2.0));
    let when = Stretch { from: 26_000, to: 70_000 };
    project.edit.veils.push(Veil {
        name: "Phone number".into(),
        when,
        look: VeilLook::default(),
        left: 0.2,
        top: 0.4,
        width: 0.2,
        height: 0.1,
    });
    project
}

#[allow(clippy::too_many_lines, reason = "one after another, every screen there is")]
fn draw_all(album: &mut Album) {
    let look = album.cx.update(|cx| Look::of(cx));
    let part = &look.part;
    // as large as the desk opens them
    let around = look.density.card_padding;
    let dialog = size(part.dialog_width + around + around, part.window_page_height);
    let page_size = size(part.window_page_width, part.window_page_height);
    let home_size = size(part.window_home_width, part.window_home_height);
    let workshop = size(part.window_page_width / 3.0 * 4.0, part.window_page_height / 2.0 * 3.0);
    let desktop = View::of_monitor(&MONITOR, (0, 0)).bounds(DESKTOP).size;
    let studio = album.studio.clone();
    let system = album.cx.update(|cx| studio.read(cx).system().clone());
    let small = album.cx.new(|_| thumbs::Thumbs::new(system));

    let places = [
        (home::Place::Video, "01-home"),
        (home::Place::Picture, "01-home-picture"),
        (home::Place::Steps, "01-home-steps"),
        (home::Place::Moments, "09-moments"),
        (home::Place::EditPicture, "01-home-edit-picture"),
        (home::Place::EditVideo, "01-home-edit-video"),
        (home::Place::Library, "10-library"),
    ];
    for (place, name) in places {
        let (s, t) = (studio.clone(), small.clone());
        album.take(name, home_size, |window, cx| cx.new(|cx| home::HomeScreen::new(s, t, place, window, cx)));
    }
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
            let state = cx.new(|_| pick::PickState::new(s, picking, at, Vec::new()));
            cx.new(|cx| pick::PickScreen::new(state, MONITOR, window, cx))
        });
    }
    let s = studio.clone();
    album.take("03-draw-there", desktop, |window, cx| {
        cx.new(|cx| draw::DrawScreen::new(s, work(), draw::Place::There(MONITOR), false, window, cx))
    });
    let s = studio.clone();
    album.take("03-draw-region", desktop, |window, cx| {
        let shot = Shot { area: DESKTOP, picture: page(), pointer: None };
        let work = Work::of_shot(Arc::new(shot), Area { left: 80, width: 300, ..REGION }, true).unwrap();
        cx.new(|cx| draw::DrawScreen::new(s, work, draw::Place::There(MONITOR), false, window, cx))
    });
    let s = studio.clone();
    let typing = album.take("03-draw-typing", desktop, |window, cx| {
        let shot = Shot { area: DESKTOP, picture: page(), pointer: None };
        let work = Work::of_shot(Arc::new(shot), REGION, true).unwrap();
        cx.new(|cx| {
            let mut screen = draw::DrawScreen::new(s, work, draw::Place::There(MONITOR), false, window, cx);
            screen.types((700.0, 300.0), "Typed here", window, cx);
            screen
        })
    });
    // the field over the words shows none of its own: on this light ground there is only the red of the mark
    let letters = || (1426..1500).flat_map(|x| (614..650).map(move |y| (x, y))).map(|(x, y)| typing.get_pixel(x, y).0);
    assert!(letters().any(|[red, green, ..]| red > 200 && green < 120), "no words are seen");
    assert!(letters().all(|[red, ..]| red > 224), "the field shows letters of its own");
    let s = studio.clone();
    album.take("03-draw-window", workshop, |window, cx| {
        cx.new(|cx| draw::DrawScreen::new(s, work(), draw::Place::Window, false, window, cx))
    });
    let s = studio.clone();
    album.take("03-draw-narrowest", size(page_size.width * 0.8, page_size.height), |window, cx| {
        let s = s.clone();
        cx.new(|cx| draw::DrawScreen::new(s, work(), draw::Place::Window, false, window, cx))
    });
    let s = studio.clone();
    album.take("03-draw-narrowest-panel", size(page_size.width * 0.8, page_size.height), |window, cx| {
        cx.new(|cx| {
            let mut screen = draw::DrawScreen::new(s, work(), draw::Place::Window, false, window, cx);
            screen.show_panel();
            screen
        })
    });
    let s = studio.clone();
    album.take("03-draw-narrow", page_size, |window, cx| {
        cx.new(|cx| {
            let mut screen = draw::DrawScreen::new(s, work(), draw::Place::Window, false, window, cx);
            screen.types((700.0, 300.0), "Typed here", window, cx);
            screen
        })
    });
    for (name, size, count) in [("03-files", workshop, 3_u64), ("03-files-many", page_size, 9)] {
        let s = studio.clone();
        album.take(name, size, move |window, cx| {
            cx.new(|cx| {
                let mut screen = crate::screens::files::FilesScreen::new(s, window, cx);
                for number in 1..=count {
                    let file = (number % 3 == 1).then(|| format!("Error on ordering {number}.png").into());
                    let (work, unsaved) = (Box::new(work()), number % 3 == 2);
                    screen.add(
                        crate::screens::files::NewFile::Picture { number, work, file, join: false, unsaved },
                        window,
                        cx,
                    );
                }
                screen
            })
        });
    }
    let s = studio.clone();
    album.take("04-card", page_size, |window, cx| {
        let writer = s.read(cx).system().writer.clone();
        let pictures = card::CardPictures::of(&work(), &*writer);
        cx.new(|cx| card::PictureCard::new(s, work(), pictures, "a.png".into(), false, MONITOR, window, cx))
    });
    let s = studio.clone();
    album.take("06-done", page_size, |window, cx| {
        cx.new(|cx| done::DoneScreen::new(s, "2026-12-26 13.40.22.mp4".into(), window, cx))
    });
    let s = studio.clone();
    album.take("07-join", workshop, |window, cx| {
        let mut work = work();
        work.add_picture(page());
        cx.new(|cx| draw::DrawScreen::new(s, work, draw::Place::Window, true, window, cx))
    });
    let s = studio.clone();
    album.take("13-choose-apps", page_size, |window, cx| {
        cx.new(|cx| choose::ChooseScreen::new(s, Source::Window, None, window, cx))
    });
    let s = studio.clone();
    album.take("13-choose-screens", page_size, |window, cx| {
        cx.new(|cx| choose::ChooseScreen::new(s, Source::Monitor, None, window, cx))
    });
    let s = studio.clone();
    album.take("14-camera", page_size, |_, cx| cx.new(|cx| camera::CameraScreen::new(s, cx)));
    for (page, name) in [(1, "14-camera-picture"), (2, "14-camera-look"), (3, "14-camera-place")] {
        let s = studio.clone();
        let build = |_: &mut Window, cx: &mut App| cx.new(|cx| camera::CameraScreen::new(s, cx));
        album.take_then(name, page_size, build, |screen, cx| screen.turn_to(page, cx));
    }
    for (source, name) in [(Source::Tab, "13-choose-tab"), (Source::Region, "13-choose-region")] {
        let s = studio.clone();
        album.take(name, page_size, |window, cx| cx.new(|cx| choose::ChooseScreen::new(s, source, None, window, cx)));
    }
    let (s, app) = (studio.clone(), Desktop.programs().pop());
    album.take("13-choose-part", page_size, |window, cx| {
        cx.new(|cx| choose::ChooseScreen::new(s, Source::Window, app, window, cx))
    });
    let s = studio.clone();
    album.take("20-pinned", page_size, |_, cx| {
        cx.new(|cx| pin::PinScreen::new(s, work(), &page().fitted(480, 300), Some(REGION), MONITOR, cx))
    });
    let folder = album.studio.read_with(&album.cx, |studio, _| studio.video_folder().join("Error on ordering"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(Project::file(&folder), recording().to_text()).unwrap();
    std::fs::write(folder.join(CAMERA), "x").unwrap();
    let events = [
        Event { at: 12_000, what: Happening::Keys { shown: "Ctrl + S".into() } },
        Event { at: 49_000, what: Happening::Press { x: 200, y: 100 } },
        Event { at: 58_000, what: Happening::Mark },
    ];
    std::fs::write(folder.join(EVENTS), Event::write_all(&events)).unwrap();
    let names = ["camera", "keys", "none", "sound", "hide", "zoom", "part", "export", "crop", "text"];
    for (page, name) in names.into_iter().enumerate() {
        let (s, folder) = (studio.clone(), folder.clone());
        let build = |window: &mut Window, cx: &mut App| cx.new(|cx| editor::EditorScreen::new(s, folder, window, cx));
        album.take_then(&format!("15-editor-{name}"), workshop, build, |screen, cx| screen.turn_to(page, cx));
    }
    let s = studio.clone();
    album.take("16-shortcuts", page_size, |window, cx| cx.new(|cx| shortcuts::ShortcutsScreen::new(s, window, cx)));
    let s = studio.clone();
    album.take("17-welcome", dialog, |_, cx| cx.new(|cx| welcome::WelcomeScreen::new(s, cx)));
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
        let told = card::Told {
            title: "That did not work".into(),
            lines: vec!["The disk is full".into()],
            folder: true,
            keys: false,
        };
        let told = cx.new(|_| told);
        cx.new(|cx| card::NoticeCard::new(s, told, MONITOR, window, cx))
    });
    let pages = [
        (preferences::Page::Recording, "11-settings"),
        (preferences::Page::General, "11-settings-general"),
        (preferences::Page::Look, "11-settings-look"),
        (preferences::Page::Camera, "11-settings-camera"),
        (preferences::Page::Ring, "11-settings-ring"),
        (preferences::Page::Hotkeys, "11-settings-keys"),
        (preferences::Page::Files, "11-settings-files"),
    ];
    for (page, name) in pages {
        let (s, t) = (studio.clone(), small.clone());
        album.take(name, home_size, |window, cx| {
            cx.new(|cx| {
                let mut screen = home::HomeScreen::new(s, t, home::Place::Settings, window, cx);
                screen.settings(page, cx);
                screen
            })
        });
    }
    let s = studio.clone();
    album.take("04-video-card", page_size, |window, cx| {
        cx.new(|cx| {
            let mut card = card::ReplayCard::new(s, MONITOR, window, cx);
            card.show("a.mp4".into(), card::Made::Recorded, cx);
            card
        })
    });
    let picking = Picking {
        purpose: Purpose::Video,
        source: Source::Window,
        shot: Arc::new(Desktop::whole()),
        monitors: vec![MONITOR],
        windows: vec![REGION],
    };
    let s = studio.clone();
    album.take("02-pick-app", desktop, |window, cx| {
        let state = cx.new(|_| pick::PickState::new(s, picking, (420, 300), Desktop.programs()));
        cx.new(|cx| pick::PickScreen::new(state, MONITOR, window, cx))
    });
    // a region is chosen, and nothing records yet
    album.cx.update(|cx| {
        studio.update(cx, |studio, cx| {
            studio.set_source(Purpose::Video, Source::Region, cx);
            studio.begin(Purpose::Video, cx);
            studio.picked(REGION, cx);
        });
    });
    album.cx.run_until_parked();
    let s = studio.clone();
    album.take("05-bar", page_size, |window, cx| cx.new(|cx| bar::RecordBar::new(s, MONITOR, window, cx)));
    let s = studio.clone();
    album.take("18-live", page_size, |window, cx| cx.new(|cx| live::LiveBar::new(s, MONITOR, REGION, window, cx)));
    album.cx.update(|cx| studio.update(cx, |studio, cx| studio.change_settings(|s| s.webcam = true, cx)));
    let s = studio.clone();
    album.take("19-face", page_size, |window, cx| cx.new(|cx| face::FaceScreen::new(s, MONITOR, window, cx)));
    let s = studio.clone();
    album.take("05-frame", desktop, |window, cx| cx.new(|cx| bar::RecordFrame::new(s, MONITOR, window, cx)));
    album.cx.update(|cx| studio.update(cx, Studio::start_recording));
    album.cx.run_until_parked();
    let s = studio.clone();
    album.take("05-runs", page_size, |window, cx| cx.new(|cx| bar::RecordBar::new(s, MONITOR, window, cx)));
    let s = studio.clone();
    album.take("05-menu", page_size, |window, cx| {
        cx.new(|cx| {
            let mut bar = bar::RecordBar::new(s, MONITOR, window, cx);
            bar.open_menu(cx);
            bar
        })
    });
    album.cx.update(|cx| studio.update(cx, Studio::toggle_pause));
    let s = studio.clone();
    album.take("05-paused", page_size, |window, cx| cx.new(|cx| bar::RecordBar::new(s, MONITOR, window, cx)));
}

#[test]
fn every_screen_draws_in_dark() {
    draw_all(&mut Album::new(Shade::Dark, "dark"));
}

#[test]
fn every_screen_draws_in_light() {
    draw_all(&mut Album::new(Shade::Light, "light"));
}

/// The tools right where a picture was taken, with what they told in the end.
fn marking(cx: &mut TestAppContext) -> (Rc<RefCell<Vec<DrawEvent>>>, &mut VisualTestContext) {
    let studio = cx.update(|cx| {
        allied_gpui::init(cx).unwrap();
        let (mut system, places) = (system(&Arc::new(Asked::default())), places("marking"));
        system.screen = Arc::new(Desktop);
        cx.new(|cx| Studio::new(system, Box::new(PretendShell::default()), places, cx))
    });
    let shot = Shot { area: DESKTOP, picture: page(), pointer: None };
    let work = Work::of_shot(Arc::new(shot), REGION, true).unwrap();
    let place = draw::Place::There(MONITOR);
    let (screen, cx) = cx.add_window_view(|window, cx| draw::DrawScreen::new(studio, work, place, false, window, cx));
    let told = Rc::new(RefCell::new(Vec::new()));
    let heard = told.clone();
    cx.update(|_, cx| {
        cx.subscribe(&screen, move |_, event: &DrawEvent, _| heard.borrow_mut().push(event.clone())).detach();
    });
    cx.run_until_parked();
    (told, cx)
}

fn drag(cx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32)) {
    drag_with(cx, from, to, Modifiers::default());
}

fn drag_with(cx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32), held: Modifiers) {
    let view = View::of_monitor(&MONITOR, (0, 0));
    let (from, to) = (view.to_window(from), view.to_window(to));
    cx.simulate_mouse_move(from, None, held);
    cx.simulate_mouse_down(from, MouseButton::Left, held);
    cx.simulate_mouse_move(to, MouseButton::Left, held);
    cx.simulate_mouse_up(to, MouseButton::Left, held);
}

/// What was copied in the end.
fn copied(told: &Rc<RefCell<Vec<DrawEvent>>>) -> Work {
    match told.borrow().last() {
        Some(DrawEvent::Copy(work)) => work.clone(),
        _ => panic!("nothing was copied"),
    }
}

#[gpui_kit::test]
fn a_chosen_region_is_cut_with_the_mouse(cx: &mut TestAppContext) {
    let (told, cx) = marking(cx);
    cx.simulate_keystrokes("c");
    // the right edge outwards, the upper left corner inwards, then the whole frame
    drag(cx, (1040.0, 370.0), (1140.0, 370.0));
    drag(cx, (240.0, 160.0), (300.0, 200.0));
    drag(cx, (700.0, 400.0), (680.0, 390.0));
    cx.simulate_keystrokes("enter ctrl-c");
    assert_eq!(copied(&told).kept(), Area { left: 280, top: 190, width: 840, height: 380 });
}

#[gpui_kit::test]
fn a_region_is_moved_by_its_inside_and_stays_on_the_monitor(cx: &mut TestAppContext) {
    let (told, cx) = marking(cx);
    drag(cx, (600.0, 300.0), (650.0, 330.0));
    cx.simulate_keystrokes("ctrl-c");
    assert_eq!(copied(&told).kept(), Area { left: 290, top: 190, ..REGION });
    drag(cx, (600.0, 300.0), (-900.0, -900.0));
    cx.simulate_keystrokes("ctrl-c");
    assert_eq!(copied(&told).kept(), Area { left: 0, top: 0, ..REGION });
}

#[gpui_kit::test]
fn marks_stay_while_the_region_moves_and_shift_chooses_several(cx: &mut TestAppContext) {
    let (told, cx) = marking(cx);
    for from in [300.0, 500.0] {
        cx.simulate_keystrokes("r");
        drag(cx, (from, 300.0), (from + 100.0, 400.0));
    }
    let left = |work: &Work| work.hand.sheet.items().iter().map(|item| item.mark.bounds().x0).collect::<Vec<_>>();
    // beside the marks it is the region, on the line of one it is the mark
    cx.simulate_keystrokes("escape v");
    drag(cx, (800.0, 500.0), (820.0, 500.0));
    cx.simulate_keystrokes("ctrl-c");
    let first = copied(&told);
    assert_eq!(first.kept().left, REGION.left + 20);
    drag(cx, (300.0, 350.0), (330.0, 350.0));
    cx.simulate_keystrokes("escape ctrl-c");
    let second = copied(&told);
    assert_eq!(second.kept(), first.kept());
    assert_eq!((left(&second)[0] - left(&first)[0], left(&second)[1]), (30.0, left(&first)[1]));
    drag_with(cx, (290.0, 280.0), (700.0, 450.0), Modifiers::shift());
    cx.simulate_keystrokes("delete ctrl-c");
    let third = copied(&told);
    assert_eq!((third.hand.sheet.items().len(), third.kept()), (0, first.kept()));
}

#[gpui_kit::test]
fn only_the_monitor_with_the_mouse_is_drawn_again(cx: &mut TestAppContext) {
    let studio = cx.update(|cx| {
        allied_gpui::init(cx).unwrap();
        let (system, places) = (system(&Arc::new(Asked::default())), places("two-monitors"));
        cx.new(|cx| Studio::new(system, Box::new(PretendShell::default()), places, cx))
    });
    let other =
        Monitor { id: 2, area: Area { left: DESKTOP.width.cast_signed(), ..DESKTOP }, scale: 1.0, primary: false };
    let picking = Picking {
        purpose: Purpose::Picture,
        source: Source::Region,
        shot: Arc::new(Shot { area: DESKTOP, picture: page(), pointer: None }),
        monitors: vec![MONITOR, other],
        windows: Vec::new(),
    };
    let state = cx.new(|_| pick::PickState::new(studio, picking, (100, 100), Vec::new()));
    let [here, there] = [MONITOR, other].map(|monitor| {
        let state = state.clone();
        cx.add_window(|window, cx| pick::PickScreen::new(state, monitor, window, cx))
    });
    cx.run_until_parked();
    let moves = |window: gpui_kit::WindowHandle<pick::PickScreen>, place: (f32, f32)| {
        let before = [here, there].map(|window| window.read_with(cx, |screen, _| screen.drawn).unwrap());
        let view = View::of_monitor(&MONITOR, (0, 0));
        VisualTestContext::from_window(window.into(), cx).simulate_mouse_move(
            view.to_window(place),
            None,
            Modifiers::default(),
        );
        let after = [here, there].map(|window| window.read_with(cx, |screen, _| screen.drawn).unwrap());
        [after[0] > before[0], after[1] > before[1]]
    };
    assert_eq!(moves(here, (101.0, 100.0)), [true, false]);
    assert_eq!(moves(there, (50.0, 100.0)), [true, true], "the tools go along with the mouse");
    assert_eq!(moves(there, (51.0, 100.0)), [false, true]);
}

#[gpui_kit::test]
fn a_mark_is_drawn_moved_pulled_and_taken_back(cx: &mut TestAppContext) {
    let (told, cx) = marking(cx);
    cx.simulate_keystrokes("r");
    drag(cx, (400.0, 300.0), (600.0, 400.0));
    // it is chosen now: its line moves it, and its corner makes it larger
    drag(cx, (450.0, 300.0), (470.0, 320.0));
    drag(cx, (620.0, 420.0), (720.0, 520.0));
    cx.simulate_keystrokes("ctrl-c");
    // it is still chosen, and what is wanted is the picture with it
    assert!(matches!(told.borrow().as_slice(), [DrawEvent::Copy(_)]));
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("a");
    drag(cx, (300.0, 500.0), (420.0, 420.0));
    cx.simulate_keystrokes("ctrl-z ctrl-s");
    let told = told.borrow();
    let Some(DrawEvent::Save(work)) = told.last() else { panic!("nothing was saved") };
    let rooms: Vec<_> = work.hand.sheet.items().iter().map(|item| item.mark.bounds()).collect();
    assert_eq!(rooms.len(), 1, "the arrow was taken back");
    let room = rooms[0];
    let near = |a: f64, b: f64| (a - b).abs() < 12.0;
    assert!(near(room.x0, 420.0) && near(room.y0, 320.0) && near(room.x1, 720.0) && near(room.y1, 520.0), "{room:?}");
}

#[gpui_kit::test]
fn escape_puts_the_tool_down_before_it_gives_up(cx: &mut TestAppContext) {
    let (told, cx) = marking(cx);
    cx.simulate_keystrokes("a escape");
    assert!(told.borrow().is_empty());
    cx.simulate_keystrokes("escape");
    assert!(matches!(told.borrow().as_slice(), [DrawEvent::Close]));
}

#[gpui_kit::test]
fn marks_are_not_dropped_by_one_press(cx: &mut TestAppContext) {
    let (told, cx) = marking(cx);
    cx.simulate_keystrokes("a");
    drag(cx, (400.0, 300.0), (600.0, 400.0));
    // the mark is let go of, then the tool that stays in hand, and then it is said what would be lost
    cx.simulate_keystrokes("escape escape escape");
    assert!(told.borrow().is_empty());
    cx.simulate_keystrokes("escape");
    assert_eq!(told.borrow().len(), 1);
}

//! Records one tab of a browser. No program can see a single tab from outside, but the browser can share one, also while another
//! is in front. So a page of ours is opened in it, which asks for the tab and sends the video here. The page is served to this
//! computer only, under an address that nobody can guess.

use std::cell::Cell;
use std::fs::File;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use am_tokens::window::{
    theme, TextStyle, WindowLook, BORDER_WIDTH, COMFORTABLE, OPACITY, RADIUS, SIZE, TEXT_STYLES, THEMES,
};
use am_tokens::Shade;
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::Face;
use arrodes_core::health::Health;
use arrodes_core::library::UNFINISHED;
use arrodes_core::port::{
    Browser, Browsers, Extras, Films, PortError, PortResult, RecordPlan, Report, TabRecording, Take,
};
use arrodes_core::repository::LibraryRepository;
use arrodes_core::settings::{Appearance, Language};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::mixer::face_picture;

/// The page. It is one file, and asks for nothing from elsewhere.
const PAGE: &str = include_str!("../assets/tab.html");
/// How long the page waits for news before it asks again. Timers of a page that is not seen are slowed down; an answer is not.
const NEWS: Duration = Duration::from_secs(20);
/// How long the page waits for a new picture of the camera, and how often it is looked for.
const FACE_WAIT: Duration = Duration::from_secs(2);
const FACE_LOOK: Duration = Duration::from_millis(8);
/// More than the page tells about the tab.
const ABOUT: u64 = 1024;
/// More than one piece of video ever has.
const LARGEST: u64 = 256 * 1024 * 1024;

/// The same for the small picture.
const LARGEST_LOOK: u64 = 4 * 1024 * 1024;

/// How long the browser may take to send the end of a video.
const TAB_END: Duration = Duration::from_secs(15);

/// The page for one recording, in the colours of the app.
fn dressed_page(fps: u32, microphone: bool, name: &str, appearance: Appearance, language: Language) -> String {
    let look = theme(name).unwrap_or(THEMES[0]);
    let (scheme, colours) = match appearance {
        Appearance::Dark => ("dark", colours(look.on(Shade::Dark))),
        Appearance::Light => ("light", colours(look.on(Shade::Light))),
        Appearance::System => {
            let (dark, light) = (colours(look.on(Shade::Dark)), colours(look.on(Shade::Light)));
            ("dark light", format!("{dark}\n  @media (prefers-color-scheme: light) {{ {light} }}"))
        }
    };
    PAGE.replace("{fps}", &fps.to_string())
        .replace("{microphone}", &microphone.to_string())
        .replace("{scheme}", scheme)
        .replace("{language}", if language == Language::Vietnamese { "vi" } else { "en" })
        .replace("{look}", &format!("  {}\n  {colours}", sizes()))
}

/// The colours of one theme as the page names them.
fn colours(look: &WindowLook) -> String {
    let c = &look.colors;
    let all = [
        ("surface-ground", c.surface_ground),
        ("surface-hover", c.surface_hover),
        ("surface-sunken", c.surface_sunken),
        ("text-primary", c.text_primary),
        ("text-secondary", c.text_secondary),
        ("text-on-accent", c.text_on_accent),
        ("line-subtle", c.line_subtle),
        ("line-strong", c.line_strong),
        ("line-focus", c.line_focus),
        ("accent-default", c.accent_default),
        ("accent-strong", c.accent_strong),
        ("status-danger-bg", c.status_danger_bg),
        ("status-danger-fg", c.status_danger_fg),
        ("status-danger-solid", c.status_danger_solid),
        ("status-danger-on-solid", c.status_danger_on_solid),
    ];
    let all = all.map(|(name, colour)| format!("--{name}: #{:08x}", colour.to_hex()));
    format!(":root {{ {} }}", all.join("; "))
}

/// The sizes and the letters, which no theme changes.
fn sizes() -> String {
    let (d, s, r) = (&COMFORTABLE, &SIZE, &RADIUS);
    let all = [
        ("row-gap", d.row_gap),
        ("inline-gap", d.inline_gap),
        ("section-gap", d.section_gap),
        ("card-padding", d.card_padding),
        ("item-padding-y", d.item_padding_y),
        ("control-height", d.control_height),
        ("inset-wide", d.inset_wide),
        ("icon", d.icon),
        ("control-xs", d.control_xs),
        ("control-lg", d.control_lg),
        ("control-padding-lg", d.control_padding_lg),
        ("shell-header", s.shell_header),
        ("dialog-narrow", s.dialog_narrow),
        ("radius-control-lg", r.control_lg),
        ("radius-card", r.card),
        ("radius-pill", r.pill),
        ("line", BORDER_WIDTH.default),
        ("line-wide", BORDER_WIDTH.focus),
    ];
    let t = &TEXT_STYLES;
    let texts = [
        ("heading-24", &t.heading_24),
        ("copy-14", &t.copy_14),
        ("copy-13", &t.copy_13),
        ("label-13", &t.label_13),
        ("label-13-strong", &t.label_13_strong),
        ("label-12-strong", &t.label_12_strong),
        ("button-16", &t.button_16),
    ];
    let lengths = all.into_iter().map(|(name, length)| format!("--{name}: {length}px"));
    let letters = texts.into_iter().map(|(name, style)| format!("--{name}: {}", letters(style)));
    let opacity = format!("--opacity-hover: {}", OPACITY.hover);
    let all: Vec<String> = lengths.chain(letters).chain([opacity]).collect();
    format!(":root {{ {} }}", all.join("; "))
}

/// A text style as the shorthand of a page.
fn letters(style: &TextStyle) -> String {
    let families: Vec<String> = style.families.iter().map(|family| format!("\"{family}\"")).collect();
    format!("{} {}px/{}px {}, system-ui, sans-serif", style.weight, style.size, style.line_height, families.join(", "))
}

/// Records tabs with any browser and anything that can complete a video.
pub struct TabRecorder {
    browsers: Arc<dyn Browsers>,
    films: Arc<dyn Films>,
    library: Arc<dyn LibraryRepository>,
}

impl TabRecorder {
    pub fn new(browsers: Arc<dyn Browsers>, films: Arc<dyn Films>, library: Arc<dyn LibraryRepository>) -> Self {
        Self { browsers, films, library }
    }
}

impl TabRecording for TabRecorder {
    fn start(&self, browser: &Browser, plan: RecordPlan) -> PortResult<Box<dyn Take>> {
        let failed = |e| PortError::failed("video file", e);
        plan.path.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(failed)?;
        let name = plan.path.file_name().unwrap_or_default().to_string_lossy();
        let writing = plan.path.with_file_name(format!("{UNFINISHED}{name}"));
        let mut key = [0; 16];
        getrandom::fill(&mut key).map_err(|e| PortError::failed("browser", e))?;
        let page = dressed_page(plan.fps, plan.extras.microphone, &plan.theme, plan.appearance, plan.language);
        let tab = Tab::open(&writing, &format!("{:032x}", u128::from_ne_bytes(key)), page).map_err(failed)?;
        tab.shared.change(|state| {
            (state.microphone, state.sound) = (plan.extras.microphone, plan.extras.system_sound);
            state.area = (plan.area.width, plan.area.height);
        });
        self.browsers.open(browser, tab.address())?;
        let (films, library) = (self.films.clone(), self.library.clone());
        Ok(Box::new(TabTake {
            tab,
            films,
            library,
            writing,
            path: plan.path,
            since: Cell::default(),
            held: None,
            skipped: Duration::ZERO,
            marks: Vec::new(),
        }))
    }
}

/// One tab, which the browser records as it is.
struct TabTake {
    tab: Tab,
    films: Arc<dyn Films>,
    library: Arc<dyn LibraryRepository>,
    writing: PathBuf,
    path: PathBuf,
    /// Since when it records: the person takes a while to choose the tab.
    since: Cell<Option<Instant>>,
    held: Option<Instant>,
    /// How long it stood still before.
    skipped: Duration,
    marks: Vec<Duration>,
}

impl Take for TabTake {
    fn pause(&mut self, paused: bool) {
        self.tab.pause(paused);
        if paused {
            self.held.get_or_insert_with(Instant::now);
        } else if let Some(held) = self.held.take() {
            // nothing was recorded before a tab was chosen, so no time is left out of it either
            self.skipped += self.since.get().map_or(Duration::ZERO, |since| held.max(since).elapsed());
        }
    }

    fn switch(&mut self, extras: Extras) {
        self.tab.shared.change(|state| (state.microphone, state.sound) = (extras.microphone, extras.system_sound));
    }

    fn has_ended(&self) -> bool {
        self.tab.stage() == Stage::Ended
    }

    /// The page lays it over the pictures: it is the browser that makes the video.
    fn draw_over(&mut self, drawing: Option<Arc<Bitmap>>) {
        self.tab.draw(drawing);
    }

    fn look(&self) -> Option<(u64, Arc<Bitmap>)> {
        let state = self.tab.shared.state();
        state.look.clone().map(|look| (state.tabs, look))
    }

    fn show_face(&mut self, face: Option<Face>) {
        self.tab.shared.change(|state| state.face = face);
    }

    fn mark(&mut self) {
        if let Some(since) = self.since.get().filter(|_| self.held.is_none()) {
            self.marks.push(since.elapsed().saturating_sub(self.skipped));
        }
    }

    /// The browser keeps the tab awake, wherever the person is.
    fn hide_app(&mut self, _: bool) -> PortResult<()> {
        Err(PortError::Unsupported)
    }

    fn health(&self) -> Health {
        let free = self.writing.parent().and_then(|folder| self.library.free(folder));
        let choosing = self.tab.stage() == Stage::Choosing;
        if !choosing && self.since.get().is_none() {
            self.since.set(Some(Instant::now()));
        }
        Health { bytes: self.library.size(&self.writing), free, choosing, tab: self.tab.size(), ..Health::default() }
    }

    fn finish(self: Box<Self>) -> PortResult<Report> {
        let Self { tab, films, library, writing, path, marks, since, skipped, .. } = *self;
        let begun = tab.stage() != Stage::Choosing;
        let fault = tab.finish(TAB_END);
        drop(tab);
        tracing::info!("tab: finished, begun {begun}, {} bytes, fault {fault:?}", library.size(&writing));
        if !begun {
            library.remove(&writing)?;
            return Err(PortError::NoTab);
        }
        if library.size(&writing) == 0 {
            library.remove(&writing)?;
            return Err(PortError::failed("browser", fault.unwrap_or_else(|| "it sent no video".to_owned())));
        }
        let length = match films.copy(&[&writing], &path) {
            Ok(length) => {
                library.remove(&writing)?;
                length
            }
            Err(error) => {
                // what the browser made can be watched as it is; it must not be lost because it cannot be copied
                tracing::warn!("tab: the video is kept as the browser made it: {error}");
                std::fs::rename(&writing, &path).map_err(|e| PortError::failed("video file", e))?;
                since.get().map_or(Duration::ZERO, |since| since.elapsed().saturating_sub(skipped))
            }
        };
        Ok(Report { path, length, marks, problems: fault.into_iter().collect() })
    }
}

/// How far it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Stage {
    /// The page is open or about to be; no tab was chosen yet.
    #[default]
    Choosing,
    Recording,
    /// It is over: here, in the page or in the browser.
    Ended,
}

#[derive(Default)]
#[allow(clippy::struct_excessive_bools, reason = "each is asked for by itself")]
struct State {
    stage: Stage,
    paused: bool,
    stop: bool,
    /// Whether the last piece has come.
    whole: bool,
    fault: Option<String>,
    /// Counts the changes the page has to know.
    news: u64,
    /// How large the pictures of the tab are, when the page can lay something over them.
    size: Option<(u32, u32)>,
    /// What is laid over them, and its number, which is 0 for nothing.
    drawing: Option<Arc<Bitmap>>,
    drawn: u64,
    drawings: u64,
    /// What is heard in the video.
    microphone: bool,
    sound: bool,
    /// Laid over the pictures by the page too; its place is one in a video as large as `area`.
    face: Option<Face>,
    area: (u32, u32),
    /// What the tab shows now, made small.
    look: Option<Arc<Bitmap>>,
    /// Counts the tabs that were shared one after the other.
    tabs: u64,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state();
        change(&mut state);
        state.news += 1;
        self.changed.notify_all();
    }
}

/// The recording of a tab. Dropping it closes the address.
struct Tab {
    shared: Arc<Shared>,
    server: Arc<Server>,
    address: String,
    work: Option<JoinHandle<()>>,
}

impl Tab {
    /// Waits for the page and writes what it sends to `path`. `key` is a secret made for this one recording.
    fn open(path: &Path, key: &str, page: String) -> std::io::Result<Self> {
        let file = File::create(path)?;
        let server = Arc::new(Server::http("127.0.0.1:0").map_err(std::io::Error::other)?);
        let port = server.server_addr().to_ip().map_or_default(|address| address.port());
        let shared = Arc::new(Shared::default());
        let desk = Desk { shared: shared.clone(), root: format!("/{key}/"), page };
        let (listener, file) = (server.clone(), Arc::new(Mutex::new(file)));
        let work = std::thread::spawn(move || {
            let desk = Arc::new(desk);
            for request in listener.incoming_requests() {
                let (desk, file) = (desk.clone(), file.clone());
                // the page waits for news in one request while it sends video in another
                std::thread::spawn(move || desk.answer(request, &file));
            }
        });
        Ok(Self { shared, server, address: format!("http://127.0.0.1:{port}/{key}/"), work: Some(work) })
    }

    /// What the browser has to open.
    fn address(&self) -> &str {
        &self.address
    }

    fn stage(&self) -> Stage {
        self.shared.state().stage
    }

    fn pause(&self, paused: bool) {
        self.shared.change(|state| state.paused = paused);
    }

    fn size(&self) -> Option<(u32, u32)> {
        self.shared.state().size
    }

    fn draw(&self, drawing: Option<Arc<Bitmap>>) {
        self.shared.change(|state| {
            state.drawings += 1;
            state.drawn = if drawing.is_some() { state.drawings } else { 0 };
            state.drawing = drawing;
        });
    }

    /// Ends the recording and waits until its last piece has come, at most `longest`. Tells what went wrong, if anything.
    fn finish(&self, longest: Duration) -> Option<String> {
        self.shared.change(|state| state.stop = true);
        let state = self.shared.state();
        let waiting = |state: &mut State| state.stage != Stage::Choosing && !state.whole;
        let (mut state, late) =
            self.shared.changed.wait_timeout_while(state, longest, waiting).unwrap_or_else(PoisonError::into_inner);
        state.stage = Stage::Ended;
        state
            .fault
            .take()
            .or_else(|| late.timed_out().then(|| "the browser did not send the end of the video".to_owned()))
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        self.shared.change(|state| state.stop = true);
        self.server.unblock();
        if let Some(work) = self.work.take() {
            let _ = work.join();
        }
    }
}

/// Answers the page.
struct Desk {
    shared: Arc<Shared>,
    root: String,
    page: String,
}

impl Desk {
    fn answer(&self, mut request: Request, file: &Mutex<File>) {
        let asked = request.url().strip_prefix(&self.root).map(str::to_owned);
        let answer = match (request.method(), asked.as_deref()) {
            (Method::Get, Some("")) => {
                tracing::info!("tab: the browser opened the page");
                page(&self.page)
            }
            (Method::Get, Some(news)) if news.starts_with("news?") => text(&self.news(news), 200),
            (Method::Get, Some(asked)) if asked.starts_with("face?") => {
                let seen = asked.trim_start_matches("face?").parse().unwrap_or_default();
                self.face(seen).map_or_else(|| text("", 404), Response::from_data)
            }
            (Method::Get, Some(asked)) if asked.starts_with("drawing?") => {
                let drawing = self.shared.state().drawing.clone();
                drawing.and_then(|drawing| png(&drawing)).map_or_else(|| text("", 404), picture)
            }
            (Method::Post, Some("begun")) => {
                let mut about = String::new();
                let _ = request.as_reader().take(ABOUT).read_to_string(&mut about);
                tracing::info!("tab: one was chosen, and it records: {about}");
                let size = size_of(&about);
                self.shared.change(|state| (state.stage, state.size) = (Stage::Recording, size));
                text("", 200)
            }
            (Method::Post, Some("said")) => {
                let mut about = String::new();
                let _ = request.as_reader().take(ABOUT).read_to_string(&mut about);
                tracing::info!("tab: the page says: {about}");
                text("", 200)
            }
            (Method::Post, Some("size")) => {
                let mut about = String::new();
                let _ = request.as_reader().take(ABOUT).read_to_string(&mut about);
                let size = size_of(&about);
                self.shared.change(|state| state.size = size);
                text("", 200)
            }
            (Method::Post, Some("look")) => {
                let mut file = Vec::new();
                let _ = request.as_reader().take(LARGEST_LOOK).read_to_end(&mut file);
                // it is no news for the page
                if let Some(look) = read_png(&file) {
                    self.shared.state().look = Some(Arc::new(look));
                }
                text("", 200)
            }
            (Method::Post, Some("another")) => {
                let mut state = self.shared.state();
                (state.tabs, state.look) = (state.tabs + 1, None);
                drop(state);
                text("", 200)
            }
            (Method::Post, Some("piece")) => match write(&mut request, file) {
                Ok(()) => text("", 200),
                Err(error) => {
                    tracing::warn!("tab: a piece was not written: {error}");
                    self.shared.change(|state| (state.fault, state.stop) = (Some(error.to_string()), true));
                    text("", 507)
                }
            },
            (Method::Post, Some("ended")) => {
                tracing::info!("tab: the browser says it is over");
                self.shared.change(|state| (state.stage, state.whole) = (Stage::Ended, true));
                text("", 200)
            }
            // also for a wrong key: nothing tells that something is here
            _ => text("", 404),
        };
        let _ = request.respond(answer);
    }

    /// What the page has to do, as soon as that is something else than it knows.
    fn news(&self, asked: &str) -> String {
        let known: u64 = asked.trim_start_matches("news?").parse().unwrap_or_default();
        let (state, _) = self
            .shared
            .changed
            .wait_timeout_while(self.shared.state(), NEWS, |state| state.news <= known && !state.stop)
            .unwrap_or_else(PoisonError::into_inner);
        let wish = match (state.stop, state.paused) {
            (true, _) => "stop",
            (false, true) => "pause",
            (false, false) => "go",
        };
        let flags = [(state.microphone, 'm'), (state.sound, 's'), (state.face.is_some(), 'f')];
        let flags: String = flags.into_iter().map(|(on, flag)| if on { flag } else { '-' }).collect();
        format!("{} {} {flags} {wish}", state.news, state.drawn)
    }

    /// The face made of a picture of the camera that the page has not seen yet: five numbers, which are that of the picture, the
    /// place and the size, and then its pixels.
    fn face(&self, seen: u64) -> Option<Vec<u8>> {
        let until = Instant::now() + FACE_WAIT;
        loop {
            let (face, area, size) = {
                let state = self.shared.state();
                (state.face.clone().filter(|_| !state.stop)?, state.area, state.size?)
            };
            if let Some((number, picture)) = face.camera.newest().filter(|(number, _)| *number != seen) {
                let place = placed(face.place, area, size);
                let made = face_picture(&picture, Area { left: 0, top: 0, ..place }, face.look, 1.0)?;
                let mut bytes = Vec::new();
                bytes.extend(u32::try_from(number).unwrap_or_default().to_le_bytes());
                bytes.extend([place.left, place.top].into_iter().flat_map(i32::to_le_bytes));
                bytes.extend([made.width(), made.height()].into_iter().flat_map(u32::to_le_bytes));
                bytes.extend(plain_rgba(&made));
                return Some(bytes);
            }
            if Instant::now() > until {
                return None;
            }
            std::thread::sleep(FACE_LOOK);
        }
    }
}

/// The size the page tells, when it can lay a drawing over the pictures.
fn size_of(about: &str) -> Option<(u32, u32)> {
    let mut words = about.split_whitespace();
    let (width, height) = (words.next()?.parse().ok()?, words.next()?.parse().ok()?);
    (words.next()? == "draws" && width > 0 && height > 0).then_some((width, height))
}

/// The place of the face in pictures of another size and shape: its middle stays at the same share of both sides.
fn placed(place: Area, area: (u32, u32), size: (u32, u32)) -> Area {
    let share = f64::from(size.0) / f64::from(area.0.max(1));
    let (width, height) = (f64::from(place.width) * share, f64::from(place.height) * share);
    let middle = |at: i32, long: u32, whole: u32, now: u32| {
        (f64::from(at) + f64::from(long) / 2.0) / f64::from(whole.max(1)) * f64::from(now)
    };
    let x = middle(place.left, place.width, area.0, size.0).min(f64::from(size.0) - width / 2.0).max(width / 2.0);
    let y = middle(place.top, place.height, area.1, size.1).min(f64::from(size.1) - height / 2.0).max(height / 2.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a place in a picture")]
    Area {
        left: (x - width / 2.0).round() as i32,
        top: (y - height / 2.0).round() as i32,
        width: width.round() as u32,
        height: height.round() as u32,
    }
}

/// The colours as a browser wants them: as they are, and not multiplied by how much they cover.
fn plain_rgba(drawing: &Bitmap) -> Vec<u8> {
    let mut rgba = drawing.rgba();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let cover = u32::from(pixel[3]);
        if cover > 0 && cover < 255 {
            for colour in &mut pixel[..3] {
                *colour = u8::try_from((u32::from(*colour) * 255 / cover).min(255)).unwrap_or(255);
            }
        }
    }
    rgba
}

/// A drawing as a file for the browser.
fn png(drawing: &Bitmap) -> Option<Vec<u8>> {
    let rgba = plain_rgba(drawing);
    let mut file = Vec::new();
    let encoder = PngEncoder::new_with_quality(&mut file, CompressionType::Fast, FilterType::NoFilter);
    encoder.write_image(&rgba, drawing.width(), drawing.height(), ExtendedColorType::Rgba8).ok()?;
    Some(file)
}

fn read_png(file: &[u8]) -> Option<Bitmap> {
    let picture = image::load_from_memory_with_format(file, image::ImageFormat::Png).ok()?.into_rgba8();
    Bitmap::from_rgba(picture.width(), picture.height(), picture.into_raw())
}

fn picture(file: Vec<u8>) -> Answer {
    let kind = Header::from_bytes("Content-Type", "image/png").ok();
    kind.into_iter().fold(Response::from_data(file), Response::with_header)
}

fn write(request: &mut Request, file: &Mutex<File>) -> std::io::Result<()> {
    let mut piece = Vec::new();
    request.as_reader().take(LARGEST).read_to_end(&mut piece)?;
    file.lock().unwrap_or_else(PoisonError::into_inner).write_all(&piece)
}

type Answer = Response<Cursor<Vec<u8>>>;

fn text(words: &str, status: u16) -> Answer {
    Response::from_string(words).with_status_code(status)
}

fn page(page: &str) -> Answer {
    let headers = [
        ("Content-Type", "text/html; charset=utf-8"),
        ("Cache-Control", "no-store"),
        ("Referrer-Policy", "no-referrer"),
        (
            "Content-Security-Policy",
            "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'",
        ),
    ];
    let headers = headers.into_iter().filter_map(|(name, value)| Header::from_bytes(name, value).ok());
    headers.fold(Response::from_string(page), Response::with_header)
}

#[cfg(test)]
mod tests {
    use std::net::TcpStream;

    use super::*;

    const KEY: &str = "a-key-for-tests";

    fn ask(tab: &Tab, method: &str, place: &str, body: &str) -> String {
        let host = tab.address().trim_start_matches("http://").split('/').next().unwrap();
        let mut line = TcpStream::connect(host).unwrap();
        let length = body.len();
        write!(
            line,
            "{method} {place} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{body}"
        )
        .unwrap();
        let mut answer = String::new();
        line.read_to_string(&mut answer).unwrap();
        answer
    }

    fn at(place: &str) -> String {
        format!("/{KEY}/{place}")
    }

    fn opened(name: &str) -> (Tab, PathBuf) {
        let path = std::env::temp_dir().join(format!("arrodes-tab-{name}-{}.mp4", std::process::id()));
        (
            Tab::open(&path, KEY, dressed_page(30, true, "github", Appearance::System, Language::Vietnamese)).unwrap(),
            path,
        )
    }

    #[test]
    fn a_tab_is_recorded_from_the_choice_to_the_last_piece() {
        let (tab, path) = opened("whole");
        assert!(ask(&tab, "GET", &at(""), "").contains("getDisplayMedia"));
        assert_eq!(tab.stage(), Stage::Choosing);
        assert_eq!(tab.size(), None);
        ask(&tab, "POST", &at("begun"), "640 360 draws video/mp4");
        assert_eq!((tab.stage(), tab.size()), (Stage::Recording, Some((640, 360))));
        ask(&tab, "POST", &at("piece"), "one ");
        tab.pause(true);
        assert!(ask(&tab, "GET", &at("news?0"), "").ends_with("pause"));
        std::thread::scope(|both| {
            let ended = both.spawn(|| tab.finish(Duration::from_secs(10)));
            assert!(ask(&tab, "GET", &at("news?2"), "").ends_with("stop"));
            ask(&tab, "POST", &at("piece"), "two");
            ask(&tab, "POST", &at("ended"), "");
            assert_eq!(ended.join().unwrap(), None);
        });
        assert_eq!(std::fs::read_to_string(path).unwrap(), "one two");
    }

    #[test]
    fn a_page_without_a_tab_hears_that_it_is_over() {
        let (tab, _) = opened("over");
        assert!(ask(&tab, "POST", &at("said"), "no tab was shared").starts_with("HTTP/1.1 200"));
        assert_eq!(tab.stage(), Stage::Choosing);
        std::thread::scope(|both| {
            let heard = both.spawn(|| ask(&tab, "GET", &at("news?0"), ""));
            assert_eq!(tab.finish(Duration::from_secs(10)), None);
            assert!(heard.join().unwrap().ends_with("stop"));
        });
    }

    #[test]
    fn a_small_picture_of_the_tab_comes_and_goes_with_it() {
        let (tab, _) = opened("look");
        let file = png(&Bitmap::filled(4, 2, [1, 2, 3, 255])).unwrap();
        let read = read_png(&file).unwrap();
        assert_eq!((read.width(), read.height(), read.rgba()[..4].to_vec()), (4, 2, vec![3, 2, 1, 255]));
        assert!(read_png(b"no picture").is_none());
        ask(&tab, "POST", &at("look"), "no picture");
        assert!(tab.shared.state().look.is_none());
        tab.shared.state().look = Some(Arc::new(read));
        ask(&tab, "POST", &at("another"), "");
        let state = tab.shared.state();
        assert_eq!((state.look.is_none(), state.tabs), (true, 1));
        // the tab asks for it too when it goes
        drop(state);
    }

    #[test]
    fn the_page_gets_what_is_drawn() {
        let (tab, _) = opened("drawn");
        ask(&tab, "POST", &at("begun"), "640 360 plain video/mp4");
        assert_eq!(tab.size(), None, "this browser cannot lay it over the pictures");
        assert!(ask(&tab, "GET", &at("drawing?1"), "").starts_with("HTTP/1.1 404"));
        tab.draw(Some(Arc::new(Bitmap::filled(4, 4, [0, 0, 128, 128]))));
        assert!(ask(&tab, "GET", &at("news?1"), "").ends_with("2 1 --- go"));
        tab.draw(None);
        assert!(ask(&tab, "GET", &at("news?2"), "").ends_with("3 0 --- go"));
        let file = png(&Bitmap::filled(4, 4, [0, 0, 128, 128])).unwrap();
        let seen = image::load_from_memory(&file).unwrap().to_rgba8();
        assert_eq!(seen.get_pixel(1, 1).0, [255, 0, 0, 128]);
    }

    #[test]
    fn the_face_stands_at_the_same_share_of_a_smaller_picture() {
        let place = Area { left: 1600, top: 800, width: 200, height: 200 };
        let there = placed(place, (1920, 1080), (960, 600));
        assert_eq!(there, Area { left: 800, top: 450, width: 100, height: 100 });
        let corner = placed(Area { left: 1720, top: 880, ..place }, (1920, 1080), (960, 300));
        assert_eq!((corner.left + 100, corner.top + 100), (960, 300), "it is never cut off");
    }

    #[test]
    fn nobody_without_the_key_gets_in() {
        let (tab, path) = opened("key");
        for place in ["/", "/wrong/", "/wrong/piece"] {
            assert!(ask(&tab, "GET", place, "").starts_with("HTTP/1.1 404"));
            assert!(ask(&tab, "POST", place, "x").starts_with("HTTP/1.1 404"));
        }
        assert_eq!(std::fs::read(path).unwrap(), b"");
    }

    #[test]
    fn a_page_that_was_closed_does_not_hold_the_app() {
        let (tab, _) = opened("closed");
        assert_eq!(tab.finish(Duration::from_secs(10)), None, "nothing was chosen, so nothing is missing");
        let (tab, _) = opened("lost");
        ask(&tab, "POST", &at("begun"), "");
        assert!(tab.finish(Duration::from_millis(50)).is_some());
    }
}

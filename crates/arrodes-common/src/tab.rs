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

use arrodes_core::bitmap::Bitmap;
use arrodes_core::camera::Face;
use arrodes_core::health::Health;
use arrodes_core::library::UNFINISHED;
use arrodes_core::port::{
    Browser, Browsers, Extras, Films, PortError, PortResult, RecordPlan, Report, TabRecording, Take,
};
use arrodes_core::repository::LibraryRepository;
use tiny_http::{Header, Method, Request, Response, Server};

/// The page. It is one file, and asks for nothing from elsewhere.
const PAGE: &str = include_str!("../assets/tab.html");
/// How long the page waits for news before it asks again. Timers of a page that is not seen are slowed down; an answer is not.
const NEWS: Duration = Duration::from_secs(20);
/// More than one piece of video ever has.
const LARGEST: u64 = 256 * 1024 * 1024;

/// How long the browser may take to send the end of a video.
const TAB_END: Duration = Duration::from_secs(15);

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
        let tab = Tab::open(&writing, &format!("{:032x}", u128::from_ne_bytes(key)), plan.fps).map_err(failed)?;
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
            self.skipped += held.elapsed();
        }
    }

    fn switch(&mut self, _: Extras) {}

    fn has_ended(&self) -> bool {
        self.tab.stage() == Stage::Ended
    }

    /// Nothing can be laid over the picture: the browser makes it.
    fn draw_over(&mut self, _: Option<Arc<Bitmap>>) {}

    fn show_face(&mut self, _: Option<Face>) {}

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
        Health { bytes: self.library.size(&self.writing), free, choosing, ..Health::default() }
    }

    fn finish(self: Box<Self>) -> PortResult<Report> {
        let Self { tab, films, library, writing, path, marks, .. } = *self;
        let begun = tab.stage() != Stage::Choosing;
        let fault = tab.finish(TAB_END);
        drop(tab);
        if !begun {
            library.remove(&writing)?;
            return Err(PortError::failed("browser", "no tab was chosen"));
        }
        let length = films.copy(&[&writing], &path)?;
        library.remove(&writing)?;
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
struct State {
    stage: Stage,
    paused: bool,
    stop: bool,
    /// Whether the last piece has come.
    whole: bool,
    fault: Option<String>,
    /// Counts the changes the page has to know.
    news: u64,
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
    fn open(path: &Path, key: &str, fps: u32) -> std::io::Result<Self> {
        let file = File::create(path)?;
        let server = Arc::new(Server::http("127.0.0.1:0").map_err(std::io::Error::other)?);
        let port = server.server_addr().to_ip().map(|address| address.port()).unwrap_or_default();
        let shared = Arc::new(Shared::default());
        let desk =
            Desk { shared: shared.clone(), root: format!("/{key}/"), page: PAGE.replace("{fps}", &fps.to_string()) };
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
            (Method::Get, Some("")) => page(&self.page),
            (Method::Get, Some(news)) if news.starts_with("news?") => text(&self.news(news), 200),
            (Method::Post, Some("begun")) => {
                self.shared.change(|state| state.stage = Stage::Recording);
                text("", 200)
            }
            (Method::Post, Some("piece")) => match write(&mut request, file) {
                Ok(()) => text("", 200),
                Err(error) => {
                    self.shared.change(|state| (state.fault, state.stop) = (Some(error.to_string()), true));
                    text("", 507)
                }
            },
            (Method::Post, Some("ended")) => {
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
        format!("{} {wish}", state.news)
    }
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
            "default-src 'none'; script-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'",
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

    fn opened(name: &str) -> (Tab, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("arrodes-tab-{name}-{}.mp4", std::process::id()));
        (Tab::open(&path, KEY, 30).unwrap(), path)
    }

    #[test]
    fn a_tab_is_recorded_from_the_choice_to_the_last_piece() {
        let (tab, path) = opened("whole");
        assert!(ask(&tab, "GET", &at(""), "").contains("getDisplayMedia"));
        assert_eq!(tab.stage(), Stage::Choosing);
        ask(&tab, "POST", &at("begun"), "");
        assert_eq!(tab.stage(), Stage::Recording);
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

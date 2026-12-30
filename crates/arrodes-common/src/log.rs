//! The log of the app: a file for each day, with the time, the weight, the place in the code and the facts of every event.
//!
//! It is written for somebody who was not there when the fault happened. It never holds what was typed, what is on the screen,
//! the titles of windows of other programs or the names of files.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::FormatTime;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::Layer;

/// Says what is written, as in `ARRODES_LOG=arrodes=trace,gpui=info`.
const WISH: &str = "ARRODES_LOG";

/// Every step of the app, and only what went wrong in the libraries below it.
/// The interface asks at every start for a font that nobody has, to see what stands in for it, and complains about that.
const USUAL: &str =
    "warn,gpui::text_system=error,arrodes=debug,arrodes_core=debug,arrodes_common=debug,arrodes_windows=debug,arrodes_linux=debug";

/// Two weeks: a fault is seldom told of on the day it happens.
const DAYS: usize = 14;

/// The file that is there only while the app runs.
const RUNNING: &str = "running";

static MARK: OnceLock<PathBuf> = OnceLock::new();

/// The time of the person, with the distance to the world time: both are needed to compare the logs of two machines.
struct LocalTime;

impl FormatTime for LocalTime {
    fn format_time(&self, to: &mut Writer<'_>) -> fmt::Result {
        write!(to, "{}", jiff::Zoned::now().strftime("%Y-%m-%dT%H:%M:%S%.3f%:z"))
    }
}

fn wished(wish: Option<&str>) -> Targets {
    let usual = || USUAL.parse().unwrap_or_else(|_| Targets::new().with_default(LevelFilter::DEBUG));
    wish.and_then(|wish| wish.parse().ok()).unwrap_or_else(usual)
}

fn layer<S>(folder: &Path, wish: Option<&str>) -> io::Result<impl Layer<S>>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    std::fs::create_dir_all(folder)?;
    let file = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("arrodes")
        .filename_suffix("log")
        .max_log_files(DAYS)
        .build(folder)
        .map_err(io::Error::other)?;
    // written at once and not by a thread of its own: the last lines before a crash are the ones that count
    let lines = tracing_subscriber::fmt::layer().with_ansi(false).with_thread_names(true).with_timer(LocalTime);
    Ok(lines.with_writer(std::sync::Mutex::new(file)).with_filter(wished(wish)))
}

/// Starts the log in this folder. The app runs without one when the folder cannot be written.
pub fn start(folder: &Path, version: &str) {
    let wish = std::env::var(WISH).ok();
    match layer(folder, wish.as_deref()) {
        Ok(layer) => {
            if tracing_subscriber::registry().with(layer).try_init().is_err() {
                return;
            }
        }
        Err(error) => {
            eprintln!("Arrodes: no log in {}: {error}", folder.display());
            return;
        }
    }
    tell_panics();
    tracing::info!(version, process = std::process::id(), system = std::env::consts::OS, "Arrodes starts");
    let mark = folder.join(RUNNING);
    if let Ok(before) = std::fs::read_to_string(&mark) {
        tracing::warn!(before = before.trim(), "the last run did not end by itself: a crash, a kill or a sign-out");
    }
    let now = format!("version {version}, started {}", jiff::Zoned::now().strftime("%Y-%m-%dT%H:%M:%S%:z"));
    if let Err(error) = std::fs::write(&mark, now) {
        tracing::warn!(%error, "the next run will not know how this one ended");
    }
    let _ = MARK.set(mark);
}

/// The app ends because it was asked to.
pub fn end() {
    tracing::info!("Arrodes ends");
    if let Some(Err(error)) = MARK.get().map(std::fs::remove_file) {
        tracing::warn!(%error, "the next run will take this end for a crash");
    }
}

/// Without a console a panic would leave no word.
fn tell_panics() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let trace = std::backtrace::Backtrace::force_capture();
        tracing::error!("panic: {panic}\n{trace}");
        before(panic);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(name: &str, wish: Option<&str>, events: impl FnOnce()) -> String {
        let folder = std::env::temp_dir().join(format!("arrodes-log-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let subscriber = tracing_subscriber::registry().with(layer(&folder, wish).unwrap());
        tracing::subscriber::with_default(subscriber, events);
        let files: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|file| file.unwrap().path()).collect();
        assert_eq!(files.len(), 1, "one file for today");
        let log = std::fs::read_to_string(&files[0]).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        log
    }

    #[test]
    fn an_event_is_written_with_its_time_weight_place_and_facts() {
        let log = written("facts", None, || {
            tracing::debug!(target: "arrodes::desk", width = 1936, height = 1088, "window opened");
            tracing::info!(target: "gpui", "chatter of a library");
            tracing::error!(target: "gpui", "a fault of a library");
        });
        let first = log.lines().next().unwrap();
        assert!(first.starts_with("20") && first.contains("DEBUG") && first.contains("arrodes::desk"), "{first}");
        assert!(first.contains("window opened width=1936 height=1088"), "{first}");
        assert!(!log.contains("chatter") && log.contains("a fault of a library"), "{log}");
    }

    #[test]
    fn a_wish_that_makes_no_sense_changes_nothing() {
        let say = || tracing::debug!(target: "arrodes", "a step");
        assert!(written("wish", Some("arrodes=nonsense"), say).contains("a step"));
        assert!(!written("quiet", Some("arrodes=error"), say).contains("a step"));
    }
}

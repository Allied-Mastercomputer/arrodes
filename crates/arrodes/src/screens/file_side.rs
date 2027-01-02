//! What a finished file will be, and what can still be made smaller about it. The editor and the window after a recording ask the
//! same: nothing that would be more than was recorded is offered.

use std::path::PathBuf;

use allied_gpui::{
    Button, Icon, Look, Note, NoteTone, OptionList, OptionRow, Progress, ProgressTone, Segmented, Styling, Switch, Tone,
};
use arrodes_core::export::{Choice, Fineness, Format, Quality, GIF_FPS};
use gpui_kit::{div, AnyElement, Context, Entity, IntoElement, ParentElement, PathPromptOptions, Styled};

use super::done::clock;
use super::support::{act, change, hint};
use crate::studio::{Export, Studio};
use crate::words::Words;

/// From here on a GIF is hard to make and harder to send.
const LONG_GIF: std::time::Duration = std::time::Duration::from_secs(30);

/// How a screen changes its choice.
pub type Set<V> = fn(&mut V, &dyn Fn(&mut Choice), &mut Context<'_, V>);

/// A window that makes a file: what can be done while it is made, and after that.
pub trait Makes: Sized + 'static {
    fn studio(&self) -> &Entity<Studio>;
    /// Makes it the way it is chosen, in the folder that is chosen.
    fn make(&mut self, cx: &mut Context<'_, Self>);
    fn set_folder(&mut self, folder: PathBuf, cx: &mut Context<'_, Self>);
    fn watch(&mut self, file: PathBuf, cx: &mut Context<'_, Self>);
}

/// Asks for the folder of the file; `again` makes it there at once.
pub fn ask_folder<V: Makes>(again: bool, cx: &Context<'_, V>) {
    let options = PathPromptOptions { files: false, directories: true, multiple: false, prompt: None };
    let answer = cx.prompt_for_paths(options);
    cx.spawn(async move |screen, cx| {
        let Ok(Ok(Some(mut paths))) = answer.await else { return };
        let Some(folder) = paths.pop() else { return };
        let _ = screen.update(cx, |screen: &mut V, cx| {
            screen.set_folder(folder, cx);
            if again {
                screen.make(cx);
            }
        });
    })
    .detach();
}

/// How far the file is, or how it ended.
pub fn making<V: Makes>(export: &Export, words: Words, cx: &Context<'_, V>) -> Vec<AnyElement> {
    let look = Look::of(cx);
    let title = |title: &'static str| div().text(&look.text.heading_24).child(title).into_any_element();
    let button = |id: &'static str, icon, name: &'static str| Button::new(id, name).icon(icon).tone(Tone::Secondary);
    match export {
        Export::Running { part, left } => {
            let stop = act(cx, |screen: &mut V, _, cx| screen.studio().clone().update(cx, Studio::stop_export));
            vec![
                title(words.making_the_file()),
                Progress(*part, ProgressTone::Success).into_any_element(),
                hint(words.made_so_far(*part, left.map(|left| left.as_secs().max(1))), cx).into_any_element(),
                button("stop", Icon::Close, words.cancel()).on_click(stop).into_any_element(),
            ]
        }
        Export::Done { path, bytes } => {
            let (copied, watched, shown) = (path.clone(), path.clone(), path.clone());
            let copy = act(cx, move |screen: &mut V, _, cx| {
                let paths = vec![copied.clone()];
                screen.studio().clone().update(cx, |studio, cx| studio.copy_files(paths, cx, |_, _| {}));
            });
            let watch = act(cx, move |screen: &mut V, _, cx| screen.watch(watched.clone(), cx));
            let show = act(cx, move |screen: &mut V, _, cx| {
                screen.studio().clone().update(cx, |studio, cx| studio.reveal(&shown, cx));
            });
            let folder = path.parent().and_then(|folder| folder.file_name()).unwrap_or_default();
            let detail = words.file_in(&words.megabytes(*bytes), &folder.to_string_lossy());
            vec![
                title(words.done_it()),
                hint(detail, cx).into_any_element(),
                button("made-copy", Icon::Copy, words.copy()).on_click(copy).into_any_element(),
                button("made-watch", Icon::Play, words.watch()).on_click(watch).into_any_element(),
                button("made-show", Icon::Folder, words.show_in_the_folder()).on_click(show).into_any_element(),
            ]
        }
        Export::Failed(text) => {
            let elsewhere = act(cx, |_: &mut V, _, cx| ask_folder(true, cx));
            let again = act(cx, |screen: &mut V, _, cx| screen.make(cx));
            vec![
                title(words.not_made()),
                Note::new(format!("{text}. {}", words.all_is_safe())).tone(NoteTone::Danger).into_any_element(),
                button("elsewhere", Icon::Folder, words.another_folder()).on_click(elsewhere).into_any_element(),
                button("again", Icon::RotateCcw, words.try_again()).on_click(again).into_any_element(),
            ]
        }
    }
}

/// The size of the file first, then the choices. While it is `measured` the size is only reckoned, and that is said.
pub fn file_side<V: 'static>(
    choice: &Choice,
    measured: bool,
    set: Set<V>,
    words: Words,
    cx: &Context<'_, V>,
) -> Vec<AnyElement> {
    let look = Look::of(cx);
    let gif = choice.format == Format::Gif;
    let (title, detail) = facts(choice, words);
    // one that is kept under the limit has its size told by the limit
    let reckoned = choice.size().filter(|_| measured && !choice.is_fitted());
    let (title, detail, colour) = match reckoned {
        Some(bytes) => {
            (words.about_whole_size(bytes), words.working_out_the_size().to_owned(), look.color.text_secondary)
        }
        None => (title, detail, look.color.text_primary),
    };
    let facts = div()
        .flex()
        .flex_col()
        .gap(look.density.inline_gap)
        .child(div().text(&look.text.heading_24).text_color(colour).child(title))
        .child(hint(detail, cx));
    let of = |name: &'static str, more: Option<String>, control: Segmented| {
        div()
            .flex()
            .flex_col()
            .gap(look.density.row_gap)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(div().text(&look.text.label_13_strong).child(name))
                    .children(more.map(|more| hint(more, cx))),
            )
            .child(control.fill())
            .into_any_element()
    };
    let format = change(cx, move |screen: &mut V, to: &usize, _, cx| {
        let format = [Format::Mp4, Format::Gif][*to];
        set(screen, &|choice| choice.format = format, cx);
    });
    let format = Segmented::new("format", ["MP4", "GIF"], usize::from(gif), format).fill();
    let mut rows = vec![facts.into_any_element(), format.into_any_element()];
    if gif {
        if choice.cut().length() > LONG_GIF {
            rows.push(Note::new(words.long_gif()).tone(NoteTone::Warning).into_any_element());
        }
        return rows;
    }
    let limit = choice.limit / 1_000_000;
    if choice.needs_limit() {
        let fit = change(cx, move |screen: &mut V, on: &bool, _, cx| {
            let on = *on;
            set(screen, &|choice| choice.fit = on, cx);
        });
        let fit = Switch::new("fit", choice.fit, fit);
        let row = OptionRow::new(words.keep_under(limit), fit).detail(words.chosen_for_you());
        rows.push(OptionList::new([row]).into_any_element());
    }
    if choice.is_fitted() {
        if choice.plan().is_none() {
            let minutes = Quality::longest(choice.limit).as_secs() / 60;
            rows.push(Note::new(words.too_long_for(limit, minutes)).tone(NoteTone::Warning).into_any_element());
        }
        return rows;
    }
    let quality = choice.quality();
    let heights = choice.heights();
    if heights.len() > 1 {
        let names: Vec<_> = heights.iter().map(|height| format!("{height}p")).collect();
        let chosen = heights.iter().position(|height| quality.is_some_and(|quality| quality.max_height == *height));
        let pick = change(cx, move |screen: &mut V, to: &usize, _, cx| {
            let height = heights[*to];
            set(screen, &|choice| choice.set_height(height), cx);
        });
        let recorded = words.recorded_at(&format!("{}p", choice.recorded_height()));
        rows.push(of(words.size_of_it(), Some(recorded), Segmented::new("height", names, chosen, pick)));
    }
    let rates = choice.rates();
    if rates.len() > 1 {
        let names: Vec<_> = rates.iter().map(u32::to_string).collect();
        let chosen = rates.iter().position(|rate| quality.is_some_and(|quality| quality.fps == *rate));
        let pick = change(cx, move |screen: &mut V, to: &usize, _, cx| {
            let rate = rates[*to];
            set(screen, &|choice| choice.set_fps(rate), cx);
        });
        let recorded = choice.recorded_rate().map(|rate| words.recorded_at(&rate.to_string()));
        rows.push(of(words.frames_per_second(), recorded, Segmented::new("rate", names, chosen, pick)));
    }
    let names = [words.as_recorded(), words.good(), words.smaller_file()];
    let chosen = Fineness::ALL.iter().position(|fineness| *fineness == choice.fineness);
    let pick = change(cx, move |screen: &mut V, to: &usize, _, cx| {
        let fineness = Fineness::ALL[*to];
        set(screen, &|choice| choice.fineness = fineness, cx);
    });
    rows.push(of(words.picture_quality(), None, Segmented::new("quality", names, chosen, pick)));
    rows
}

/// How large the file gets, and what is in it.
fn facts(choice: &Choice, words: Words) -> (String, String) {
    if choice.format == Format::Gif {
        return (words.gif_of(&clock(choice.cut().length())), words.gif_facts(GIF_FPS));
    }
    let size = choice.size().map_or_else(|| words.does_not_fit().to_owned(), |bytes| words.about_size(bytes));
    let (width, height) = choice.picture();
    let detail = choice
        .quality()
        .map_or_else(|| words.too_long().to_owned(), |quality| words.picture_facts(width, height, quality.fps));
    (size, detail)
}

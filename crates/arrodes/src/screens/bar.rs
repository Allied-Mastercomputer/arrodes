//! Recording: the frame around the area, and the bar that starts, pauses and stops it. They are two windows, because
//! clicks must fall through the frame to the application under test while the bar still takes them.

use std::rc::Rc;
use std::time::Instant;

use allied_gpui::{
    Button, ButtonSize, Countdown, Icon, Look, ScreenNote, Segmented, SelectionFrame, Tone, ToolButton, Toolbar,
    ToolbarGrip, ToolbarSeparator, ToolbarStatus,
};
use arrodes_core::area::Area;
use arrodes_core::gesture::Grip;
use arrodes_core::port::{Monitor, POLL};
use arrodes_core::session::Session;
use arrodes_core::settings::Settings;
use gpui_kit::{
    div, prelude::FluentBuilder, Context, CursorStyle, Entity, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Render, Styled, Window,
};

use super::place::{physical, round, View};
use super::support::{act, change, grip_cursor, keep_out, number, Floating};
use crate::studio::{Studio, Warning};

/// The frame around the area, over the whole monitor.
pub struct RecordFrame {
    studio: Entity<Studio>,
    monitor: Monitor,
    view: View,
    pull: Option<(Grip, (i32, i32), Area)>,
    /// What the pointer is over.
    near: Option<Grip>,
    /// Whether clicks fall through now.
    through: Option<bool>,
}

impl RecordFrame {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &Window, cx: &mut Context<'_, Self>) -> Self {
        cx.observe(&studio, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&studio, |_, _, _, cx| cx.notify()).detach();
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        Self { studio, monitor, view: View::of_monitor(&monitor, (0, 0)), pull: None, near: None, through: None }
    }

    fn follow_clicks(&mut self, through: bool, window: &Window, cx: &Context<'_, Self>) {
        if self.through != Some(through) {
            self.through = Some(through);
            if let Some(number) = number(window) {
                self.studio.read(cx).system().own_windows.let_clicks_through(number, through);
            }
        }
    }
}

impl Render for RecordFrame {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let (words, session, now) = (studio.words(), *studio.session(), Instant::now());
        let Some(plan) = studio.plan() else { return div().into_any_element() };
        let (area, idle, count) = (plan.area, session.is_idle(), session.countdown(now));
        if plan.app.is_some() && !idle && count.is_none() {
            // an app may be moved or covered; a frame that stays behind would tell something wrong
            self.follow_clicks(true, window, cx);
            return div().into_any_element();
        }
        let keys = studio.settings().keys;
        self.follow_clicks(!idle, window, cx);
        let bounds = self.view.bounds(area);
        let note = if session == Session::Closing {
            words.saving_video().to_owned()
        } else if session.recorded(now).is_some() {
            if keys { words.not_in_video() } else { words.keys_hidden() }.to_owned()
        } else if count.is_some() {
            words.get_ready().to_owned()
        } else {
            let start = words.press_start(area.width, area.height);
            if studio.is_mute() {
                words.record_without_voice().to_owned()
            } else {
                start
            }
        };
        let above = bounds.origin.y - look.density.control_sm - look.density.inset;
        let mut frame = SelectionFrame::new(bounds).live(session.recorded(now).is_some() && !session.is_paused());
        if idle {
            frame = frame.handles(true).shade();
        }
        div()
            .id("record-frame")
            .size_full()
            .relative()
            .overflow_hidden()
            .when(idle, |screen| {
                let reach = self.view.reach(look.density.inset_wide);
                screen
                    .cursor(self.near.map_or(CursorStyle::Arrow, grip_cursor))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |screen, event: &MouseDownEvent, _, cx| {
                            let place = round(screen.view.to_picture(event.position));
                            let area = screen.studio.read(cx).plan().map(|plan| plan.area);
                            screen.pull =
                                area.and_then(|area| Grip::at(area, place, reach).map(|grip| (grip, place, area)));
                        }),
                    )
                    .on_mouse_move(cx.listener(move |screen, event: &MouseMoveEvent, _, cx| {
                        let place = round(screen.view.to_picture(event.position));
                        if let Some((grip, from, before)) = screen.pull {
                            let area = grip.drag(before, from, place, screen.monitor.area);
                            screen.studio.update(cx, |studio, cx| studio.reframe_recording(area, cx));
                            return;
                        }
                        let area = screen.studio.read(cx).plan().map(|plan| plan.area);
                        let near = area.and_then(|area| Grip::at(area, place, reach));
                        if std::mem::replace(&mut screen.near, near) != near {
                            cx.notify();
                        }
                    }))
                    .on_mouse_up(MouseButton::Left, cx.listener(|screen, _: &MouseUpEvent, _, _| screen.pull = None))
            })
            .child(frame)
            .child(
                div()
                    .absolute()
                    .left(bounds.origin.x.max(look.density.inset))
                    .top(above.max(look.density.inset))
                    .child(ScreenNote::new(note)),
            )
            .children(count.map(|count| {
                div()
                    .absolute()
                    .left(bounds.origin.x)
                    .top(bounds.origin.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Countdown(u32::try_from(count).unwrap_or(u32::MAX)))
            }))
            .into_any_element()
    }
}

/// Pictures a second that are offered.
const RATES: [u32; 3] = [15, 30, 60];

/// A setting that is on or off.
type Field = fn(&mut Settings) -> &mut bool;

/// The bar. It stands on a monitor that is not recorded when a whole one is.
pub struct RecordBar {
    studio: Entity<Studio>,
    monitor: Monitor,
    floating: Rc<Floating>,
    focus: FocusHandle,
}

impl RecordBar {
    pub fn new(studio: Entity<Studio>, monitor: Monitor, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        cx.subscribe(&studio, |_, _, _, cx| cx.notify()).detach();
        keep_out(window, studio.read(cx).system());
        let (floating, focus) = (Floating::new(studio.read(cx).system(), monitor), cx.focus_handle());
        window.focus(&focus, cx);
        if let Some(number) = number(window) {
            let own_windows = studio.read(cx).system().own_windows.clone();
            // a press on the frame lifts it over the bar, and then no button could be reached: there would be no way out
            cx.spawn(async move |bar, cx| {
                while bar.upgrade().is_some() {
                    own_windows.put_on_top(number);
                    cx.background_executor().timer(POLL).await;
                }
            })
            .detach();
        }
        Self { studio, monitor, floating, focus }
    }

    /// The monitor the bar belongs on: the one of the area, or another one when nothing of it is left free.
    pub fn home(area: Area, monitors: &[Monitor], recorded: &Monitor) -> Monitor {
        let whole = area == recorded.area;
        monitors.iter().find(|m| whole && m.id != recorded.id).or(Some(recorded)).copied().unwrap_or(*recorded)
    }
}

/// Where the bar goes: under the area, else above it, else at the lower edge of its monitor.
fn beside(area: Area, bar: Area, monitor: Area, gap: i32) -> Area {
    let (width, height) = (bar.width.cast_signed(), bar.height.cast_signed());
    let bottom = monitor.top.saturating_add_unsigned(monitor.height);
    let right = monitor.left.saturating_add_unsigned(monitor.width);
    let same = area.within(monitor).is_some() && area != monitor;
    let around = if same { area } else { monitor };
    let left = around.left + (around.width.cast_signed() - width) / 2;
    let under = around.top.saturating_add_unsigned(around.height) + gap;
    let top = if same && under + height + gap <= bottom {
        under
    } else if same && around.top - gap - height >= monitor.top {
        around.top - gap - height
    } else {
        bottom - gap - height
    };
    Area { left: left.clamp(monitor.left, (right - width).max(monitor.left)), top, ..bar }
}

impl Render for RecordBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let studio = self.studio.read(cx);
        let (words, session, now) = (studio.words(), *studio.session(), Instant::now());
        let settings = studio.settings().clone();
        let area = studio.plan().map_or(self.monitor.area, |plan| plan.area);
        let switches: [(&'static str, Icon, &'static str, bool, Field); 5] = [
            ("microphone", Icon::Microphone, words.microphone(), settings.microphone, |s| &mut s.microphone),
            ("sound", Icon::Sound, words.system_sound(), settings.system_sound, |s| &mut s.system_sound),
            ("keys", Icon::Keys, words.keys_short(), settings.keys, |s| &mut s.keys),
            ("clicks", Icon::Click, words.clicks_short(), settings.clicks, |s| &mut s.clicks),
            ("webcam", Icon::Webcam, words.webcam(), settings.webcam, |s| &mut s.webcam),
        ];
        let recorded = session.recorded(now);
        let shown = if recorded.is_some() { 3 } else { switches.len() };
        let switches = switches.into_iter().take(shown).map(|(id, icon, label, on, field)| {
            let flip = act(cx, move |bar: &mut Self, _, cx| {
                bar.studio.update(cx, |studio, cx| {
                    studio.change_settings(|settings| *field(settings) = !*field(settings), cx);
                });
            });
            ToolButton::new(id, icon, label, flip).show_label().switch(on)
        });
        let stop = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::stop_recording));
        let bar = if let Some(recorded) = recorded {
            let (paused, seconds) = (session.is_paused(), recorded.as_secs());
            let pause = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::toggle_pause));
            Toolbar::new()
                .framed()
                // the whole bar can be dragged; the grip says so
                .child(ToolbarGrip::new(|_, _, _| {}))
                .child(ToolbarStatus {
                    live: !paused,
                    value: format!("{:02}:{:02}", seconds / 60, seconds % 60).into(),
                    detail: match studio.warning() {
                        Some(Warning::TooSlow) => words.too_slow().into(),
                        Some(Warning::DiskScarce) => words.disk_is_scarce().into(),
                        Some(Warning::AppHidden) => words.app_is_hidden().into(),
                        None if paused => words.paused().into(),
                        None => words.recording_at(settings.fps).into(),
                    },
                })
                .child(ToolbarSeparator)
                .children(switches)
                .child(ToolbarSeparator)
                .child(
                    Button::new("pause", if paused { words.resume() } else { words.pause() })
                        .tone(Tone::Secondary)
                        .size(ButtonSize::Large)
                        .on_click(pause),
                )
                .child(
                    Button::new("stop", words.stop())
                        .icon(Icon::Stop)
                        .tone(Tone::Danger)
                        .size(ButtonSize::Large)
                        .on_click(stop),
                )
        } else if session == Session::Closing {
            // the file is being completed; the choices for the next recording have no place here
            Toolbar::new().framed().child(div().debug_selector(|| words.saving_video().into()).child(ToolbarStatus {
                live: false,
                value: words.saving_video().into(),
                detail: "".into(),
            }))
        } else {
            let counting = session.countdown(now).is_some();
            let start = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::start_recording));
            let again = if counting {
                Button::new("give-up", words.stop_countdown()).tone(Tone::Danger).size(ButtonSize::Large).on_click(stop)
            } else {
                Button::new("start", words.begin()).tone(Tone::Danger).size(ButtonSize::Large).on_click(start)
            };
            Toolbar::new()
                .framed()
                // the whole bar can be dragged; the grip says so
                .child(ToolbarGrip::new(|_, _, _| {}))
                .children(switches)
                .child(ToolbarSeparator)
                .child(
                    Segmented::new(
                        "fps",
                        RATES.map(|rate| format!("{rate} fps")),
                        RATES.iter().position(|rate| *rate == settings.fps).unwrap_or(1),
                        change(cx, |bar: &mut Self, chosen: &usize, _, cx| {
                            let fps = RATES[*chosen];
                            bar.studio.update(cx, |studio, cx| studio.change_settings(|s| s.fps = fps, cx));
                        }),
                    )
                    .disabled(counting),
                )
                .child(ToolbarSeparator)
                .when(!counting, |bar| {
                    let cancel = act(cx, |bar: &mut Self, _, cx| bar.studio.update(cx, Studio::stop_recording));
                    let button = Button::new("cancel", words.cancel()).tone(Tone::Secondary);
                    bar.child(button.size(ButtonSize::Large).on_click(cancel))
                })
                .child(again)
        };
        let (monitor, gap) = (self.monitor, physical(&self.monitor, look.density.region_gap));
        // the window ends where the bar ends: only the line around the bar needs room
        let content = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|bar, event: &KeyDownEvent, _, cx| {
                let idle = bar.studio.read(cx).session().is_idle();
                if idle && event.keystroke.key == "escape" {
                    bar.studio.update(cx, Studio::stop_recording);
                }
            }))
            .p(look.border.default)
            .child(bar);
        self.floating.hold(content, move |content, _| beside(area, content, monitor.area, gap))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: Area = Area { left: 0, top: 0, width: 1920, height: 1080 };
    const BAR: Area = Area { left: 0, top: 0, width: 600, height: 80 };

    fn top(area: Area) -> i32 {
        beside(area, BAR, MONITOR, 16).top
    }

    #[test]
    fn the_bar_never_covers_the_area_when_there_is_room() {
        assert_eq!(top(Area { left: 100, top: 100, width: 800, height: 400 }), 516);
        assert_eq!(top(Area { left: 100, top: 300, width: 800, height: 760 }), 204);
        assert_eq!(top(MONITOR), 1080 - 16 - 80);
    }

    #[test]
    fn a_whole_monitor_sends_the_bar_to_another_one() {
        let monitor = |id, area| Monitor { id, area, scale: 1.0, primary: id == 1 };
        let monitors = [monitor(1, MONITOR), monitor(2, Area { left: 1920, ..MONITOR })];
        assert_eq!(RecordBar::home(MONITOR, &monitors, &monitors[0]).id, 2);
        assert_eq!(RecordBar::home(BAR, &monitors, &monitors[0]).id, 1);
        assert_eq!(RecordBar::home(MONITOR, &monitors[..1], &monitors[0]).id, 1);
    }
}

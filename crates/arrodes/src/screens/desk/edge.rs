//! The line on the edge of the screen, and the lesson about all the ways to the ring.

use std::time::{Duration, Instant};

use allied_gpui::Look;
use arrodes_core::area::Area;
use arrodes_core::port::Monitor;
use arrodes_core::ring::{Beck, Outcome, AWAY, NEAR, SEEN};
use arrodes_core::settings::{hotkey_text, Deed};
use gpui_kit::{App, AppContext, Context, Task, WeakEntity};

use super::super::edge::{EdgeEvent, EdgeScreen, GoneCard, GoneEvent};
use super::super::lesson::{skills, LessonCard, LessonEvent, Skill};
use super::super::preferences::Page;
use super::super::support::number;
use super::{Desk, Slot};

/// How often it is looked whether the line is in the way: a film may fill the screen at any time.
const LOOK: Duration = Duration::from_secs(1);
const HOUR: Duration = Duration::from_secs(3600);

/// What the desk knows of the line.
#[derive(Default)]
pub(super) struct EdgeWatch {
    /// It was sent away, and comes back then.
    rests: Option<Instant>,
    looks: Option<Task<()>>,
    follows: Option<Task<()>>,
    /// The person was told that the keys of the ring are taken.
    told: bool,
}

impl Desk {
    pub(super) fn wants_edge(&self, cx: &App) -> bool {
        let studio = self.studio.read(cx);
        studio.settings().ring.edge.on
            && studio.system().own_windows.waits_unseen()
            && self.edge.rests.is_none_or(|until| until <= Instant::now())
    }

    /// Looks after the line from now on, as long as it is wanted.
    pub(super) fn watch_edge(&mut self, cx: &mut Context<'_, Self>) {
        if !self.studio.read(cx).settings().ring.edge.on {
            (self.edge.looks, self.edge.rests) = (None, None);
        } else if self.edge.looks.is_none() {
            self.edge.looks = Some(cx.spawn(async move |desk, cx| loop {
                cx.background_executor().timer(LOOK).await;
                if desk.update(cx, Self::follow_edge).is_err() {
                    return;
                }
            }));
        }
        self.follow_edge(cx);
    }

    /// The line is there unless something else has the screen.
    pub(super) fn follow_edge(&mut self, cx: &mut Context<'_, Self>) {
        if !self.wants_edge(cx) {
            self.close(Slot::Edge, cx);
            return;
        }
        let studio = self.studio.read(cx);
        let hidden = studio.plan().is_some()
            || studio.is_picking()
            || studio.waiting().is_some()
            || self.ring.read(cx).shown.is_some()
            || studio.system().own_windows.screen_is_filled();
        // a new one knows nothing of a pointer that was on it before
        if hidden {
            self.close(Slot::Edge, cx);
        } else if !self.windows.contains_key(&Slot::Edge) {
            self.open_edge(cx);
        }
    }

    /// The line has one home: the main screen.
    fn main_monitor(&self, cx: &App) -> Option<Monitor> {
        let monitors = self.studio.read(cx).system().screen.monitors();
        monitors.iter().find(|monitor| monitor.primary).or(monitors.first()).copied()
    }

    fn open_edge(&mut self, cx: &mut Context<'_, Self>) {
        let Some((monitor, options)) = self.on_monitor(self.main_monitor(cx), Self::small, cx) else { return };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Edge, options, cx, move |window, cx| {
            let screen = cx.new(|cx| EdgeScreen::new(studio, monitor, window, cx));
            cx.subscribe(&screen, move |_, event: &EdgeEvent, cx| {
                let _ = desk.update(cx, |desk, cx| match event {
                    EdgeEvent::Opens => desk.open_half(cx),
                    EdgeEvent::Choose => desk.open_preferences(Page::Ring, cx),
                    EdgeEvent::Rests => desk.send_edge_away(true, cx),
                    EdgeEvent::Off => desk.send_edge_away(false, cx),
                });
            })
            .detach();
            screen
        });
    }

    /// Half of the ring, in place of the line.
    fn open_half(&mut self, cx: &mut Context<'_, Self>) {
        let Some(monitor) = self.main_monitor(cx).filter(|_| self.ring.read(cx).shown.is_none()) else { return };
        let Some(window) = self.windows.get(&Slot::Ring(monitor.id)).copied() else {
            self.ready_rings(cx);
            return;
        };
        let Ok(Some(number)) = cx.update_window(window, |_, window, _| number(window)) else { return };
        self.follow_offers(cx);
        let (look, line) = (Look::of(cx), self.studio.read(cx).settings().ring.edge.clone());
        let free = self.studio.read(cx).system().screen.free(&monitor);
        let now = Instant::now();
        let [area, near] = self.ring.update(cx, |ring, cx| {
            cx.notify();
            ring.open_at_edge(&line, (monitor, free), now, &look)
        });
        self.show_faces(now, cx);
        self.follow_edge(cx);
        let system = self.studio.read(cx).system().clone();
        cx.spawn(async move |_, _| {
            system.own_windows.show_quietly(number, area);
            system.own_windows.veil(number, false);
        })
        .detach();
        self.edge.follows = Some(cx.spawn(async move |desk, cx| Self::follow_half(&desk, near, cx).await));
        if self.practises(cx) {
            cx.spawn(async move |desk, cx| {
                cx.background_executor().timer(SEEN).await;
                let _ = desk.update(cx, |desk, cx| desk.learn(Skill::Edge, cx));
            })
            .detach();
        }
    }

    /// Waits until the pointer has left the half ring, and puts it away. The pointer is asked for, since no window is told of one that
    /// never came in.
    async fn follow_half(desk: &WeakEntity<Self>, area: Area, cx: &mut gpui_kit::AsyncApp) {
        let mut away = Duration::ZERO;
        while away < AWAY {
            cx.background_executor().timer(NEAR).await;
            let near = desk.update(cx, |desk, cx| {
                let shown = desk.ring.read(cx).shown.filter(|shown| shown.edge.is_some())?;
                let (left, top) = desk.studio.read(cx).system().screen.pointer();
                let _ = shown;
                Some(Area { left, top, width: 1, height: 1 }.within(area).is_some())
            });
            match near {
                Ok(Some(true)) => away = Duration::ZERO,
                Ok(Some(false)) => away += NEAR,
                _ => return,
            }
        }
        let _ = desk.update(cx, |desk, cx| desk.end_ring(Outcome::Goes, Instant::now(), cx));
    }

    fn send_edge_away(&mut self, hour: bool, cx: &mut Context<'_, Self>) {
        if hour {
            self.edge.rests = Some(Instant::now() + HOUR);
        } else {
            self.studio.update(cx, |studio, cx| studio.change_settings(|settings| settings.ring.edge.on = false, cx));
        }
        self.follow_edge(cx);
        self.close(Slot::EdgeGone, cx);
        let Some((monitor, options)) = self.on_monitor(self.main_monitor(cx), Self::small, cx) else { return };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::EdgeGone, options, cx, move |window, cx| {
            let card = cx.new(|cx| GoneCard::new(studio, monitor, hour, window, cx));
            cx.subscribe(&card, move |_, event: &GoneEvent, cx| {
                let _ = desk.update(cx, |desk, cx| {
                    desk.close(Slot::EdgeGone, cx);
                    if matches!(event, GoneEvent::Back) {
                        desk.edge.rests = None;
                        desk.studio.update(cx, |studio, cx| {
                            studio.change_settings(|settings| settings.ring.edge.on = true, cx);
                        });
                        desk.follow_edge(cx);
                    }
                });
            })
            .detach();
            card
        });
    }

    // ---- the lesson ----

    /// The first time the main window goes, the person is shown how everything is reached without it.
    pub(super) fn teach_once(&mut self, cx: &mut Context<'_, Self>) {
        if !self.studio.read(cx).settings().ring.learnt {
            self.teach_ring(cx);
        }
    }

    pub(super) fn teach_ring(&mut self, cx: &mut Context<'_, Self>) {
        if skills(self.studio.read(cx)).is_empty() {
            return;
        }
        self.close(Slot::Lesson, cx);
        self.studio.update(cx, |studio, cx| studio.change_settings(|settings| settings.ring.learnt = true, cx));
        let Some((monitor, options)) = self.on_monitor(self.main_monitor(cx), Self::small, cx) else { return };
        let (studio, desk) = (self.studio.clone(), cx.weak_entity());
        self.open(Slot::Lesson, options, cx, move |window, cx| {
            let card = cx.new(|cx| LessonCard::new(studio, monitor, window, cx));
            let _ = desk.update(cx, |desk, _| desk.lesson = Some(card.downgrade()));
            cx.subscribe(&card, move |_, event: &LessonEvent, cx| {
                let _ = desk.update(cx, |desk, cx| {
                    desk.close(Slot::Lesson, cx);
                    if matches!(event, LessonEvent::Keys) {
                        desk.open_preferences(Page::Ring, cx);
                    }
                });
            })
            .detach();
            card
        });
    }

    pub(super) fn practises(&self, cx: &App) -> bool {
        let lesson = self.lesson.as_ref().and_then(WeakEntity::upgrade);
        self.windows.contains_key(&Slot::Lesson) && lesson.is_some_and(|lesson| lesson.read(cx).goes_on())
    }

    fn learn(&self, skill: Skill, cx: &mut Context<'_, Self>) {
        if let Some(lesson) = self.lesson.as_ref().and_then(WeakEntity::upgrade) {
            lesson.update(cx, |lesson, cx| lesson.learn(skill, cx));
        }
    }

    /// Something was chosen in the ring, and how.
    pub(super) fn practise(&self, beck: Beck, outcome: Outcome, cx: &mut Context<'_, Self>) {
        let skill = match beck {
            Beck::LetGo { .. } => Skill::Flick,
            Beck::Key(_) => Skill::Number,
            _ => return,
        };
        if matches!(outcome, Outcome::Does(Some(_))) {
            self.learn(skill, cx);
        }
    }

    /// Another program had the keys of the ring when this one started.
    pub(super) fn tell_of_taken_keys(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        if self.edge.told || !studio.refused_hotkeys().contains(&Deed::Ring) {
            return;
        }
        self.edge.told = true;
        let (words, keys) = (studio.words(), hotkey_text(studio.settings().hotkeys.get(Deed::Ring)));
        self.open_notice((words.call_the_ring().to_owned(), words.ring_keys_are_taken(&keys)), cx);
        self.told.update(cx, |told, cx| {
            told.keys = true;
            cx.notify();
        });
    }
}

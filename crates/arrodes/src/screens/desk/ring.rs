//! Calls the ring of actions, and does what is chosen in it.

use std::time::Instant;

use allied_gpui::{Icon, Look};
use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::library::Kind;
use arrodes_core::port::{Monitor, Seen};
use arrodes_core::ring::{Beck, Calling, Outcome, RingDeed, CURIOUS, TOLD};
use arrodes_core::settings::{hotkey_text, Deed, Source};
use gpui_kit::{AppContext, Bounds, Context};

use super::super::done::clock;
use super::super::home::Place as At;
use super::super::ring::{deed_face, room, Chosen, Offer, Pressed, RingAct, RingScreen};
use super::super::support::{floating, number, stand, to_image};
use super::{Choice, Desk, Slot, Start};

/// The windows are made when the app has come to rest, so that its start does not wait for them.
const LATER: std::time::Duration = std::time::Duration::from_secs(1);

/// How large the picture in the middle of the ring is made, in pixels of the screen.
const FACE: (u32, u32) = (320, 320);

impl Desk {
    /// Makes the windows of the ring a moment later.
    pub(super) fn ready_rings_later(cx: &Context<'_, Self>) {
        cx.spawn(async move |desk, cx| {
            cx.background_executor().timer(LATER).await;
            let _ = desk.update(cx, Self::ready_rings);
        })
        .detach();
    }

    /// One window on each monitor, drawn and unseen: one that is made with the call would come too late.
    pub(super) fn ready_rings(&mut self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let wanted = studio.hears_ring() || self.wants_edge(cx);
        let monitors = studio.system().screen.monitors();
        let gone: Vec<Slot> = self.windows.keys().copied().collect();
        for slot in gone {
            if matches!(slot, Slot::Ring(id) if !wanted || !monitors.iter().any(|monitor| monitor.id == id)) {
                self.close(slot, cx);
            }
        }
        self.watch_edge(cx);
        self.tell_of_taken_keys(cx);
        if !wanted {
            return;
        }
        self.follow_offers(cx);
        for monitor in monitors {
            let slot = Slot::Ring(monitor.id);
            let Some((display, Bounds { origin, .. })) = stand(&monitor, cx) else { continue };
            let options = floating(Bounds { origin, size: room(&Look::of(cx)) }, display);
            let (studio, ring, desk) = (self.studio.clone(), self.ring.clone(), cx.weak_entity());
            let pressed = desk.clone();
            self.open(slot, options, cx, move |window, cx| {
                let screen = cx.new(|cx| RingScreen::new(studio, ring, monitor.id, window, cx));
                cx.subscribe(&screen, move |_, chosen: &Chosen, cx| {
                    let _ = desk.update(cx, |desk, cx| desk.end_ring(Outcome::Does(chosen.0), Instant::now(), cx));
                })
                .detach();
                let desk = pressed;
                cx.subscribe(&screen, move |_, _: &Pressed, cx| {
                    let _ = desk.update(cx, |desk, cx| {
                        let at = desk.studio.read(cx).system().screen.pointer();
                        desk.beckon(Beck::Pressed(at), cx);
                    });
                })
                .detach();
                screen
            });
        }
    }

    /// What the hand does with the ring.
    pub(super) fn beckon(&mut self, beck: Beck, cx: &mut Context<'_, Self>) {
        let look = Look::of(cx);
        let shown = self.ring.read(cx).shown.is_some();
        match beck {
            Beck::Called { at, since, beyond } if !shown => self.call_ring((at, since), beyond, cx),
            _ if !shown => {}
            _ => {
                let pointed = |ring: &super::super::ring::Ring| ring.shown.and_then(|shown| shown.pointed);
                let outcome = self.ring.update(cx, |ring, cx| {
                    let before = pointed(ring);
                    let outcome = ring.hear(beck, &look);
                    if pointed(ring) != before {
                        cx.notify();
                    }
                    outcome
                });
                if outcome != Outcome::Stays {
                    self.practise(beck, outcome, cx);
                    let since = if let Beck::LetGo { since, .. } = beck { since } else { Instant::now() };
                    self.end_ring(outcome, since, cx);
                }
            }
        }
    }

    fn call_ring(&mut self, (at, since): ((i32, i32), Instant), beyond: bool, cx: &mut Context<'_, Self>) {
        let system = self.studio.read(cx).system().clone();
        let monitors = system.screen.monitors();
        let holds = |monitor: &&Monitor| {
            let area = monitor.area;
            let (right, bottom) = (area.left + area.width.cast_signed(), area.top + area.height.cast_signed());
            (area.left..right).contains(&at.0) && (area.top..bottom).contains(&at.1)
        };
        let Some(monitor) = monitors.iter().find(holds).or(monitors.first()).copied() else { return };
        self.follow_offers(cx);
        let look = Look::of(cx);
        let clicks = beyond.then(|| self.studio.read(cx).words().ring_over_an_admin().into());
        let area = self.ring.update(cx, |ring, cx| {
            cx.notify();
            ring.hint = clicks.or(ring.hint.take());
            ring.call(Calling::new(at, since), monitor, beyond, &look)
        });
        let Some(window) = self.windows.get(&Slot::Ring(monitor.id)).copied() else {
            // a monitor that was just plugged in has none yet; the keys work all the same
            tracing::warn!(monitor = monitor.id, "the ring has no window there yet");
            self.ready_rings(cx);
            return;
        };
        let Ok(Some(number)) = cx.update_window(window, |_, window, _| number(window)) else { return };
        self.follow_edge(cx);
        self.show_faces(since, cx);
        let ring = self.ring.clone();
        // the system tells the interface at once that the window moves, and it has to be free to hear that
        cx.spawn(async move |_, cx| {
            // a quick flick is over by now, and nothing has to be seen of it
            if cx.update(|cx| ring.read(cx).shown.is_none()) {
                return;
            }
            system.own_windows.show_quietly(number, area);
            system.own_windows.veil(number, false);
            tracing::info!("the ring is seen {} ms after its keys", since.elapsed().as_millis());
        })
        .detach();
    }

    /// The middle shows what is about to be taken, once it is clear that somebody looks.
    pub(super) fn show_faces(&self, since: Instant, cx: &mut Context<'_, Self>) {
        let ring = self.ring.clone();
        cx.spawn(async move |desk, cx| {
            cx.background_executor().timer(CURIOUS).await;
            let wanted = desk.update(cx, |desk, cx| {
                let ring = desk.ring.read(cx);
                let shown = ring.shown.filter(|_| !ring.live)?;
                let acts: Vec<RingAct> = ring.offers.iter().map(|offer| offer.act).collect();
                let studio = desk.studio.read(cx);
                let newest = |kind: Option<Kind>| {
                    let entries = studio.entries().iter().filter(|entry| kind.is_none_or(|kind| entry.kind == kind));
                    entries.max_by_key(|entry| entry.changed).cloned()
                };
                let files = [newest(None), newest(Some(Kind::Picture)), newest(Some(Kind::Video))];
                let region = studio.settings().last_recorded.map(Area::from);
                let system = studio.system().clone();
                desk.thumbs.update(cx, |thumbs, cx| thumbs.read(files.iter().flatten().cloned(), cx));
                let thumbs = desk.thumbs.read(cx);
                let files = files.map(|entry| entry.and_then(|entry| thumbs.get(&entry)?.image.clone()));
                Some((shown.monitor, acts, files, region, system))
            });
            let Ok(Some((monitor, acts, [any, picture, video], region, system))) = wanted else { return };
            let seen = cx.background_executor().spawn(async move {
                let screen = system.screen.capture(monitor.area).ok().map(|shot| shot.picture);
                let front = system.screen.programs().into_iter().next();
                let window = front.and_then(|front| system.screen.preview(Seen::Window(front.window), FACE));
                let part = region.zip(screen.as_ref()).and_then(|(region, screen)| {
                    let part = region.within(monitor.area)?;
                    let (left, top) = (part.left - monitor.area.left, part.top - monitor.area.top);
                    screen.crop(Area { left, top, ..part })
                });
                let small = |picture: Option<Bitmap>| picture.map(|whole| to_image(&whole.fitted(FACE.0, FACE.1)));
                [small(screen), window.as_ref().map(to_image), small(part)]
            });
            let [screen, window, part] = seen.await;
            let faces = acts.into_iter().map(|act| match act {
                RingAct::Deed(RingDeed::Picture | RingDeed::Steps) => window.clone().or(screen.clone()),
                RingAct::Deed(RingDeed::Video | RingDeed::Moments | RingDeed::WholeScreen) => screen.clone(),
                RingAct::Deed(RingDeed::Again) => part.clone(),
                RingAct::Deed(RingDeed::Library) => any.clone(),
                RingAct::Deed(RingDeed::EditPicture) => picture.clone(),
                RingAct::Deed(RingDeed::EditVideo) => video.clone(),
                _ => None,
            });
            let faces: Vec<_> = faces.collect();
            ring.update(cx, |ring, cx| {
                // it may have been put away, and called again, in the meantime
                if ring.shown.is_some_and(|shown| shown.calling.since() == since) {
                    ring.faces = faces;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The ring goes first, and then something is done: it would be in the picture.
    pub(super) fn end_ring(&mut self, outcome: Outcome, since: Instant, cx: &mut Context<'_, Self>) {
        let (shown, live, act) = self.ring.update(cx, |ring, cx| {
            cx.notify();
            let act = if let Outcome::Does(Some(at)) = outcome { ring.offers.get(at).cloned() } else { None };
            (ring.shown.take(), ring.live, act)
        });
        let Some(shown) = shown else { return };
        let system = self.studio.read(cx).system().clone();
        if let Some(window) = self.windows.get(&Slot::Ring(shown.monitor.id)).copied() {
            let _ = cx.update_window(window, |_, window, _| {
                if let Some(number) = number(window) {
                    system.own_windows.veil(number, true);
                }
            });
        }
        self.studio.update(cx, |studio, _| studio.rest_ring());
        self.follow_edge(cx);
        // a lesson shows how it is done, and does nothing
        if self.practises(cx) {
            return;
        }
        match (outcome, act) {
            (Outcome::Does(Some(_)), Some(offer)) if !offer.off => {
                tracing::info!(act = ?offer.act, "chosen in the ring");
                self.do_offer(offer.act, cx);
                tracing::info!("it began {} ms after the choice", since.elapsed().as_millis());
            }
            (Outcome::Does(None), _) if !live => self.open_home(cx),
            _ => {}
        }
        if self.studio.read(cx).settings().ring.calls < TOLD {
            self.studio.update(cx, |studio, cx| studio.change_settings(|settings| settings.ring.calls += 1, cx));
        }
    }

    fn do_offer(&mut self, act: RingAct, cx: &mut Context<'_, Self>) {
        let deed = match act {
            RingAct::Pause => Deed::Pause,
            RingAct::Mark => Deed::Mark,
            RingAct::Draw => Deed::Draw,
            RingAct::Snip | RingAct::Deed(RingDeed::Picture) => Deed::Picture,
            RingAct::Stop | RingAct::Deed(RingDeed::Video) => Deed::Video,
            // without them it opens their page
            RingAct::Deed(RingDeed::Moments) => Deed::Replay,
            RingAct::Deed(RingDeed::Steps) => Deed::Steps,
            RingAct::Microphone => {
                let flip = |settings: &mut arrodes_core::settings::Settings| settings.microphone = !settings.microphone;
                self.studio.update(cx, |studio, cx| studio.change_settings(flip, cx));
                return;
            }
            RingAct::Deed(RingDeed::Library) => return self.open_at(At::Library, None, cx),
            RingAct::Deed(RingDeed::Again) => return self.record_as_before(cx),
            RingAct::Deed(RingDeed::WholeScreen) => {
                let Some(monitor) = self.monitor_here(cx) else { return };
                return self.studio.update(cx, |studio, cx| studio.capture_monitor(monitor.area, cx));
            }
            RingAct::Deed(RingDeed::EditPicture) => return self.edit_newest(Kind::Picture, At::EditPicture, cx),
            RingAct::Deed(RingDeed::EditVideo) => return self.edit_newest(Kind::Video, At::EditVideo, cx),
        };
        self.studio.update(cx, |studio, cx| studio.perform(deed, cx));
    }

    /// The newest one is what a person means a moment after it was made. Without any, the place where one is opened.
    fn edit_newest(&mut self, kind: Kind, place: At, cx: &mut Context<'_, Self>) {
        let entries = self.studio.read(cx).entries().iter();
        let newest = entries.filter(|entry| entry.kind == kind).max_by_key(|entry| entry.changed);
        match newest.map(|entry| entry.path.clone()) {
            Some(path) if kind == Kind::Picture => self.open_file(kind, path, cx),
            Some(path) => self.edit_video(path, cx),
            None => self.open_at(place, None, cx),
        }
    }

    /// The same region or screen, or the same app when it is still open.
    fn record_as_before(&mut self, cx: &mut Context<'_, Self>) {
        let app = self.last.clone().filter(|start| matches!(start, Start::Record(Choice::App { .. })));
        let region = self.studio.read(cx).settings().last_recorded;
        match (region, app) {
            (Some(region), _) => self.studio.update(cx, |studio, cx| studio.record_region(region.into(), cx)),
            (None, Some(start)) => self.start(start, false, cx),
            (None, None) => {}
        }
    }

    /// What stands in the ring now.
    pub(super) fn follow_offers(&self, cx: &mut Context<'_, Self>) {
        let studio = self.studio.read(cx);
        let words = studio.words();
        let live = studio.session().recorded(Instant::now()).is_some();
        let offers = if live { self.live_offers(cx) } else { self.usual_offers(&studio.settings().ring.shown(), cx) };
        let keys = hotkey_text(studio.settings().hotkeys.get(Deed::Ring));
        let hint = (studio.settings().ring.calls < TOLD && !keys.is_empty() && !live)
            .then(|| words.ring_hint(offers.len()).into());
        let home = if live { words.close() } else { words.open_arrodes() };
        self.ring.update(cx, |ring, cx| {
            (ring.offers, ring.hint, ring.home, ring.live) = (offers, hint, home.into(), live);
            ring.faces.clear();
            cx.notify();
        });
    }

    fn usual_offers(&self, deeds: &[RingDeed], cx: &Context<'_, Self>) -> Vec<Offer> {
        let studio = self.studio.read(cx);
        let (words, settings) = (studio.words(), studio.settings());
        let here = self.monitor_here(cx);
        let monitors = studio.system().screen.monitors();
        let screen = here.and_then(|here| monitors.iter().position(|monitor| monitor.id == here.id)).unwrap_or(0) + 1;
        let source = |source: Source| match source {
            Source::Region => words.drag_a_box().to_owned(),
            Source::Window => words.choose_an_app().to_owned(),
            Source::Tab | Source::Monitor => words.screen_number(screen),
        };
        let offer = |deed: &RingDeed| {
            let (icon, label) = deed_face(*deed, words);
            let detail = match deed {
                RingDeed::Picture => source(settings.picture_source),
                RingDeed::Video => {
                    let sound = settings.microphone || settings.system_sound;
                    words.with_sound(&source(settings.source), sound)
                }
                RingDeed::Moments => {
                    if settings.replay {
                        words.saves_seconds(settings.replay_seconds)
                    } else {
                        words.moments_are_off().to_owned()
                    }
                }
                RingDeed::Steps => words.picture_at_every_click().to_owned(),
                RingDeed::Library => {
                    let today = jiff::Zoned::now().date();
                    let made_today = |entry: &&arrodes_core::library::Entry| {
                        jiff::Zoned::try_from(entry.changed).is_ok_and(|time| time.date() == today)
                    };
                    let count = studio.entries().iter().filter(made_today).count();
                    words.made_today(count)
                }
                RingDeed::Again => {
                    let app = self.last.as_ref().and_then(|start| match start {
                        Start::Record(Choice::App { program, .. }) => Some(program.title.clone()),
                        _ => None,
                    });
                    match (settings.last_recorded, app) {
                        (Some(region), _) => words.region_of(region.width, region.height),
                        (None, Some(app)) => app,
                        (None, None) => words.nothing_recorded().to_owned(),
                    }
                }
                RingDeed::WholeScreen => words.screen_number(screen),
                RingDeed::EditPicture | RingDeed::EditVideo => words.the_last_one().to_owned(),
            };
            let app = matches!(self.last, Some(Start::Record(Choice::App { .. })));
            Offer {
                act: RingAct::Deed(*deed),
                icon,
                label: label.into(),
                detail: detail.into(),
                danger: matches!(deed, RingDeed::Video | RingDeed::Again),
                off: *deed == RingDeed::Again && settings.last_recorded.is_none() && !app,
            }
        };
        deeds.iter().map(offer).collect()
    }

    /// While something is recorded the ring steers the recording.
    fn live_offers(&self, cx: &Context<'_, Self>) -> Vec<Offer> {
        let studio = self.studio.read(cx);
        let (words, settings, now) = (studio.words(), studio.settings(), Instant::now());
        let paused = studio.session().is_paused();
        let time = clock(studio.session().recorded(now).unwrap_or_default());
        let offer = |act, icon, label: &'static str, detail: String| Offer {
            act,
            icon,
            label: label.into(),
            detail: detail.into(),
            danger: act == RingAct::Stop,
            off: false,
        };
        let pause = if paused { (Icon::Play, words.go_on()) } else { (Icon::Pause, words.pause()) };
        let fades = if settings.ink_fades { words.ink_goes_by_itself() } else { words.ink_stays() };
        let microphone = if settings.microphone { words.mute_microphone() } else { words.hear_microphone() };
        let mut offers = vec![
            offer(RingAct::Stop, Icon::Stop, words.stop(), words.and_it_is_saved(&time)),
            offer(RingAct::Pause, pause.0, pause.1, words.go_on_when_you_like().to_owned()),
            offer(RingAct::Mark, Icon::Flag, words.mark_this_moment(), words.so_far(studio.marks())),
            offer(RingAct::Draw, Icon::Pen, words.draw_on_the_screen(), fades.to_owned()),
            offer(RingAct::Snip, Icon::Camera, words.take_a_picture(), words.recording_goes_on().to_owned()),
            offer(RingAct::Microphone, Icon::Microphone, microphone, String::new()),
        ];
        offers.retain(|offer| offer.act != RingAct::Draw || studio.can_draw());
        offers
    }
}

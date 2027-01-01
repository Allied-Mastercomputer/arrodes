//! The ring of actions around the pointer, in a window that is there already and only has to be seen.

use allied_gpui::{ActionRing, Icon, Look, RingAction, RingKey as Press};
use arrodes_core::area::Area;
use arrodes_core::port::Monitor;
use arrodes_core::ring::{middle, Beck, Calling, Margins, Outcome, RingDeed, RingKey};
use gpui_kit::{
    div, point, size, Context, Entity, EventEmitter, IntoElement, ParentElement, Pixels, Point, Render, SharedString,
    Size, Styled, Window,
};

use super::place::{physical, way};
use super::support::{change, keep_out, number};
use crate::studio::{Studio, StudioEvent};

/// What a place in the ring does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingAct {
    Deed(RingDeed),
    Stop,
    Pause,
    Mark,
    Draw,
    /// A picture while something is recorded.
    Snip,
    Microphone,
}

/// One place in the ring, with what comes of it right now.
#[derive(Debug, Clone)]
pub struct Offer {
    pub act: RingAct,
    pub icon: Icon,
    pub label: SharedString,
    pub detail: SharedString,
    /// It starts or ends a recording.
    pub danger: bool,
    pub off: bool,
}

/// The ring while it is called. All its windows look at it, one on each monitor.
#[derive(Default)]
pub struct Ring {
    pub offers: Vec<Offer>,
    /// What the middle is called, and how the ring is used for somebody who does not know it yet.
    pub home: SharedString,
    pub hint: Option<SharedString>,
    /// A recording runs, and the middle only closes the ring.
    pub live: bool,
    pub shown: Option<Shown>,
}

/// Where it is, and what is pointed at.
#[derive(Debug, Clone, Copy)]
pub struct Shown {
    pub calling: Calling,
    pub monitor: Monitor,
    /// The middle of the ring, in pixels of the desktop.
    pub middle: (i32, i32),
    pub pointed: Option<usize>,
}

/// The size of the window: the ring, its shadow, and the words below it.
pub fn room(look: &Look) -> Size<Pixels> {
    let (ring, d) = (ActionRing::reach(None, look) * 2.0, &look.density);
    let wide = ring.max(look.part.popover_width) + d.region_gap * 2.0;
    size(wide, ring + d.region_gap * 2.0 + d.row_gap + d.control_lg)
}

/// Where in the window the middle of the ring is.
fn inside(look: &Look) -> Point<Pixels> {
    point(room(look).width / 2.0, look.density.region_gap + ActionRing::reach(None, look))
}

impl Ring {
    /// It is called from here. Returns where its window goes.
    pub fn call(&mut self, calling: Calling, monitor: Monitor, look: &Look) -> Area {
        let (reach, gap) = (ActionRing::reach(None, look), look.density.inset);
        let side = physical(&monitor, reach + gap);
        let below = physical(&monitor, reach + look.density.row_gap + look.density.control_lg + gap);
        let margins = Margins { left: side, top: side, right: side, bottom: below };
        let middle = middle(calling.at, monitor.area, margins);
        self.shown = Some(Shown { calling, monitor, middle, pointed: None });
        let (whole, inside) = (room(look), inside(look));
        Area {
            left: middle.0 - physical(&monitor, inside.x),
            top: middle.1 - physical(&monitor, inside.y),
            width: physical(&monitor, whole.width).unsigned_abs(),
            height: physical(&monitor, whole.height).unsigned_abs(),
        }
    }

    /// What lies in the direction of the pointer. While the keys are held it counts from where they were pressed, later from the ring
    /// that is seen.
    fn toward(&self, at: (i32, i32), look: &Look) -> Option<usize> {
        let shown = self.shown.as_ref()?;
        let from = if shown.calling.is_held() { shown.calling.at } else { shown.middle };
        let away = way(&shown.monitor, from, at);
        ActionRing::at(away, self.offers.len(), None, look).filter(|at| self.can(*at))
    }

    fn can(&self, at: usize) -> bool {
        self.offers.get(at).is_some_and(|offer| !offer.off)
    }

    fn is_outside(&self, at: (i32, i32), look: &Look) -> bool {
        let Some(shown) = &self.shown else { return false };
        let reach = i64::from(physical(&shown.monitor, ActionRing::reach(None, look)));
        let (x, y) = (i64::from(at.0 - shown.middle.0), i64::from(at.1 - shown.middle.1));
        x * x + y * y > reach * reach
    }

    /// What the hand does while the ring is called.
    pub fn hear(&mut self, beck: Beck, look: &Look) -> Outcome {
        let toward = |ring: &Self, at| ring.toward(at, look);
        match beck {
            // the same keys again put it away
            Beck::Called { .. } => Outcome::Goes,
            Beck::Moved(at) => {
                let pointed = toward(self, at);
                self.point(pointed);
                Outcome::Stays
            }
            Beck::LetGo { at, since } => {
                let pointed = toward(self, at);
                self.shown.as_mut().map_or(Outcome::Stays, |shown| shown.calling.let_go(pointed, since))
            }
            Beck::Pressed(at) if self.is_outside(at, look) => Outcome::Goes,
            Beck::Pressed(_) => Outcome::Stays,
            Beck::Key(key) => self.press(key),
        }
    }

    fn press(&mut self, key: RingKey) -> Outcome {
        let name = match key {
            RingKey::Number(number) => {
                let at = usize::from(number).saturating_sub(1);
                return if self.can(at) { Outcome::Does(Some(at)) } else { Outcome::Stays };
            }
            RingKey::Forward => "right",
            RingKey::Back => "left",
            RingKey::Enter => "enter",
            RingKey::Escape => "escape",
        };
        let pointed = self.shown.and_then(|shown| shown.pointed);
        match ActionRing::key(name, pointed, self.offers.len()) {
            Some(Press::Point(at)) => {
                self.point(Some(at));
                Outcome::Stays
            }
            Some(Press::Choose(Some(at))) if !self.can(at) => Outcome::Stays,
            Some(Press::Choose(at)) => Outcome::Does(at),
            Some(Press::Close) => Outcome::Goes,
            None => Outcome::Stays,
        }
    }

    pub fn point(&mut self, pointed: Option<usize>) {
        if let Some(shown) = &mut self.shown {
            shown.pointed = pointed;
        }
    }
}

/// An action or the middle was pressed.
pub struct Chosen(pub Option<usize>);

/// The window of the ring on one monitor.
pub struct RingScreen {
    studio: Entity<Studio>,
    ring: Entity<Ring>,
    monitor: u64,
}

impl EventEmitter<Chosen> for RingScreen {}

impl RingScreen {
    pub fn new(
        studio: Entity<Studio>,
        ring: Entity<Ring>,
        monitor: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let system = studio.read(cx).system().clone();
        keep_out(window, &system);
        if let Some(number) = number(window) {
            // the program that is used keeps the keyboard, also when the ring is pressed
            system.own_windows.let_clicks_through(number, false);
        }
        cx.observe(&ring, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&studio, |_, _, event: &StudioEvent, cx| {
            if matches!(event, StudioEvent::SettingsChanged) {
                cx.notify();
            }
        })
        .detach();
        Self { studio, ring, monitor }
    }
}

impl Render for RingScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let ring = self.ring.read(cx);
        let here = ring.shown.filter(|shown| shown.monitor.id == self.monitor);
        let calm = !self.studio.read(cx).system().own_windows.wants_motion();
        let inside = inside(&look);
        let reach = ActionRing::reach(None, &look);
        let side = look.density.region_gap * 2.0;
        let mark = if ring.live {
            Icon::Close.draw(look.density.icon_xl, look.color.text_primary).into_any_element()
        } else {
            crate::brand::logo(side, window).into_any_element()
        };
        let choose = change(cx, |_: &mut Self, at: &Option<usize>, _, cx| cx.emit(Chosen(*at)));
        let mut shown = ActionRing::new(
            "ring",
            ring.home.clone(),
            mark,
            here.and_then(|shown| shown.pointed),
            // the pointer is followed on the whole desktop, and not only in this window
            |_, _, _| {},
            choose,
        )
        .follows(false)
        .calm(calm);
        if let Some(hint) = ring.hint.clone() {
            shown = shown.hint(hint);
        }
        for offer in &ring.offers {
            let action = RingAction::new(offer.icon, offer.label.clone());
            let action = if offer.detail.is_empty() { action } else { action.detail(offer.detail.clone()) };
            let action = if offer.danger { action.danger() } else { action };
            shown = shown.action(action.disabled(offer.off));
        }
        div().size_full().child(div().absolute().left(inside.x - reach).top(inside.y - reach).child(shown))
    }
}

//! The size and the shape of a region that is not recorded yet.

use allied_gpui::{Field, Icon, Look, Segmented, ToolButton, Toolbar, ToolbarSeparator};
use arrodes_core::area::Area;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{div, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, Render, Styled, Window};

use super::support::{act, change};
use crate::studio::{Studio, StudioEvent};
use crate::words::Words;

/// The shapes offered for a region, as width and height.
const SHAPES: [(&str, u32, u32); 3] = [("16:9", 16, 9), ("4:3", 4, 3), ("1:1", 1, 1)];

/// Stands over the bar of a recording, or under the region itself when that bar is upright.
pub struct ShapeBar {
    studio: Entity<Studio>,
    /// The size of the region, to be typed.
    size: [Entity<InputState>; 2],
}

impl ShapeBar {
    pub fn new(studio: Entity<Studio>, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let size = [(); 2].map(|()| cx.new(|cx| InputState::new(window, cx)));
        for field in &size {
            cx.subscribe(field, |bar: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    bar.take_size(cx);
                }
            })
            .detach();
        }
        cx.observe_in(&studio, window, |bar, _, window, cx| bar.show_size(window, cx)).detach();
        cx.subscribe_in(&studio, window, |bar, _, _: &StudioEvent, window, cx| bar.show_size(window, cx)).detach();
        let mut bar = Self { studio, size };
        bar.show_size(window, cx);
        bar
    }

    /// Whether there is a region to shape: a whole screen, an app or a tab has its own size.
    pub fn is_wanted(studio: &Studio) -> bool {
        let region = |plan: &arrodes_core::port::RecordPlan| plan.app.is_none() && plan.area != plan.monitor.area;
        let settings = studio.settings();
        studio.session().is_idle() && !settings.small_bar && !studio.records_tab() && studio.plan().is_some_and(region)
    }

    /// The fields say how large the region is, unless one of them is being typed in.
    fn show_size(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(area) = self.studio.read(cx).plan().map(|plan| plan.area) else { return };
        for (field, now) in self.size.iter().zip([area.width, area.height]) {
            let now = now.to_string();
            if field.read(cx).value() != now && !field.focus_handle(cx).is_focused(window) {
                field.update(cx, |field, cx| field.set_value(now, window, cx));
            }
        }
    }

    fn take_size(&mut self, cx: &mut Context<'_, Self>) {
        let [width, height] = self.size.each_ref().map(|field| field.read(cx).value().trim().parse::<u32>().ok());
        if let (Some(width), Some(height)) = (width.filter(|n| *n > 1), height.filter(|n| *n > 1)) {
            self.reshape(|area| Area { width, height, ..area }, cx);
        }
    }

    /// Another region around the same middle, inside of what can be recorded.
    fn reshape(&mut self, change: impl FnOnce(Area) -> Area, cx: &mut Context<'_, Self>) {
        self.studio.update(cx, |studio, cx| {
            let Some((before, room)) = studio.plan().map(|plan| plan.area).zip(studio.recording_room()) else { return };
            let now = change(before);
            let (width, height) = (now.width.min(room.width), now.height.min(room.height));
            let stand = |at: i32, long: u32, now: u32, start: i32, whole: u32| {
                let middle = at + long.cast_signed() / 2 - now.cast_signed() / 2;
                middle.clamp(start, start + whole.cast_signed() - now.cast_signed())
            };
            let left = stand(before.left, before.width, width, room.left, room.width);
            let top = stand(before.top, before.height, height, room.top, room.height);
            studio.reframe_recording(Area { left, top, width, height }, cx);
        });
    }

    fn bar(&self, words: Words, cx: &Context<'_, Self>) -> Toolbar {
        let look = Look::of(cx);
        let area = self.studio.read(cx).plan().map_or_default(|plan| plan.area);
        let is = |width: u32, height: u32| area.width * height == area.height * width;
        let chosen = SHAPES.iter().position(|(_, width, height)| is(*width, *height)).map_or(0, |i| i + 1);
        let names = std::iter::once(words.free()).chain(SHAPES.iter().map(|(name, ..)| *name));
        let shapes = Segmented::new(
            "shape",
            names,
            chosen,
            change(cx, |bar: &mut Self, chosen: &usize, _, cx| {
                let Some((_, width, height)) = chosen.checked_sub(1).and_then(|i| SHAPES.get(i)) else { return };
                bar.reshape(
                    |area| {
                        // as large as it was, and never larger: it still holds only what was drawn around
                        let long = (area.width / width).min(area.height / height).max(1);
                        Area { width: long * width, height: long * height, ..area }
                    },
                    cx,
                );
            }),
        );
        let whole = act(cx, |bar: &mut Self, _, cx| {
            let room = bar.studio.read(cx).plan().map(|plan| plan.monitor.area);
            bar.studio.update(cx, |studio, cx| {
                if let Some(room) = room {
                    studio.reframe_recording(room, cx);
                }
            });
        });
        let last = self.studio.read(cx).settings().last_region.map(Area::from);
        let same = last.map(|last| {
            let same = act(cx, move |bar: &mut Self, _, cx| {
                bar.studio.update(cx, |studio, cx| studio.reframe_recording(last, cx));
            });
            ToolButton::new("same", Icon::RotateCcw, words.same_as_last_time(), same)
        });
        let [width, height] = &self.size;
        let field = |state: &Entity<InputState>, name: &'static str| {
            div().w(look.part.camera_small).child(Field::new(state, name))
        };
        Toolbar::new()
            .framed()
            .child(field(width, words.width()))
            .child(field(height, words.height()))
            .child(shapes)
            .child(ToolbarSeparator)
            .child(ToolButton::new("whole", Icon::Maximize, words.whole_screen(), whole))
            .children(same)
    }
}

impl Render for ShapeBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.bar(self.studio.read(cx).words(), cx)
    }
}

//! The panel at the right of the drawing: the sheet with its pictures, and the marks as layers.

use allied_gpui::{
    Button, Field, FloatingCard, Icon, LayerRow, LayoutOption, LayoutPicker, Look, OptionList, OptionRow, PanelSide,
    Segmented, Styling, Switch, Tabs, Tone, WindowPanel,
};
use arrodes_core::drawing::align::Edge;
use arrodes_core::drawing::join::{Order, Way};
use arrodes_core::drawing::mark::{Kind, Mark, ShapeLook};
use arrodes_core::drawing::sheet::Id;
use arrodes_core::drawing::work::Ground;
use arrodes_core::reshape::Block;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
};
use kurbo::Size;

use super::DrawScreen;
use crate::screens::support::{act, change, hint};
use crate::words::Words;

/// The fields for the width and the height of the chosen mark.
pub struct Sizes {
    width: Entity<InputState>,
    height: Entity<InputState>,
    /// What the fields show now, so that they are only written when it changes.
    shown: Option<(Id, u32, u32)>,
    _follow: [Subscription; 2],
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "the size of a mark in whole pixels")]
fn whole(size: Size) -> (u32, u32) {
    (size.width.round() as u32, size.height.round() as u32)
}

impl Sizes {
    pub fn new(window: &mut Window, cx: &mut Context<'_, DrawScreen>) -> Self {
        let width = cx.new(|cx| InputState::new(window, cx));
        let height = cx.new(|cx| InputState::new(window, cx));
        let follow = |field: &Entity<InputState>, wide: bool, window: &mut Window, cx: &mut Context<'_, DrawScreen>| {
            cx.subscribe_in(field, window, move |screen: &mut DrawScreen, field, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    window.focus(&screen.focus, cx);
                }
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    let typed = field.read(cx).value().trim().parse::<f64>().ok();
                    screen.resize(wide, typed, cx);
                }
            })
        };
        let follow = [follow(&width, true, window, cx), follow(&height, false, window, cx)];
        Self { width, height, shown: None, _follow: follow }
    }

    pub fn is_typed_in(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        [&self.width, &self.height].iter().any(|field| field.focus_handle(cx).is_focused(window))
    }

    fn show(&mut self, id: Id, size: Size, window: &mut Window, cx: &mut Context<'_, DrawScreen>) {
        let (width, height) = whole(size);
        if self.shown != Some((id, width, height)) && !self.is_typed_in(window, cx) {
            self.shown = Some((id, width, height));
            self.width.update(cx, |field, cx| field.set_value(width.to_string(), window, cx));
            self.height.update(cx, |field, cx| field.set_value(height.to_string(), window, cx));
        }
    }
}

/// The icon and the name of a mark in the list of layers.
fn named(mark: &Mark, number: usize, words: Words) -> (Icon, SharedString) {
    match &mark.kind {
        Kind::Shape { look, .. } => {
            let name = match look {
                ShapeLook::Box => words.boxed(),
                ShapeLook::Rounded => words.rounded(),
                ShapeLook::Filled => words.filled(),
                ShapeLook::Ellipse => words.ellipse(),
            };
            (Icon::Square, name.into())
        }
        Kind::Line { .. } => (Icon::Line, words.line().into()),
        Kind::Arrow { .. } => (Icon::MoveUpRight, words.arrow().into()),
        Kind::Pen { .. } => (Icon::Pen, words.pen().into()),
        Kind::Text { text, .. } => (Icon::Text, text.lines().next().unwrap_or_default().to_owned().into()),
        Kind::Sign { sign, .. } => (Icon::ListOrdered, words.sign_named(&sign.text()).into()),
        Kind::Hide { .. } => (Icon::Blur, words.hidden_place().into()),
        Kind::Stress { .. } => (Icon::SunDim, words.pointed_out().into()),
        Kind::Picture { .. } => (Icon::Images, words.picture_number(number).into()),
    }
}

fn way_name(way: Way, words: Words) -> &'static str {
    match way {
        Way::Row => words.side_by_side(),
        Way::Column => words.stacked(),
        Way::Grid => words.rows_and_columns(),
        Way::Left => words.one_large_beside(),
        Way::Top => words.one_large_above(),
        Way::Steps => words.in_steps(),
        Way::Corner => words.small_in_large(),
        Way::Free => words.free_places(),
    }
}

pub(super) fn section(
    title: &'static str,
    content: impl IntoElement,
    cx: &Context<'_, DrawScreen>,
) -> impl IntoElement {
    let look = Look::of(cx);
    div()
        .flex()
        .flex_col()
        .gap(look.density.row_gap)
        .child(div().text(&look.text.label_13_strong).child(title))
        .child(content)
}

impl DrawScreen {
    /// Gives the chosen mark a size in numbers. The other side follows, so that nothing is pressed together.
    fn resize(&mut self, wide: bool, typed: Option<f64>, cx: &mut Context<'_, Self>) {
        self.sizes.shown = None;
        let typed = typed.filter(|size| *size >= 1.0);
        let block = self.work.hand.sheet.only_chosen().and_then(|(_, mark)| mark.block());
        if let Some((typed, block)) = typed.zip(block) {
            let factor = typed / if wide { block.size.width } else { block.size.height };
            if (factor - 1.0).abs() > 1e-3 {
                self.change_block(|block| Block { size: block.size * factor, ..block }, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn change_block(&mut self, change: impl Fn(Block) -> Block, cx: &mut Context<'_, Self>) {
        self.change_sheet(
            |work| {
                work.hand.sheet.change_chosen(|mark| match mark.block() {
                    Some(block) => mark.clone().with_block(change(block)),
                    None => mark.clone(),
                });
            },
            cx,
        );
    }

    pub(super) fn change_picture(&mut self, change: impl Fn(&mut Kind), cx: &mut Context<'_, Self>) {
        self.change_sheet(
            |work| {
                work.hand.sheet.change_chosen(|mark| {
                    let mut mark = mark.clone();
                    change(&mut mark.kind);
                    mark
                });
            },
            cx,
        );
    }

    /// The panel beside the drawing.
    pub(super) fn side_panel(&mut self, words: Words, window: &mut Window, cx: &mut Context<'_, Self>) -> WindowPanel {
        let [tabs, content] = self.panel_parts(words, window, cx);
        WindowPanel::new(PanelSide::End).child(tabs).child(content)
    }

    /// The same over the drawing, where a panel would leave it no room.
    pub(super) fn panel_card(&mut self, words: Words, window: &mut Window, cx: &mut Context<'_, Self>) -> FloatingCard {
        let look = Look::of(cx).clone();
        let [tabs, content] = self.panel_parts(words, window, cx);
        let close = act(cx, |screen: &mut Self, _, cx| {
            screen.panel = false;
            cx.notify();
        });
        let parts = div()
            .flex()
            .flex_col()
            .max_h(self.room.size.height * 0.75)
            .gap(look.density.section_gap)
            .child(tabs)
            .child(content);
        FloatingCard::new(words.arrange(), "").on_close(words.close(), close).child(parts)
    }

    fn panel_parts(&mut self, words: Words, window: &mut Window, cx: &mut Context<'_, Self>) -> [AnyElement; 2] {
        let tabs = Tabs::new(
            "panel-tab",
            [words.sheet(), words.layers()],
            usize::from(self.layers),
            change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                screen.layers = *chosen == 1;
                cx.notify();
            }),
        );
        let content = if self.layers {
            self.layer_list(words, cx).into_any_element()
        } else {
            self.sheet_page(words, window, cx).into_any_element()
        };
        [tabs.into_any_element(), content]
    }

    fn layer_list(&self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let sheet = &self.work.hand.sheet;
        let mut pictures = 0;
        let mut rows: Vec<LayerRow> = Vec::new();
        for item in sheet.items() {
            if matches!(item.mark.kind, Kind::Picture { .. }) {
                pictures += 1;
            }
            let (icon, name) = named(&item.mark, pictures, words);
            let (id, hidden, fast) = (item.id, item.mark.hidden, item.mark.fast);
            let choose = act(cx, move |screen: &mut Self, _, cx| screen.choose_mark(id, cx));
            let show = act(cx, move |screen: &mut Self, _, cx| {
                screen.change_sheet(
                    |work| work.hand.sheet.change(id, |mark| Mark { hidden: !hidden, ..mark.clone() }),
                    cx,
                );
            });
            let hold = act(cx, move |screen: &mut Self, _, cx| {
                screen.change_sheet(|work| work.hand.sheet.change(id, |mark| Mark { fast: !fast, ..mark.clone() }), cx);
            });
            let row = LayerRow::new(format!("layer-{}", id.0), icon, name.clone(), choose)
                .selected(sheet.chosen().contains(&id))
                .shown(!hidden, words.show_it(&name), show)
                .locked(fast, words.hold_it_fast(&name), hold);
            rows.push(row);
        }
        // the list reads from the top of the pile to its bottom
        rows.reverse();
        div()
            .id("layers")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(look.density.row_gap)
            .child(div().flex().flex_col().children(rows))
            .child(hint(words.layers_hint(), cx))
    }

    fn sheet_page(&mut self, words: Words, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx).clone();
        let d = &look.density;
        let one = self.work.hand.sheet.only_chosen().and_then(|(id, mark)| Some((id, mark.block()?.size)));
        if let Some((id, size)) = one {
            self.sizes.show(id, size, window, cx);
        }
        let picture =
            self.work.hand.sheet.only_chosen().is_some_and(|(_, mark)| matches!(mark.kind, Kind::Picture { .. }));
        let mut page = div().id("sheet").flex().flex_col().flex_1().min_h_0().overflow_y_scroll().gap(d.section_gap);
        let fields = one.is_some().then(|| {
            div()
                .flex()
                .items_center()
                .gap(d.row_gap)
                .child(Field::new(&self.sizes.width, words.width()))
                .child(hint("×", cx))
                .child(Field::new(&self.sizes.height, words.height()))
        });
        // it has its place low down, so that nothing above moves when something is chosen
        let chosen = fields.map(|fields| {
            if picture {
                let tools = Self::picture_tools(words, cx);
                let content = div().flex().flex_col().gap(d.row_gap).child(fields).child(tools);
                section(words.this_picture(), content, cx).into_any_element()
            } else {
                section(words.size_of_it(), fields, cx).into_any_element()
            }
        });
        page = page.child(section(words.arrange(), self.ways(words, cx), cx));
        if self.work.is_sheet() {
            page = page.child(self.sheet_options(words, cx));
        }
        let more = act(cx, |screen: &mut Self, _, cx| screen.take_one(None, cx));
        let add = act(cx, |_: &mut Self, _, cx| Self::choose_files(cx));
        // the two stand below what is scrolled, so they are always seen
        div().flex().flex_col().flex_1().min_h_0().gap(d.section_gap).child(page).child(
            // as high as their words, however high the panel is
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(d.section_gap)
                .children(chosen)
                .child(
                    div().flex().child(
                        Button::new("take-one", words.take_one_more())
                            .icon(Icon::Camera)
                            .tone(Tone::Secondary)
                            .wide()
                            .on_click(more),
                    ),
                )
                .child(div().flex().child(
                    Button::new("add", words.add_picture()).icon(Icon::Plus).tone(Tone::Secondary).wide().on_click(add),
                )),
        )
    }

    /// What can be done with one picture on the sheet.
    fn picture_tools(words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let button =
            |id: &'static str, icon, name: &'static str| Button::new(id, name).icon_only(icon).tone(Tone::Secondary);
        let turn = |by: f64| {
            act(cx, move |screen: &mut Self, _, cx| {
                screen.change_sheet(|work| work.turn_chosen(by.to_radians()), cx);
            })
        };
        let flip = act(cx, |screen: &mut Self, _, cx| {
            screen.change_picture(
                |kind| {
                    if let Kind::Picture { flipped, .. } = kind {
                        *flipped = !*flipped;
                    }
                },
                cx,
            );
        });
        let tip = act(cx, |screen: &mut Self, _, cx| {
            screen.change_picture(
                |kind| {
                    if let Kind::Picture { tipped, .. } = kind {
                        *tipped = !*tipped;
                    }
                },
                cx,
            );
        });
        let crop = act(cx, |screen: &mut Self, _, cx| screen.crop_chosen(cx));
        let own = act(cx, |screen: &mut Self, _, cx| {
            screen.change_picture(
                |kind| {
                    if let Kind::Picture { picture, block, .. } = kind {
                        block.size = Size::new(f64::from(picture.width()), f64::from(picture.height()));
                    }
                },
                cx,
            );
        });
        div()
            .flex()
            .gap(Look::of(cx).density.inline_gap)
            .child(button("turn-left", Icon::RotateCcw, words.turn_left()).on_click(turn(-90.0)))
            .child(button("turn-right", Icon::RotateCw, words.turn_right()).on_click(turn(90.0)))
            .child(button("flip", Icon::FlipHorizontal, words.flip_sideways()).on_click(flip))
            .child(button("tip", Icon::FlipVertical, words.flip_over()).on_click(tip))
            .child(button("crop-it", Icon::Crop, words.crop()).on_click(crop))
            .child(button("own-size", Icon::Resize, words.its_own_size()).on_click(own))
    }

    /// The eight ways pictures can stand on a sheet.
    fn ways(&self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let order = self.work.order();
        let count = self.work.pictures().clamp(2, 5);
        let options = Way::ALL.map(|way| LayoutOption {
            label: way_name(way, words).into(),
            #[allow(clippy::cast_possible_truncation, reason = "each lies between 0 and 1")]
            cells: way.cells(count).into_iter().map(|cell| cell.map(|part| (part / 100.0) as f32)).collect(),
        });
        let chosen = Way::ALL.iter().position(|way| *way == order.way).unwrap_or_default();
        let pick = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let way = Way::ALL[*to];
            screen.reorder(|order| order.way = way, cx);
        });
        let about = if order.way == Way::Free {
            words.free_hint().to_owned()
        } else {
            words.change_places_hint(way_name(order.way, words))
        };
        div()
            .flex()
            .flex_col()
            .gap(Look::of(cx).density.row_gap)
            .child(LayoutPicker::new("way", options, chosen, pick))
            .child(hint(about, cx))
    }

    pub(super) fn reorder(&mut self, change: impl FnOnce(&mut Order), cx: &mut Context<'_, Self>) {
        let mut order = self.work.order();
        change(&mut order);
        self.change_sheet(|work| work.set_order(order), cx);
        self.fit(cx);
    }

    /// What the sheet is of.
    pub(super) fn grounds(&self, words: Words, cx: &Context<'_, Self>) -> Segmented {
        const GROUNDS: [Ground; 3] = [Ground::White, Ground::Dark, Ground::None];
        let ground = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let ground = GROUNDS[*to];
            screen.change_sheet(|work| work.set_ground(ground), cx);
        });
        let chosen = GROUNDS.iter().position(|ground| Some(*ground) == self.work.ground());
        Segmented::new("ground", [words.white(), words.dark(), words.none()], chosen, ground).fill()
    }

    fn sheet_options(&self, words: Words, cx: &Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let order = self.work.order();
        let mut page = div().flex().flex_col().gap(look.density.section_gap);
        if order.way.grows() {
            let same = if order.way == Way::Column { words.same_width() } else { words.same_height() };
            let sizes = change(cx, |screen: &mut Self, to: &usize, _, cx| {
                let same = *to == 1;
                screen.reorder(|order| order.same_size = same, cx);
            });
            let sizes = Segmented::new("sizes", [words.keep_each(), same], usize::from(order.same_size), sizes);
            page = page.child(section(words.size_of_it(), sizes, cx));
            if !order.same_size {
                const EDGES: [Edge; 3] = [Edge::Start, Edge::Middle, Edge::End];
                let edges = change(cx, |screen: &mut Self, to: &usize, _, cx| {
                    let edge = EDGES[*to];
                    screen.reorder(|order| order.align = edge, cx);
                });
                let chosen = EDGES.iter().position(|edge| *edge == order.align).unwrap_or_default();
                let edges =
                    Segmented::new("align", [words.at_start(), words.at_middle(), words.at_end()], chosen, edges);
                page = page.child(section(words.align(), edges, cx));
            }
        }
        let numbers = Switch::new(
            "numbers",
            self.work.is_numbered(),
            change(cx, |screen: &mut Self, on: &bool, _, cx| {
                let on = *on;
                screen.change_sheet(|work| work.set_numbered(on), cx);
            }),
        );
        page.child(section(words.ground(), self.grounds(words, cx), cx))
            .child(OptionList::new([OptionRow::new(words.number_pictures(), numbers)]))
    }
}

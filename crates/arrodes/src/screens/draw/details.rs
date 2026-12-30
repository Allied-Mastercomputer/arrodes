//! Everything about the chosen mark, at the right of the window.

use std::path::PathBuf;

use allied_gpui::{
    Button, Chip, FloatingCard, Icon, Look, Note, NoteTone, NumberField, OptionList, OptionRow, PanelSide, Segmented,
    Select, SliderRow, Styling, Swatches, Switch, Tone, WindowPanel,
};
use arrodes_core::drawing::hand::Hand;
use arrodes_core::drawing::join::Way;
use arrodes_core::drawing::mark::{family_named, Align, HideLook, Kind, Mark, ShapeLook, Sign, StressLook, GRAIN_ROOM};
use arrodes_core::drawing::sheet::Id;
use arrodes_core::reshape::Block;
use gpui_kit::{
    div, AnyElement, Context, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, SharedString,
    StatefulInteractiveElement, Styled,
};

use super::panel::section;
use super::{DrawEvent, DrawScreen};
use crate::screens::ink::colour;
use crate::screens::support::{act, change, hint};
use crate::screens::tools::{colours, Drawn};
use crate::studio::Studio;
use crate::words::Words;

/// The roundest corners that are offered, in pixels of the picture.
const ROUNDEST: f64 = 60.0;
/// How far from the picture something can be put by its number, and how large it can be made.
const FARTHEST: f32 = 20_000.0;
/// A mark is never quite gone: it could not be found again.
const FAINTEST: f64 = 0.1;

/// What a mark is called at the head of the panel.
fn called(kind: &Kind, words: Words) -> &'static str {
    match kind {
        Kind::Shape { .. } | Kind::Line { .. } => words.shape(),
        Kind::Arrow { .. } => words.arrow(),
        Kind::Pen { .. } => words.pen(),
        Kind::Text { .. } => words.text(),
        Kind::Sign { .. } => words.sign(),
        Kind::Hide { .. } => words.hidden_place(),
        Kind::Stress { .. } => words.pointed_out(),
        Kind::Picture { .. } => words.picture(),
    }
}

#[allow(clippy::cast_possible_truncation, reason = "a part between 0 and 1")]
fn part(value: f64, (least, most): (f64, f64)) -> f32 {
    ((value - least) / (most - least)).clamp(0.0, 1.0) as f32
}

fn value(part: f32, (least, most): (f64, f64)) -> f64 {
    least + f64::from(part) * (most - least)
}

/// Where the new picture for an old one comes from.
#[derive(Debug, Clone, Copy)]
enum From {
    File,
    Clipboard,
    Shot,
}

impl DrawScreen {
    fn slide(
        id: &'static str,
        name: &'static str,
        shown: String,
        now: f32,
        set: impl Fn(&mut Self, f32, &mut Context<'_, Self>) + 'static,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let slide = change(cx, move |screen: &mut Self, to: &f32, _, cx| set(screen, *to, cx));
        SliderRow::new(id, name, shown, now, slide).into_any_element()
    }

    fn flag(
        id: &'static str,
        name: &'static str,
        on: bool,
        set: impl Fn(&mut Self, bool, &mut Context<'_, Self>) + 'static,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let flip = change(cx, move |screen: &mut Self, on: &bool, _, cx| set(screen, *on, cx));
        OptionList::new([OptionRow::new(name, Switch::new(id, on, flip))]).into_any_element()
    }

    /// The names of the typefaces are asked for once: there can be hundreds, and they do not change while a window is open.
    fn typefaces(&mut self) -> &[SharedString] {
        let writer = &self.writer;
        self.families.get_or_insert_with(|| writer.families().into_iter().map(SharedString::from).collect())
    }

    /// The panel about the one chosen mark, while it is asked for.
    pub(super) fn details(&mut self, words: Words, cx: &Context<'_, Self>) -> Option<WindowPanel> {
        self.typefaces();
        let look = Look::of(cx);
        let (id, mark) = self.work.hand.sheet.only_chosen()?;
        let close = act(cx, |screen: &mut Self, _, cx| {
            screen.open = None;
            cx.notify();
        });
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().text(&look.text.heading_16).child(called(&mark.kind, words)))
            .child(
                Button::new("close-details", words.close()).icon_only(Icon::Close).tone(Tone::Ghost).on_click(close),
            );
        let rows = div()
            .id("details")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(look.density.section_gap)
            .children(self.about(id, mark, words, cx));
        Some(WindowPanel::new(PanelSide::End).child(head).child(rows))
    }

    fn about(&self, id: Id, mark: &Mark, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let mut rows = self.own_rows(id, mark, words, cx);
        rows.extend(Self::common_rows(mark, words, cx));
        rows.extend(self.place_rows(mark, words, cx));
        rows.push(Self::order_row(words, cx));
        rows
    }

    /// The same over the drawing, where a panel beside it would leave it no room.
    pub(super) fn details_card(&mut self, words: Words, cx: &Context<'_, Self>) -> Option<AnyElement> {
        self.typefaces();
        let look = Look::of(cx);
        let (id, mark) = self.work.hand.sheet.only_chosen()?;
        let close = act(cx, |screen: &mut Self, _, cx| {
            screen.open = None;
            cx.notify();
        });
        let rows = div()
            .id("details-card")
            .flex()
            .flex_col()
            .max_h(self.room.size.height * 0.75)
            .overflow_y_scroll()
            .gap(look.density.section_gap)
            .children(self.about(id, mark, words, cx));
        let card = FloatingCard::new(called(&mark.kind, words), "").on_close(words.close(), close).child(rows);
        Some(card.into_any_element())
    }

    /// What only this kind of mark has.
    fn own_rows(&self, id: Id, mark: &Mark, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        match &mark.kind {
            Kind::Picture { .. } => vec![Self::replace_row(id, words, cx)],
            Kind::Text { .. } => self.text_rows(mark, words, cx),
            Kind::Shape { look, .. } => Self::shape_rows(*look, mark, words, cx),
            Kind::Hide { look, .. } if *look != HideLook::Black => {
                let name =
                    if *look == HideLook::Blocks { words.size_of_the_blocks() } else { words.strength_of_the_blur() };
                let now = part(mark.style.grain, GRAIN_ROOM);
                let set = |screen: &mut Self, to: f32, cx: &mut Context<'_, Self>| {
                    screen.restyle(|style| style.grain = value(to, GRAIN_ROOM), cx);
                };
                vec![Self::slide("grain", name, format!("{:.0} %", now * 100.0), now, set, cx)]
            }
            Kind::Stress { look, .. } if *look != StressLook::Magnifier => {
                let now = part(mark.style.dark, (0.0, 1.0));
                let set = |screen: &mut Self, to: f32, cx: &mut Context<'_, Self>| {
                    screen.restyle(|style| style.dark = f64::from(to), cx);
                };
                vec![Self::slide("dark", words.how_dark(), format!("{:.0} %", now * 100.0), now, set, cx)]
            }
            Kind::Sign { sign: Sign::Number(count) | Sign::Letter(count), .. } => {
                let set = change(cx, |screen: &mut Self, to: &f32, _, cx| {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "from 1 to 999")]
                    let new = to.round() as u32;
                    let writer = screen.writer.clone();
                    screen.edit(
                        |hand: &mut Hand| {
                            hand.relook(
                                |kind| {
                                    if let Kind::Sign { sign: Sign::Number(n) | Sign::Letter(n), .. } = kind {
                                        *n = new;
                                    }
                                },
                                &*writer,
                            );
                        },
                        cx,
                    );
                });
                #[allow(clippy::cast_precision_loss, reason = "from 1 to 999")]
                let field = NumberField::new("count", words.number(), *count as f32, (1.0, 999.0), set);
                let row =
                    div().flex().items_center().justify_between().child(hint(words.this_one_is(), cx)).child(field);
                vec![section(words.counting(), row, cx).into_any_element()]
            }
            _ => Vec::new(),
        }
    }

    fn text_rows(&self, mark: &Mark, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        const ALIGNS: [Align; 3] = [Align::Left, Align::Middle, Align::Right];
        let look = Look::of(cx);
        let (face, known) = (mark.style.typeface, self.families.as_deref().unwrap_or_default());
        let place = face.family.map(|name| known.iter().position(|other| other.as_ref() == name));
        let names = std::iter::once(SharedString::from(words.usual_typeface())).chain(known.iter().cloned());
        let choose = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let names = screen.families.as_deref().unwrap_or_default();
            let family = to.checked_sub(1).and_then(|i| names.get(i)).map(|name| family_named(name));
            screen.restyle(|style| style.typeface.family = family, cx);
        });
        let chosen = place.flatten().map_or(0, |i| i + 1);
        let bold = change(cx, |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.restyle(|style| style.typeface.bold = on, cx);
        });
        let italic = change(cx, |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.restyle(|style| style.typeface.italic = on, cx);
        });
        let fonts = div()
            .flex()
            .flex_col()
            .gap(look.density.row_gap)
            .child(Select::new("typeface", names, chosen, choose))
            .child(
                div()
                    .flex()
                    .gap(look.density.inline_gap)
                    .child(Chip::new("bold", words.bold(), face.bold, bold).icon(Icon::Bold))
                    .child(Chip::new("italic", words.italic(), face.italic, italic).icon(Icon::Italic)),
            );
        let mut rows = vec![section(words.typeface(), fonts, cx).into_any_element()];
        if let (Some(name), Some(None)) = (face.family, place) {
            let note = Note::new(words.typeface_is_missing(name, words.usual_typeface())).tone(NoteTone::Warning);
            rows.push(note.into_any_element());
        }
        let align = change(cx, |screen: &mut Self, to: &usize, _, cx| {
            let align = ALIGNS[*to];
            screen.restyle(|style| style.align = align, cx);
        });
        let sides = [
            (Icon::TextAlignStart, words.at_the_left()),
            (Icon::TextAlignCenter, words.at_middle()),
            (Icon::TextAlignEnd, words.at_the_right()),
        ];
        let now = ALIGNS.iter().position(|align| *align == mark.style.align);
        rows.push(
            section(words.align(), Segmented::icons("align-text", sides, now, align).fill(), cx).into_any_element(),
        );
        rows
    }

    fn shape_rows(shape: ShapeLook, mark: &Mark, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let look = Look::of(cx);
        let inside = mark.style.inside.or((shape == ShapeLook::Filled).then_some(mark.style.colour));
        let fill = change(cx, |screen: &mut Self, on: &bool, _, cx| {
            let on = *on;
            screen.refill(on.then(|| colours()[1]), cx);
        });
        let paint = change(cx, |screen: &mut Self, to: &usize, _, cx| screen.refill(Some(colours()[*to]), cx));
        let shades = colours().into_iter().zip(words.colours());
        let shades = shades.map(|(of, name)| (name.into(), colour(of, 1.0))).collect();
        let known = inside.and_then(|inside| colours().iter().position(|other| *other == inside));
        let filled = div()
            .flex()
            .items_center()
            .gap(look.density.row_gap)
            .child(Switch::new("fill", inside.is_some(), fill))
            .child(Swatches::new(shades, known.unwrap_or(usize::MAX), paint));
        let mut rows = vec![section(words.fill_it(), filled, cx).into_any_element()];
        if matches!(shape, ShapeLook::Box | ShapeLook::Rounded) {
            let round = if shape == ShapeLook::Rounded { mark.style.corners } else { 0.0 };
            let set = |screen: &mut Self, to: f32, cx: &mut Context<'_, Self>| {
                screen.round_corners(value(to, (0.0, ROUNDEST)), cx);
            };
            let now = part(round, (0.0, ROUNDEST));
            rows.push(Self::slide("round", words.rounded_corners(), format!("{round:.0} px"), now, set, cx));
        }
        rows
    }

    /// A shape gets something inside, or nothing. One that was filled by its look has a look without that afterwards.
    fn refill(&mut self, inside: Option<arrodes_core::drawing::mark::Colour>, cx: &mut Context<'_, Self>) {
        self.change_picture(
            |kind| {
                if let Kind::Shape { look, .. } = kind {
                    if *look == ShapeLook::Filled {
                        *look = ShapeLook::Box;
                    }
                }
            },
            cx,
        );
        self.restyle(|style| style.inside = inside, cx);
    }

    fn round_corners(&mut self, corners: f64, cx: &mut Context<'_, Self>) {
        let round = if corners < 1.0 { ShapeLook::Box } else { ShapeLook::Rounded };
        self.change_picture(
            |kind| {
                if let Kind::Shape { look, .. } = kind {
                    *look = round;
                }
            },
            cx,
        );
        self.restyle(|style| style.corners = corners, cx);
    }

    /// What every mark can have.
    fn common_rows(mark: &Mark, words: Words, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let mut rows = Vec::new();
        if matches!(mark.kind, Kind::Shape { .. } | Kind::Line { .. } | Kind::Arrow { .. }) {
            let set = |screen: &mut Self, on: bool, cx: &mut Context<'_, Self>| screen.restyle(|s| s.dashed = on, cx);
            rows.push(Self::flag("dashed", words.dashed_line(), mark.style.dashed, set, cx));
        }
        let now = part(mark.style.opacity, (FAINTEST, 1.0));
        let shown = format!("{:.0} %", mark.style.opacity * 100.0);
        let set = |screen: &mut Self, to: f32, cx: &mut Context<'_, Self>| {
            screen.restyle(|style| style.opacity = value(to, (FAINTEST, 1.0)), cx);
        };
        rows.push(Self::slide("opacity", words.opacity(), shown, now, set, cx));
        let set = |screen: &mut Self, on: bool, cx: &mut Context<'_, Self>| screen.restyle(|s| s.shadow = on, cx);
        rows.push(Self::flag("shadow", words.shadow(), mark.style.shadow, set, cx));
        rows
    }

    /// Where it stands and how large it is, in numbers. Pictures that are arranged have no place of their own.
    fn place_rows(&self, mark: &Mark, words: Words, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let look = Look::of(cx);
        let block = mark.block()?;
        if matches!(mark.kind, Kind::Picture { .. }) && self.work.is_sheet() && self.work.order().way != Way::Free {
            let free = act(cx, |screen: &mut Self, _, cx| screen.reorder(|order| order.way = Way::Free, cx));
            let free =
                Button::new("free", words.arrange_freely()).icon(Icon::Hand).tone(Tone::Secondary).on_click(free);
            let rows = div().flex().flex_col().gap(look.density.row_gap);
            let rows = rows.child(hint(words.the_arrangement_sets_them(), cx)).child(free);
            return Some(section(words.place_and_size(), rows, cx).into_any_element());
        }
        let field = |id: &'static str,
                     unit: &'static str,
                     name: &'static str,
                     now: f64,
                     least: f32,
                     set: fn(Block, f64) -> Block| {
            let set = change(cx, move |screen: &mut Self, to: &f32, _, cx| {
                let to = f64::from(*to);
                screen.change_block(|block| set(block, to), cx);
            });
            #[allow(clippy::cast_possible_truncation, reason = "a place in a picture")]
            let now = now.round() as f32;
            NumberField::new(id, name, now, (least, FARTHEST), set).unit(unit).plain()
        };
        let corner = block.middle - block.size.to_vec2() / 2.0;
        let mut fields = vec![
            field("from-left", "X", words.left_edge(), corner.x, -FARTHEST, |block, to| {
                let middle = kurbo::Point::new(to + block.size.width / 2.0, block.middle.y);
                Block { middle, ..block }
            }),
            field("from-top", "Y", words.top_edge(), corner.y, -FARTHEST, |block, to| {
                let middle = kurbo::Point::new(block.middle.x, to + block.size.height / 2.0);
                Block { middle, ..block }
            }),
        ];
        // words are as large as their letters, which have a number of their own
        if !matches!(mark.kind, Kind::Text { .. } | Kind::Sign { .. }) {
            let picture = matches!(mark.kind, Kind::Picture { .. });
            // the corner stays where it is; a picture keeps its shape
            let wide: fn(Block, f64) -> Block = if picture {
                |block, to| sized(block, block.size * (to / block.size.width.max(1.0)))
            } else {
                |block, to| sized(block, kurbo::Size::new(to, block.size.height))
            };
            let high: fn(Block, f64) -> Block = if picture {
                |block, to| sized(block, block.size * (to / block.size.height.max(1.0)))
            } else {
                |block, to| sized(block, kurbo::Size::new(block.size.width, to))
            };
            fields.push(field("wide", "W", words.width(), block.size.width, 8.0, wide));
            fields.push(field("high", "H", words.height(), block.size.height, 8.0, high));
        }
        let fields = div().grid().grid_cols(2).gap(look.density.inline_gap).children(fields);
        Some(section(words.place_and_size(), fields, cx).into_any_element())
    }

    fn order_row(words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let button = |id: &'static str, icon, name: &'static str, run: fn(&mut Hand)| {
            let run = act(cx, move |screen: &mut Self, _, cx| screen.edit(run, cx));
            Button::new(id, name).icon_only(icon).tone(Tone::Ghost).on_click(run)
        };
        div()
            .flex()
            .gap(Look::of(cx).density.inline_gap)
            .child(button("twin", Icon::CopyPlus, words.one_more_of_it(), |hand| hand.sheet.duplicate_chosen()))
            .child(button("front", Icon::BringToFront, words.in_front(), |hand| hand.sheet.order_chosen(true)))
            .child(button("behind", Icon::SendToBack, words.behind(), |hand| hand.sheet.order_chosen(false)))
            .child(button("fast", Icon::Lock, words.hold_fast(), |hand| {
                hand.sheet.change_chosen(|mark| Mark { fast: true, ..mark.clone() });
                hand.sheet.choose([]);
            }))
            .child(div().flex_1())
            .child(button("remove-it", Icon::Trash, words.remove(), |hand| hand.sheet.remove_chosen()))
            .into_any_element()
    }

    // ---- another picture in the place of one ----

    fn replace_row(id: Id, words: Words, cx: &Context<'_, Self>) -> AnyElement {
        let button = |name: &'static str, icon, label: &'static str, from: From| {
            let run = act(cx, move |screen: &mut Self, _, cx| screen.replace(id, from, cx));
            Button::new(name, label).icon(icon).tone(Tone::Secondary).on_click(run)
        };
        let rows = div()
            .flex()
            .flex_col()
            .gap(Look::of(cx).density.inline_gap)
            .child(hint(words.it_keeps_its_place(), cx))
            .child(button("from-file", Icon::Folder, words.a_file(), From::File))
            .child(button("from-clipboard", Icon::Copy, words.the_clipboard(), From::Clipboard))
            .child(button("from-shot", Icon::Camera, words.with_a_new_shot(), From::Shot));
        section(words.replace_this_picture(), rows, cx).into_any_element()
    }

    fn replace(&mut self, id: Id, from: From, cx: &mut Context<'_, Self>) {
        let system = self.studio.read(cx).system().clone();
        match from {
            From::Shot => self.take_one(Some(id), cx),
            From::Clipboard => {
                let job = cx.background_executor().spawn(async move { system.clipboard.picture() });
                cx.spawn(async move |screen, cx| {
                    if let Ok(Some(picture)) = job.await {
                        let _ = screen.update(cx, |screen: &mut Self, cx| screen.put_in_place(id, picture, cx));
                    }
                })
                .detach();
            }
            From::File => {
                let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
                let answer = cx.prompt_for_paths(options);
                cx.spawn(async move |screen, cx| {
                    let Ok(Ok(Some(mut paths))) = answer.await else { return };
                    let Some(path): Option<PathBuf> = paths.pop() else { return };
                    let picture = cx.background_executor().spawn(async move { system.files.load_picture(&path) }).await;
                    let _ = screen.update(cx, |screen: &mut Self, cx| match picture {
                        Ok(picture) => screen.put_in_place(id, picture, cx),
                        Err(error) => screen.studio.update(cx, |_, cx| Studio::tell(error.to_string(), cx)),
                    });
                })
                .detach();
            }
        }
    }

    /// A new shot is taken: to stand in the place of a picture, or as one more.
    pub(super) fn take_one(&mut self, replaces: Option<Id>, cx: &mut Context<'_, Self>) {
        self.replacing = replaces;
        cx.emit(DrawEvent::TakeOne);
        cx.notify();
    }
}

/// A block with another size, whose upper left corner stays where it is.
fn sized(block: Block, size: kurbo::Size) -> Block {
    Block { middle: block.middle + (size - block.size).to_vec2() / 2.0, size, ..block }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_size_leaves_the_corner_where_it_is() {
        let block = Block { middle: (100.0, 50.0).into(), size: (200.0, 100.0).into(), angle: 0.0 };
        let larger = sized(block, (300.0, 100.0).into());
        assert_eq!((larger.middle, larger.size), ((150.0, 50.0).into(), (300.0, 100.0).into()));
    }
}

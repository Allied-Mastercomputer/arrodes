//! Joining pictures: side by side or stacked, in the order the person drags them into.

use std::sync::Arc;

use allied_gpui::{Badge, Button, ButtonSize, CountBadge, Icon, Look, Segmented, Switch, Tone, WindowBar, WindowFrame};
use arrodes_core::bitmap::Bitmap;
use arrodes_core::compose::{Direction, Layout};
use arrodes_core::markup::{Document, Ink};
use gpui_kit::{
    div, img, prelude::FluentBuilder, Context, Entity, EventEmitter, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement, PathPromptOptions, Render, RenderImage,
    Styled, StyledImage, Window,
};

use super::marks;
use super::support::{act, change, hint, title_bar, to_image};
use crate::studio::{Next, Studio};

/// The gaps offered, in pixels of the joined picture.
const GAPS: [u32; 3] = [0, 16, 32];
/// Pixels of a picture on the screen: enough for a window at 200%.
const SHOWN: u32 = 1200;

pub enum MergeEvent {
    Annotate(Document),
}

struct Piece {
    picture: Arc<Bitmap>,
    image: Arc<RenderImage>,
}

pub struct MergeScreen {
    studio: Entity<Studio>,
    pieces: Vec<Piece>,
    direction: Direction,
    gap: usize,
    numbered: bool,
    held: Option<usize>,
    copied: bool,
}

impl EventEmitter<MergeEvent> for MergeScreen {}

impl MergeScreen {
    pub fn new(studio: Entity<Studio>) -> Self {
        let direction = Direction::default();
        Self { studio, pieces: Vec::new(), direction, gap: 1, numbered: true, held: None, copied: false }
    }

    pub fn add(&mut self, picture: Bitmap, cx: &mut Context<'_, Self>) {
        let image = to_image(&picture.fitted(SHOWN, SHOWN));
        self.pieces.push(Piece { picture: Arc::new(picture), image });
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<'_, Self>) {
        self.copied = false;
        cx.notify();
    }

    fn join(
        &mut self,
        cx: &mut Context<'_, Self>,
        then: impl FnOnce(&mut Self, Bitmap, &mut Context<'_, Self>) + 'static,
    ) {
        let pictures = self.pieces.iter().map(|piece| piece.picture.clone()).collect();
        let layout = Layout { direction: self.direction, gap: GAPS[self.gap], numbered: self.numbered };
        let screen = cx.weak_entity();
        self.studio.update(cx, |studio, cx| {
            studio.join_pictures(pictures, layout, cx, move |_, joined, cx| {
                // the studio is busy until this returns, and what comes next needs it
                cx.defer(move |cx| {
                    let _ = screen.update(cx, |screen, cx| {
                        screen.copied = true;
                        then(screen, joined, cx);
                        cx.notify();
                    });
                });
            });
        });
    }

    /// Asks for picture files and adds them.
    fn choose_files(&mut self, cx: &mut Context<'_, Self>) {
        let options = PathPromptOptions { files: true, directories: false, multiple: true, prompt: None };
        let answer = cx.prompt_for_paths(options);
        let files = self.studio.read(cx).system().files.clone();
        cx.spawn(async move |screen, cx| {
            let Ok(Ok(Some(paths))) = answer.await else { return };
            for path in paths {
                let files = files.clone();
                let read = cx.background_executor().spawn(async move { files.load_picture(&path) }).await;
                if let Ok(picture) = read {
                    let _ = screen.update(cx, |screen, cx| screen.add(picture, cx));
                }
            }
        })
        .detach();
    }

    fn piece(&self, index: usize, piece: &Piece, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let words = self.studio.read(cx).words();
        let held = self.held == Some(index);
        let remove = act(cx, move |screen: &mut Self, _, cx| {
            screen.held = None;
            screen.pieces.remove(index);
            screen.changed(cx);
        });
        div()
            .id(("piece", index))
            .debug_selector(|| format!("piece {}", index + 1))
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .cursor_grab()
            .when(held, |piece| piece.opacity(look.opacity.disabled))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |screen, _: &MouseDownEvent, _, cx| {
                    screen.held = Some(index);
                    cx.notify();
                }),
            )
            // the held picture takes the place of the one it is dragged over
            .on_mouse_move(cx.listener(move |screen, event: &MouseMoveEvent, _, cx| {
                let dragging = event.pressed_button == Some(MouseButton::Left);
                if let Some(held) = screen.held.filter(|held| dragging && *held != index) {
                    let piece = screen.pieces.remove(held);
                    screen.pieces.insert(index, piece);
                    screen.held = Some(index);
                    screen.changed(cx);
                }
            }))
            .child(img(piece.image.clone()).size_full().object_fit(ObjectFit::Contain))
            .when(self.numbered, |piece| {
                piece.child(div().absolute().left(look.density.inset).top(look.density.inset).child(CountBadge {
                    value: index + 1,
                    color: marks::color(Ink::Red),
                    ink: look.color.status_danger_on_solid,
                }))
            })
            .when(self.pieces.len() > 1, |piece| {
                piece.child(
                    div().absolute().right(look.density.inset).top(look.density.inset).occlude().child(
                        Button::new(("remove", index), words.remove_picture())
                            .icon_only(Icon::Close)
                            .tone(Tone::Secondary)
                            .size(ButtonSize::Small)
                            .on_click(remove),
                    ),
                )
            })
    }
}

impl Render for MergeScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let (c, d) = (&look.color, &look.density);
        let words = self.studio.read(cx).words();
        let title = title_bar(words.merge(), |window, _| window.remove_window(), cx);
        let title = if self.copied { title.status(Badge::done(words.copied_and_saved())) } else { title };
        let gap = [None, Some(d.row_gap), Some(d.section_gap)][self.gap];
        let pieces: Vec<_> = self.pieces.iter().enumerate().map(|(i, p)| self.piece(i, p, cx)).collect();
        let few = pieces.is_empty();
        let top = WindowBar::top()
            .child(Segmented::new(
                "direction",
                [words.row(), words.column()],
                usize::from(self.direction == Direction::Column),
                change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                    screen.direction = [Direction::Row, Direction::Column][*chosen];
                    screen.changed(cx);
                }),
            ))
            .child(hint(words.gap(), cx))
            .child(Segmented::new(
                "gap",
                [words.gap_none(), words.gap_medium(), words.gap_wide()],
                self.gap,
                change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                    screen.gap = *chosen;
                    screen.changed(cx);
                }),
            ))
            .child(Switch::new(
                "numbered",
                self.numbered,
                change(cx, |screen: &mut Self, on: &bool, _, cx| {
                    screen.numbered = *on;
                    screen.changed(cx);
                }),
            ))
            .child(hint(words.number_pictures(), cx))
            .end(
                Button::new("add", words.add_picture())
                    .icon(Icon::Plus)
                    .tone(Tone::Secondary)
                    .on_click(act(cx, |screen: &mut Self, _, cx| screen.choose_files(cx))),
            );
        let bottom = WindowBar::bottom()
            .child(hint(words.drag_to_order(), cx))
            .end(
                Button::new("annotate", words.annotate())
                    .icon(Icon::Arrow)
                    .tone(Tone::Secondary)
                    .disabled(few)
                    .on_click(act(cx, |screen: &mut Self, _, cx| {
                        screen.join(cx, |_, joined, cx| cx.emit(MergeEvent::Annotate(Document::of_picture(joined))));
                    })),
            )
            .end(Button::new("copy", words.copy_and_save()).icon(Icon::Copy).disabled(few).on_click(act(
                cx,
                |screen: &mut Self, _, cx| {
                    screen.join(cx, |screen, joined, cx| {
                        let document = Document::of_picture(joined);
                        screen.studio.update(cx, |studio, cx| {
                            studio.save_document(&document, cx);
                            let (text, folder) =
                                (studio.words().copied_and_saved(), studio.picture_folder().to_owned());
                            studio.answer(text, Next::Folder(folder), cx);
                        });
                    });
                },
            )));
        WindowFrame::new()
            .child(title)
            .child(top)
            .child(
                div()
                    .id("pieces")
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .p(d.panel_padding)
                    .bg(c.surface_sunken)
                    .when(self.direction == Direction::Column, Styled::flex_col)
                    .when_some(gap, Styled::gap)
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|screen, _: &MouseUpEvent, _, cx| {
                            screen.held = None;
                            cx.notify();
                        }),
                    )
                    .children(pieces),
            )
            .child(bottom)
    }
}

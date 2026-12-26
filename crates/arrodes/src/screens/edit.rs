//! Marking up a picture, right where it was taken.

use std::path::PathBuf;
use std::sync::Arc;

use allied_gpui::{
    Button, ButtonSize, Field, Icon, Look, ScreenNote, Segmented, SelectionFrame, Swatches, ToolButton, Toolbar,
    ToolbarSeparator,
};
use arrodes_core::area::Area;
use arrodes_core::editor::{Editor, Tool};
use arrodes_core::markup::{Document, Ink, Weight};
use arrodes_core::port::Monitor;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    div, img, prelude::FluentBuilder, App, AppContext, Bounds, Context, CursorStyle, Entity, EventEmitter, FocusHandle,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Render, RenderImage, Styled, Subscription, Window,
};

use super::marks::{self, Hidden};
use super::place::View;
use super::support::{act, change, keep_out, to_image};
use crate::studio::Studio;

/// What the person wants after the marks.
pub enum EditEvent {
    Done { document: Document, file: Option<PathBuf> },
    Again,
}

/// The field for a text mark, open while one is typed.
struct Writing {
    state: Entity<InputState>,
    _follow: Subscription,
}

pub struct EditScreen {
    studio: Entity<Studio>,
    editor: Editor,
    view: View,
    picture: Arc<RenderImage>,
    pointer: Option<(Area, Arc<RenderImage>)>,
    hidden: Hidden,
    writing: Option<Writing>,
    /// The file that holds exactly what is shown.
    file: Option<PathBuf>,
    focus: FocusHandle,
}

impl EventEmitter<EditEvent> for EditScreen {}

impl EditScreen {
    pub fn new(
        studio: Entity<Studio>,
        document: Document,
        file: Option<PathBuf>,
        monitor: &Monitor,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        keep_out(window, studio.read(cx).system());
        let settings = studio.read(cx).settings();
        let (ink, weight) = (settings.ink, settings.weight);
        let shot = document.shot().clone();
        // a shot lies where it was taken; a picture from a file has no place and goes to the middle
        let view = if shot.area.within(monitor.area).is_some() && document.frame() != shot.picture.bounds() {
            View::of_monitor(monitor, (shot.area.left, shot.area.top))
        } else {
            let window_bounds = Bounds { origin: gpui_kit::Point::default(), size: window.viewport_size() };
            View::centered(shot.picture.bounds(), window_bounds, monitor.scale)
        };
        let pointer = shot.pointer.as_ref().map(|(patch, (left, top))| {
            (Area { left: *left, top: *top, width: patch.width(), height: patch.height() }, to_image(patch))
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            studio,
            editor: Editor::new(document, ink, weight),
            view,
            picture: to_image(&shot.picture),
            pointer,
            hidden: Hidden::default(),
            writing: None,
            file,
            focus,
        }
    }

    /// After every change: the blocks and the clipboard follow.
    fn changed(&mut self, cx: &mut Context<'_, Self>) {
        self.file = None;
        let document = self.editor.document().clone();
        self.hidden.follow(&document);
        self.studio.update(cx, |studio, cx| studio.document_changed(document, cx));
        cx.notify();
    }

    fn finish_writing(&mut self, cx: &mut Context<'_, Self>) {
        self.writing = None;
        if self.editor.finish_typing() {
            self.changed(cx);
        }
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.finish_writing(cx);
        let reach = self.view.reach(Look::of(cx).density.inset);
        self.editor.press(self.view.to_picture(event.position), reach);
        if self.editor.typing().is_some() {
            let state = cx.new(|cx| InputState::new(window, cx));
            let follow = cx.subscribe_in(&state, window, |screen, state, event: &InputEvent, window, cx| match event {
                InputEvent::Change => screen.editor.type_text(state.read(cx).value().to_string()),
                InputEvent::PressEnter { .. } => {
                    screen.finish_writing(cx);
                    window.focus(&screen.focus, cx);
                }
                _ => {}
            });
            state.update(cx, |state, cx| state.focus(window, cx));
            self.writing = Some(Writing { state, _follow: follow });
            // the press would take the focus away from the new field again
            cx.stop_propagation();
        }
        cx.notify();
    }

    fn take(&mut self, tool: Tool, cx: &mut Context<'_, Self>) {
        self.finish_writing(cx);
        self.editor.tool = tool;
        cx.notify();
    }

    fn undo(&mut self, cx: &mut Context<'_, Self>) {
        self.writing = None;
        self.editor.undo();
        self.changed(cx);
    }

    fn redo(&mut self, cx: &mut Context<'_, Self>) {
        self.writing = None;
        self.editor.redo();
        self.changed(cx);
    }

    fn done(&mut self, cx: &mut Context<'_, Self>) {
        self.finish_writing(cx);
        cx.emit(EditEvent::Done { document: self.editor.document().clone(), file: self.file.clone() });
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<'_, Self>) {
        let (key, held) = (event.keystroke.key.as_str(), event.keystroke.modifiers);
        if self.writing.is_some() {
            if key == "escape" {
                self.writing = None;
                self.editor.cancel();
                cx.notify();
            }
            return;
        }
        match key {
            "z" if held.control && !held.shift => self.undo(cx),
            "y" | "z" if held.control => self.redo(cx),
            "enter" | "escape" => self.done(cx),
            _ if held.control || held.alt => {}
            key => {
                if let Some(tool) = Tool::ALL.into_iter().find(|tool| tool.key() == key) {
                    self.take(tool, cx);
                }
            }
        }
    }

    fn tools(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let words = self.studio.read(cx).words();
        let (editor, document) = (&self.editor, self.editor.document());
        let named = [
            (Tool::Select, Icon::Pointer, words.select()),
            (Tool::Line, Icon::Line, words.line()),
            (Tool::Frame, Icon::Frame, words.frame()),
            (Tool::Arrow, Icon::Arrow, words.arrow()),
            (Tool::Text, Icon::Text, words.text()),
            (Tool::Blur, Icon::Blur, words.blur()),
        ];
        let tools = named.map(|(tool, icon, label)| {
            ToolButton::new(tool.key(), icon, label, act(cx, move |screen: &mut Self, _, cx| screen.take(tool, cx)))
                .show_label()
                .pressed(editor.tool == tool)
        });
        let inks = Ink::ALL.map(|ink| (words.ink(ink).into(), marks::color(ink))).to_vec();
        let ink = Ink::ALL.iter().position(|ink| *ink == editor.ink).unwrap_or_default();
        let weight = Weight::ALL.iter().position(|weight| *weight == editor.weight).unwrap_or_default();
        Toolbar::new()
            .children(tools)
            .child(ToolbarSeparator)
            .child(Swatches::new(
                inks,
                ink,
                change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                    screen.editor.ink = Ink::ALL[*chosen];
                    screen.keep_hand(cx);
                }),
            ))
            .child(Segmented::new(
                "weight",
                ["S", "M", "L"],
                weight,
                change(cx, |screen: &mut Self, chosen: &usize, _, cx| {
                    screen.editor.weight = Weight::ALL[*chosen];
                    screen.keep_hand(cx);
                }),
            ))
            .child(ToolbarSeparator)
            .when(self.pointer.is_some(), |bar| {
                let flip = act(cx, |screen: &mut Self, _, cx| {
                    screen.editor.toggle_pointer();
                    screen.changed(cx);
                });
                let shown = document.shows_pointer();
                bar.child(
                    ToolButton::new("pointer", Icon::Click, words.pointer_short(), flip).show_label().pressed(shown),
                )
            })
            .child(
                ToolButton::new(
                    "undo",
                    Icon::Undo,
                    words.undo_key(),
                    act(cx, |screen: &mut Self, _, cx| screen.undo(cx)),
                )
                .disabled(!document.can_undo()),
            )
            .child(
                ToolButton::new(
                    "redo",
                    Icon::Redo,
                    words.redo_key(),
                    act(cx, |screen: &mut Self, _, cx| screen.redo(cx)),
                )
                .disabled(!document.can_redo()),
            )
            .child(ToolbarSeparator)
            .child(
                ToolButton::new(
                    "again",
                    Icon::Region,
                    words.pick_again(),
                    act(cx, |_: &mut Self, _, cx| cx.emit(EditEvent::Again)),
                )
                .show_label(),
            )
            .child(
                ToolButton::new(
                    "save",
                    Icon::Save,
                    words.save(),
                    act(cx, |screen: &mut Self, _, cx| {
                        let document = screen.editor.document().clone();
                        screen.file = Some(screen.studio.update(cx, |studio, cx| studio.save_document(&document, cx)));
                    }),
                )
                .show_label(),
            )
            .child(
                Button::new("done", words.done())
                    .icon(Icon::Check)
                    .size(ButtonSize::Large)
                    .on_click(act(cx, |screen: &mut Self, _, cx| screen.done(cx))),
            )
    }

    /// The next picture starts with the same colour and size.
    fn keep_hand(&self, cx: &mut Context<'_, Self>) {
        let (ink, weight) = (self.editor.ink, self.editor.weight);
        self.studio.update(cx, |studio, cx| {
            studio.change_settings(|settings| (settings.ink, settings.weight) = (ink, weight), cx);
        });
        cx.notify();
    }

    /// Below the frame, else above it, else inside its lower edge.
    fn tools_top(frame: Bounds<Pixels>, room: Pixels, cx: &App) -> Pixels {
        let look = Look::of(cx);
        let d = &look.density;
        let height = look.part.shell_header + d.stack_gap + d.control_sm + d.inset * 2.0;
        let below = frame.origin.y + frame.size.height + d.section_gap;
        if below + height <= room {
            below
        } else if frame.origin.y >= height + d.section_gap {
            frame.origin.y - height - d.section_gap
        } else {
            room - height - d.section_gap
        }
    }
}

impl Render for EditScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let look = Look::of(cx);
        let words = self.studio.read(cx).words();
        let area = self.editor.frame();
        let frame = self.view.bounds(area);
        let picture = self.view.bounds(self.editor.document().shot().picture.bounds());
        let marks: Vec<_> = self
            .editor
            .document()
            .marks()
            .iter()
            .filter(|mark| mark.shape != arrodes_core::markup::Shape::Blur)
            .chain(self.editor.draft())
            .cloned()
            .collect();
        let pointer = self.pointer.as_ref().filter(|_| self.editor.document().shows_pointer());
        let place = |bounds: Bounds<Pixels>, image: &Arc<RenderImage>| {
            let image = img(image.clone()).absolute().left(bounds.origin.x).top(bounds.origin.y);
            image.w(bounds.size.width).h(bounds.size.height)
        };
        let size_top = frame.origin.y - look.density.control_sm - look.density.inset;
        let field = self.writing.as_ref().zip(self.editor.typing()).map(|(writing, typing)| {
            let at = self.view.to_window(typing.at);
            let field = Field::new(&writing.state, words.text());
            div().absolute().occlude().left(at.x).top(at.y).w(look.part.field_width).child(field)
        });
        let tools_top = Self::tools_top(frame, window.viewport_size().height, cx);
        let cursor = match self.editor.tool {
            Tool::Select => CursorStyle::OpenHand,
            Tool::Text => CursorStyle::IBeam,
            _ => CursorStyle::Crosshair,
        };
        div()
            .id("edit")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(look.color.surface_sunken)
            .cursor(cursor)
            .on_key_down(cx.listener(|screen, event: &KeyDownEvent, _, cx| screen.key(event, cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_move(cx.listener(|screen, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    screen.editor.move_to(screen.view.to_picture(event.position));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|screen, event: &MouseUpEvent, _, cx| {
                    if screen.editor.release(screen.view.to_picture(event.position)) {
                        screen.changed(cx);
                    }
                    cx.notify();
                }),
            )
            .child(place(picture, &self.picture))
            .children(pointer.map(|(area, image)| place(self.view.bounds(*area), image)))
            .children(self.hidden.draw(self.view))
            .child(marks::draw(marks, self.view, cx))
            .child(SelectionFrame::new(frame).handles(true).shade())
            .child(
                div()
                    .absolute()
                    .left(frame.origin.x)
                    .top(size_top.max(look.density.inset))
                    .child(ScreenNote::new(format!("{} × {}", area.width, area.height))),
            )
            .children(field)
            .child(
                div()
                    .absolute()
                    .top(tools_top)
                    .left_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(look.density.stack_gap)
                    .child(self.tools(cx))
                    .child(ScreenNote::done(words.copied_follows())),
            )
    }
}

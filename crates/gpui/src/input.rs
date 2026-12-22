//! Native GPUI input adapter. Based in part on Zed Industries' GPUI 0.2.2
//! examples/input.rs (Apache-2.0). The text model is shared with Headless.
mod paint;
use super::{Event, Node, View};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, GlobalElementId, KeyDownEvent, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ShapedLine, SharedString, Style,
    TextRun, UTF16Selection, UnderlineStyle, Window, div, fill, point, prelude::*, px, relative,
    rgba, size,
};
use louvre_ui::editing::{EditSession, Motion};
use std::ops::Range;

pub(super) struct TextInput {
    parent: gpui::WeakEntity<View>,
    id: String,
    pub(super) handle: FocusHandle,
    pub(super) editor: EditSession,
    focus_document: bool,
    placeholder: SharedString,
    selecting: bool,
    layout: Option<paint::Layout>,
    scroll: Point<Pixels>,
    reveal: bool,
    blur: Option<gpui::Subscription>,
    focus_color: u32,
}

impl TextInput {
    pub(super) fn new(parent: gpui::WeakEntity<View>, node: &Node, cx: &mut Context<Self>) -> Self {
        Self {
            parent,
            id: node.id.clone(),
            handle: cx.focus_handle().tab_stop(true),
            editor: EditSession::new(node),
            focus_document: false,
            placeholder: node.placeholder.clone().into(),
            layout: None,
            scroll: Point::default(),
            selecting: false,
            reveal: true,
            blur: None,
            focus_color: node.style.focus_color,
        }
    }

    pub(super) fn set_selection(
        &mut self,
        anchor: usize,
        focus: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle.focus(window);
        self.editor.select(anchor, focus);
        self.changed(false, cx);
    }
    pub(super) fn composing(&self, window: &Window) -> bool {
        self.handle.is_focused(window) && self.editor.marked().is_some()
    }

    pub(super) fn sync(&mut self, node: &Node, cx: &mut Context<Self>) {
        self.placeholder = node.placeholder.clone().into();
        self.focus_color = node.style.focus_color;
        let model_changed =
            self.editor.committed_text() != node.text || self.editor.multiline() != node.multiline;
        let switched = self.editor.reconcile(node);
        if switched || model_changed {
            self.focus_document = switched && node.autofocus;
            self.layout = None;
            self.selecting = false;
            self.scroll = Point::default();
            self.reveal = true;
            cx.notify();
        }
    }

    fn changed(&mut self, publish: bool, cx: &mut Context<Self>) {
        if publish {
            let text = self.editor.text().to_owned();
            if let Ok(Some(model)) = self.parent.update(cx, |parent, cx| {
                parent.dispatch(&self.id, Event::Text(text), cx);
                parent
                    .runtime
                    .frame()
                    .find(&self.id)
                    .filter(|n| {
                        n.document.as_deref() == self.editor.document() && n.kind == "Input"
                    })
                    .map(|n| n.text.clone())
            }) {
                self.editor.sync(&model);
            }
        }
        self.reveal = true;
        cx.notify();
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.handle.focus(window);
        self.selecting = true;
        if self.editor.marked().is_some() {
            self.editor.cancel_composition();
        }
        let at = self.index(event.position);
        match event.click_count {
            2 => self.editor.select_word(at),
            3.. => {
                let line = self.editor.line(at);
                self.editor.select(line.start, line.end);
            }
            _ => self.editor.place(at, event.modifiers.shift),
        }
        self.changed(false, cx);
    }
    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            let index = self.index(event.position);
            self.editor.place(index, true);
            self.changed(false, cx);
        }
    }
    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let key = stroke.key.as_str();
        let m = stroke.modifiers;
        let primary = if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control
        };
        if self.editor.marked().is_some() {
            return;
        }
        let mut publish = false;
        let edit = &mut self.editor;
        match key {
            "a" if primary => edit.select_all(),
            "c" | "x" if primary => {
                if !edit.selection().is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        edit.selected_text().to_string(),
                    ));
                    if key == "x" {
                        publish = edit.commit(None, "");
                    }
                }
            }
            "v" if primary => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    publish = edit.commit(None, &text);
                }
            }
            "z" if primary => publish = if m.shift { edit.redo() } else { edit.undo() },
            "y" if primary => publish = edit.redo(),
            "space" if m.control && m.platform => window.show_character_palette(),
            "backspace" | "delete" => publish = edit.delete(key == "backspace"),
            "enter" if edit.multiline() && !primary => publish = edit.commit(None, "\n"),
            "enter" => {
                let _ = self
                    .parent
                    .update(cx, |view, cx| view.dispatch(&self.id, Event::Submit, cx));
            }
            _ => {
                let word = if cfg!(target_os = "macos") {
                    m.alt
                } else {
                    m.control
                };
                let motion = match key {
                    "left" if word => Motion::WordLeft,
                    "right" if word => Motion::WordRight,
                    "left" if primary => Motion::Home,
                    "right" if primary => Motion::End,
                    "left" => Motion::Left,
                    "right" => Motion::Right,
                    "up" | "home" if primary => Motion::Start,
                    "down" | "end" if primary => Motion::Finish,
                    "up" => Motion::Up,
                    "down" => Motion::Down,
                    "home" => Motion::Home,
                    "end" => Motion::End,
                    _ => return,
                };
                edit.move_cursor(motion, m.shift);
            }
        }
        self.changed(publish, cx);
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.editor.from_utf16(range);
        *actual = Some(self.editor.range_to_utf16(range.clone()));
        Some(self.editor.text()[range].to_string())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.editor.range_to_utf16(self.editor.selection()),
            reversed: self.editor.reversed(),
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.editor.marked().map(|r| self.editor.range_to_utf16(r))
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let publish = self.editor.unmark();
        self.changed(publish, cx);
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let publish = self.editor.commit(range, text);
        self.changed(publish, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.compose(range, text, selected);
        self.changed(false, cx);
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(self.range_bounds(self.editor.from_utf16(range), bounds, window))
    }
    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.layout.as_ref()?.bounds.localize(&point)?;
        Some(self.editor.to_utf16(self.index(point)))
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_document) {
            let handle = self.handle.clone();
            window.on_next_frame(move |window, _| window.focus(&handle));
        }
        if self.blur.is_none() {
            self.blur = Some(cx.on_blur(&self.handle, window, |this, _, cx| {
                this.editor.cancel_composition();
                this.selecting = false;
                cx.notify();
            }));
        }
        div()
            .flex()
            .size_full()
            .min_w_0()
            .min_h_0()
            .track_focus(&self.handle)
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_scroll_wheel(
                cx.listener(|this, event: &gpui::ScrollWheelEvent, window, cx| {
                    let delta = event.delta.pixel_delta(window.line_height());
                    if this.editor.multiline() || delta.x != px(0.) {
                        this.scroll.x -= delta.x;
                        this.scroll.y -= delta.y;
                        this.reveal = false;
                        cx.notify();
                        cx.stop_propagation();
                    }
                }),
            )
            .child(paint::TextElement(cx.entity()))
    }
}

//! A renderer for tests and services. Uses Taffy flex layout, deterministic
//! column metrics, a virtual clipboard and an explicitly advanced frame clock.
mod layout;
mod viewport;

use crate::{
    Clock, Error, Event, Frame, Node, Renderer, Result, Runtime,
    editing::{EditSession, Editor, Motion},
};
use std::{collections::HashMap, time::Duration};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Bounds {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

#[derive(Default)]
pub struct Headless {
    viewport: Option<(f32, f32)>,
    frame: Option<Frame>,
    layout: layout::Layout,
    clocks: HashMap<String, Clock>,
    offsets: HashMap<String, f32>,
    editors: HashMap<String, EditSession>,
    focus: Option<String>,
    clipboard: String,
}

impl Renderer for Headless {
    type Output = ();
    fn present(&mut self, frame: &Frame) {
        if self.frame.as_ref().is_none_or(|p| p.scope != frame.scope) {
            self.editors.clear();
            self.clocks.clear();
            self.offsets.clear();
            self.focus = None;
            self.layout = layout::Layout::default();
        }
        let (width, height) = self.viewport.unwrap_or((frame.width, frame.height));
        self.layout.apply(&frame.root, width, height);
        let mut previous = std::mem::take(&mut self.editors);
        let mut clocks = std::mem::take(&mut self.clocks);
        let mut autofocus = None;
        let mut keep_focus = false;
        frame.root.walk(&mut |node| {
            if node.focusable() {
                if self.focus.as_deref() == Some(&node.id) {
                    keep_focus = true;
                }
                if node.autofocus && autofocus.is_none() {
                    autofocus = Some(node.id.clone());
                }
                if node.kind == "Input" {
                    let mut editor = previous
                        .remove(&node.id)
                        .unwrap_or_else(|| EditSession::new(node));
                    if editor.reconcile(node) && node.autofocus {
                        self.focus = Some(node.id.clone());
                        keep_focus = true;
                    }
                    self.editors.insert(node.id.clone(), editor);
                }
            }
            if let Some(animation) = &node.animation {
                let mut clock = clocks.remove(&node.id).unwrap_or_default();
                clock.advance(animation, 0.);
                self.clocks.insert(node.id.clone(), clock);
            }
        });
        if !keep_focus {
            self.focus = autofocus;
        }
        self.frame = Some(frame.clone());
        self.clamp_viewports();
    }
}

impl Headless {
    fn synchronize(&mut self, rt: &Runtime) {
        if self.frame.as_ref().is_none_or(|old| {
            old.scope != rt.frame().scope || !std::rc::Rc::ptr_eq(&old.root, &rt.frame().root)
        }) {
            rt.render(self);
        }
    }
    pub fn resize(&mut self, width: f32, height: f32) -> Result<()> {
        if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
            return Err(Error::new("invalid viewport"));
        }
        self.viewport = Some((width, height));
        if let Some(frame) = &self.frame {
            self.layout.apply(&frame.root, width, height);
            self.clamp_viewports();
        }
        Ok(())
    }
    pub fn measurements(&self) -> usize {
        self.layout.measurements
    }
    pub fn animation(&self, id: &str) -> Option<f32> {
        let a = self.frame.as_ref()?.find(id)?.animation.as_ref()?;
        Some(self.clocks.get(id)?.value(a))
    }
    pub fn tick(&mut self, delta: Duration) -> bool {
        let mut active = false;
        if let Some(frame) = &self.frame {
            frame.root.walk(&mut |node| {
                if let Some(a) = &node.animation {
                    active |= self
                        .clocks
                        .get_mut(&node.id)
                        .unwrap()
                        .advance(a, delta.as_secs_f32());
                }
            });
        }
        active
    }
    pub fn focused(&self) -> Option<&str> {
        self.focus.as_deref()
    }
    pub fn focus(&mut self, id: &str) -> Result<()> {
        if !self
            .frame
            .as_ref()
            .and_then(|f| f.find(id))
            .is_some_and(Node::focusable)
        {
            return Err(Error::new("control is not focusable"));
        }
        if let Some(old) = self.focus.replace(id.into())
            && old != id
            && let Some(editor) = self.editors.get_mut(&old)
        {
            editor.cancel_composition();
        }
        Ok(())
    }
    pub fn editor(&self, id: &str) -> Option<&Editor> {
        self.editors.get(id).map(|e| &**e)
    }
    pub fn clipboard(&self) -> &str {
        &self.clipboard
    }
    pub fn set_clipboard(&mut self, text: impl Into<String>) {
        self.clipboard = text.into();
    }
    pub fn edit(
        &mut self,
        rt: &mut Runtime,
        change: impl FnOnce(&mut Editor) -> bool,
    ) -> Result<()> {
        self.synchronize(rt);
        let id = self
            .focus
            .clone()
            .ok_or_else(|| Error::new("no focused editor"))?;
        let editor = self
            .editors
            .get_mut(&id)
            .ok_or_else(|| Error::new("focus is not an editor"))?;
        if change(editor) {
            let result = rt.dispatch(&id, Event::Text(editor.text().to_owned()));
            rt.render(self);
            result?;
        }
        Ok(())
    }
    pub fn click(&mut self, rt: &mut Runtime, x: f32, y: f32) -> Result<bool> {
        self.synchronize(rt);
        let Some(id) = self.hit(x, y) else {
            return Ok(false);
        };
        self.focus(&id)?;
        let b = self.bounds(&id).unwrap();
        let node = rt.frame().find(&id).unwrap();
        let offset = node.style.padding + node.style.border;
        let event = if node.is_button() {
            Event::Press
        } else if node.kind == "Slider" {
            let progress = ((x - b.x - offset) / (b.width - 2. * offset).max(1.)).clamp(0., 1.);
            Event::Value(node.min + (node.max - node.min) * progress)
        } else if let Some(grid) = &node.grid {
            let y = y - b.y - offset - grid.header_height;
            if y < 0. || y >= b.height - 2. * offset - grid.header_height {
                return Ok(false);
            }
            let index = ((y + self.scroll_offset(&id)) / grid.row_height) as usize;
            let Some(row) = grid.source.get(index) else {
                return Ok(false);
            };
            Event::Row {
                index,
                key: row.key,
            }
        } else {
            return Ok(true);
        };
        rt.dispatch(&id, event)?;
        rt.render(self);
        Ok(true)
    }
    pub fn key(&mut self, rt: &mut Runtime, chord: &str) -> Result<bool> {
        self.synchronize(rt);
        if self
            .focused()
            .and_then(|id| self.editor(id))
            .is_some_and(|e| e.marked().is_some())
            && chord != "escape"
        {
            // The input method owns candidate selection until it commits or cancels.
            return Ok(false);
        }
        if matches!(chord, "tab" | "shift+tab") {
            let order = rt.frame().focus_order();
            let n = order.len();
            if n == 0 {
                return Ok(false);
            }
            let pos = order
                .iter()
                .position(|k| Some(k.as_str()) == self.focused());
            let next = if chord == "tab" {
                pos.map_or(0, |i| (i + 1) % n)
            } else {
                pos.map_or(n - 1, |i| (i + n - 1) % n)
            };
            self.focus(&order[next])?;
            self.reveal(&order[next]);
            return Ok(true);
        }
        if rt.shortcut(chord)? {
            rt.render(self);
            return Ok(true);
        }
        let Some(id) = self.focus.clone() else {
            return Ok(false);
        };
        if let Some(event) = rt.frame().find(&id).and_then(|n| n.key_event(chord)) {
            let row = match &event {
                Event::Row { index, .. } => Some(*index),
                _ => None,
            };
            rt.dispatch(&id, event)?;
            rt.render(self);
            if let Some(index) = row {
                self.reveal_row(&id, index);
            }
            return Ok(true);
        }
        let Some(editor) = self.editors.get_mut(&id) else {
            return Ok(false);
        };
        match chord {
            "mod+c" | "mod+x" => {
                if !editor.selection().is_empty() {
                    self.clipboard = editor.selected_text().into();
                    if chord == "mod+x" {
                        self.edit(rt, |e| e.commit(None, ""))?;
                    }
                }
            }
            "mod+a" => editor.select_all(),
            "mod+z" => self.edit(rt, Editor::undo)?,
            "mod+shift+z" | "mod+y" => self.edit(rt, Editor::redo)?,
            "mod+v" => {
                let text = self.clipboard.clone();
                self.edit(rt, |e| e.commit(None, &text))?;
            }
            "escape" => editor.cancel_composition(),
            "mod+enter" => {
                rt.dispatch(&id, Event::Submit)?;
                rt.render(self);
            }
            "enter" if editor.multiline() => self.edit(rt, |e| e.commit(None, "\n"))?,
            "backspace" | "delete" => self.edit(rt, |e| e.delete(chord == "backspace"))?,
            _ => {
                let key = chord.strip_prefix("shift+").unwrap_or(chord);
                let motion = match key {
                    "left" => Motion::Left,
                    "right" => Motion::Right,
                    "up" => Motion::Up,
                    "down" => Motion::Down,
                    "home" => Motion::Home,
                    "end" => Motion::End,
                    _ => return Ok(false),
                };
                editor.move_cursor(motion, key != chord);
            }
        }
        Ok(true)
    }
}

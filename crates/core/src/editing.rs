//! Shared text model. Public offsets are UTF-8 bytes unless marked UTF-16.
//! A composing range is visible to an input method but never published to an app.
use std::{collections::VecDeque, ops::Range};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    WordLeft,
    WordRight,
    Up,
    Down,
    Home,
    End,
    Start,
    Finish,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct State {
    text: String,
    anchor: usize,
    cursor: usize,
}

#[derive(Clone)]
struct Composition {
    original: State,
    marked: Range<usize>,
}

#[derive(Clone)]
pub struct Editor {
    state: State,
    multiline: bool,
    composition: Option<Composition>,
    undo: VecDeque<State>,
    redo: Vec<State>,
    preferred_column: Option<usize>,
}

fn normalize(text: &str, multiline: bool) -> String {
    if multiline {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.replace(['\r', '\n'], " ")
    }
}

/// Clamp out-of-range OS offsets. A split surrogate maps to the end of its scalar.
fn utf8(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (index, c) in text.char_indices() {
        if units >= offset {
            return index;
        }
        units += c.len_utf16();
    }
    text.len()
}
fn ordered(a: usize, b: usize) -> Range<usize> {
    a.min(b)..a.max(b)
}

impl Editor {
    pub fn new(text: &str, multiline: bool) -> Self {
        let text = normalize(text, multiline);
        let end = text.len();
        Self {
            state: State {
                text,
                anchor: end,
                cursor: end,
            },
            multiline,
            composition: None,
            undo: VecDeque::new(),
            redo: Vec::new(),
            preferred_column: None,
        }
    }
    pub fn text(&self) -> &str {
        &self.state.text
    }
    /// Model value excluding any uncommitted input method composition.
    pub fn committed_text(&self) -> &str {
        self.composition
            .as_ref()
            .map_or(self.text(), |c| c.original.text.as_str())
    }
    pub fn cursor(&self) -> usize {
        self.state.cursor
    }
    pub fn multiline(&self) -> bool {
        self.multiline
    }
    pub fn selection(&self) -> Range<usize> {
        ordered(self.state.anchor, self.cursor())
    }
    pub fn reversed(&self) -> bool {
        self.state.anchor > self.cursor()
    }
    pub fn selected_text(&self) -> &str {
        &self.text()[self.selection()]
    }
    pub fn marked(&self) -> Option<Range<usize>> {
        self.composition.as_ref().map(|c| c.marked.clone())
    }
    pub fn to_utf16(&self, offset: usize) -> usize {
        self.text()[..self.text().floor_char_boundary(offset)]
            .encode_utf16()
            .count()
    }
    pub fn range_to_utf16(&self, range: Range<usize>) -> Range<usize> {
        self.to_utf16(range.start)..self.to_utf16(range.end)
    }
    pub fn from_utf16(&self, range: Range<usize>) -> Range<usize> {
        ordered(utf8(self.text(), range.start), utf8(self.text(), range.end))
    }

    /// A parent update carrying the last committed model must not cancel preedit.
    pub fn sync(&mut self, text: &str) {
        if self.committed_text() != text
            && (!text.contains('\r') || self.committed_text() != normalize(text, self.multiline))
        {
            *self = Self::new(text, self.multiline);
        }
    }

    fn boundary(&self, offset: usize) -> usize {
        if offset >= self.text().len() {
            return self.text().len();
        }
        self.text()
            .grapheme_indices(true)
            .map(|(i, _)| i)
            .take_while(|&i| i <= offset)
            .last()
            .unwrap_or(0)
    }
    pub fn select(&mut self, anchor: usize, cursor: usize) {
        self.state.anchor = self.boundary(anchor);
        self.state.cursor = self.boundary(cursor);
        self.preferred_column = None;
    }
    pub fn select_all(&mut self) {
        self.select(0, self.text().len());
    }
    pub fn place(&mut self, cursor: usize, extend: bool) {
        self.select(if extend { self.state.anchor } else { cursor }, cursor);
    }
    pub fn select_word(&mut self, at: usize) {
        if let Some((start, s)) = self
            .text()
            .split_word_bound_indices()
            .find(|(i, s)| *i + s.len() > at)
        {
            self.select(start, start + s.len());
        } else {
            self.place(at, false)
        }
    }
    pub fn line(&self, at: usize) -> Range<usize> {
        let i = self.text().floor_char_boundary(at);
        let start = self.text()[..i].rfind('\n').map_or(0, |p| p + 1);
        let end = self.text()[i..]
            .find('\n')
            .map_or(self.text().len(), |p| i + p);
        start..end
    }
    pub fn move_cursor(&mut self, motion: Motion, extend: bool) {
        if self.composition.is_some() {
            return;
        }
        let i = self.cursor();
        let range = self.selection();
        let line = self.line(i);
        let mut preferred = None;
        let next = match motion {
            Motion::Left if !extend && !range.is_empty() => range.start,
            Motion::Right if !extend && !range.is_empty() => range.end,
            Motion::Left => self.text()[..i]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(p, _)| p),
            Motion::Right => self.text()[i..]
                .graphemes(true)
                .next()
                .map_or(i, |c| i + c.len()),
            Motion::WordLeft => self.text()[..i]
                .unicode_word_indices()
                .next_back()
                .map_or(0, |(p, _)| p),
            Motion::WordRight => self.text()[i..]
                .unicode_word_indices()
                .next()
                .map_or(self.text().len(), |(p, w)| i + p + w.len()),
            Motion::Start => 0,
            Motion::Finish => self.text().len(),
            Motion::Home => line.start,
            Motion::End => line.end,
            Motion::Up | Motion::Down => {
                let column = self
                    .preferred_column
                    .unwrap_or_else(|| self.text()[line.start..i].graphemes(true).count());
                preferred = Some(column);
                if motion == Motion::Up && line.start == 0 {
                    0
                } else if motion == Motion::Down && line.end == self.text().len() {
                    self.text().len()
                } else {
                    let next = self.line(if motion == Motion::Up {
                        line.start - 1
                    } else {
                        line.end + 1
                    });
                    self.text()[next.clone()]
                        .grapheme_indices(true)
                        .nth(column)
                        .map_or(next.end, |(p, _)| next.start + p)
                }
            }
        };
        self.place(next, extend);
        self.preferred_column = preferred;
    }

    fn remember(&mut self, previous: State) -> bool {
        if previous.text == self.state.text {
            return false;
        }
        self.redo.clear();
        self.undo.push_back(previous);
        let mut bytes = self.undo.iter().map(|s| s.text.len()).sum::<usize>();
        while self.undo.len() > 64 || bytes > 4 * 1024 * 1024 {
            bytes -= self.undo.pop_front().expect("nonempty history").text.len();
        }
        true
    }
    fn replace_range(&mut self, target: Option<Range<usize>>, text: &str) -> Range<usize> {
        let range = target
            .map(|r| self.from_utf16(r))
            .or_else(|| self.marked())
            .unwrap_or_else(|| self.selection());
        let text = normalize(text, self.multiline);
        self.state.text.replace_range(range.clone(), &text);
        self.state.cursor = range.start + text.len();
        self.state.anchor = self.state.cursor;
        self.preferred_column = None;
        range.start..self.cursor()
    }

    /// The selected UTF-16 range is relative to the newly inserted text.
    pub fn compose(
        &mut self,
        target_utf16: Option<Range<usize>>,
        text: &str,
        selected_utf16: Option<Range<usize>>,
    ) {
        if text.is_empty() {
            self.cancel_composition();
            return;
        }
        let original = self
            .composition
            .as_ref()
            .map_or(&self.state, |c| &c.original)
            .clone();
        let marked = self.replace_range(target_utf16, text);
        if let Some(range) = selected_utf16 {
            let text = &self.state.text[marked.clone()];
            self.state.anchor = marked.start + utf8(text, range.start);
            self.state.cursor = marked.start + utf8(text, range.end);
        }
        self.composition = Some(Composition { original, marked });
    }
    pub fn cancel_composition(&mut self) {
        if let Some(c) = self.composition.take() {
            self.state = c.original;
        }
    }
    pub fn unmark(&mut self) -> bool {
        self.composition
            .take()
            .is_some_and(|c| self.remember(c.original))
    }
    /// Returns true exactly when the committed value changed.
    pub fn commit(&mut self, target_utf16: Option<Range<usize>>, text: &str) -> bool {
        let previous = self
            .composition
            .as_ref()
            .map_or(&self.state, |c| &c.original)
            .clone();
        self.replace_range(target_utf16, text);
        self.composition = None;
        self.remember(previous)
    }
    pub fn delete(&mut self, backward: bool) -> bool {
        if self.composition.is_some() {
            return false;
        }
        if self.selection().is_empty() {
            self.move_cursor(
                if backward {
                    Motion::Left
                } else {
                    Motion::Right
                },
                true,
            );
        }
        self.commit(None, "")
    }
    pub fn undo(&mut self) -> bool {
        self.cancel_composition();
        let Some(previous) = self.undo.pop_back() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.state, previous));
        self.preferred_column = None;
        true
    }
    pub fn redo(&mut self) -> bool {
        self.cancel_composition();
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo
            .push_back(std::mem::replace(&mut self.state, next));
        self.preferred_column = None;
        true
    }
}
/// Window-local editing state for a controlled input. An explicit document key
/// retains independent selection and undo history for up to eight recent tabs.
/// A removed control drops the entire session, including inactive documents.
pub struct EditSession {
    key: Option<String>,
    current: Editor,
    inactive: VecDeque<(String, Editor)>,
}

impl EditSession {
    pub fn new(node: &crate::Node) -> Self {
        Self {
            key: node.document.clone(),
            current: Editor::new(&node.text, node.multiline),
            inactive: VecDeque::new(),
        }
    }

    pub fn document(&self) -> Option<&str> {
        self.key.as_deref()
    }

    /// Returns true when the active document identity changed.
    pub fn reconcile(&mut self, node: &crate::Node) -> bool {
        let switched = self.key != node.document;
        if switched {
            self.current.cancel_composition();
            let restored = node
                .document
                .as_ref()
                .and_then(|name| self.inactive.iter().position(|(id, _)| id == name))
                .and_then(|index| self.inactive.remove(index))
                .map(|(_, editor)| editor);
            let old = std::mem::replace(
                &mut self.current,
                restored.unwrap_or_else(|| Editor::new(&node.text, node.multiline)),
            );
            if let Some(key) = self.key.take() {
                self.inactive.push_front((key, old));
                self.inactive.truncate(7);
            }
            self.key = node.document.clone();
        }
        if self.current.multiline() != node.multiline {
            self.current = Editor::new(&node.text, node.multiline);
        } else {
            self.current.sync(&node.text);
        }
        switched
    }
}
impl std::ops::Deref for EditSession {
    type Target = Editor;
    fn deref(&self) -> &Editor {
        &self.current
    }
}
impl std::ops::DerefMut for EditSession {
    fn deref_mut(&mut self) -> &mut Editor {
        &mut self.current
    }
}

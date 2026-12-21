//! AccessKit text runs use selectable characters. The application uses UTF-8
//! byte offsets and the platform IME uses UTF-16. Keep those spaces distinct.
use super::{Action, NodeId, Role, input, physical};
use accesskit::{TextDirection, TextPosition, TextSelection};
use gpui::{Bounds, px, size};
use unicode_segmentation::UnicodeSegmentation;

struct Run {
    id: NodeId,
    start: usize,
    // Includes the exclusive end, including a hard newline if present.
    offsets: Vec<usize>,
    lengths: Vec<u8>,
    words: Vec<u8>,
}

pub(super) struct Document {
    key: Option<String>,
    text: String,
    runs: Vec<Run>,
}

impl Document {
    pub(super) fn capture(
        input: &input::TextInput,
        old: Option<Self>,
        next: &mut u64,
    ) -> Option<Self> {
        let text = input.editor.text();
        let old = old.filter(|d| d.key.as_deref() == input.editor.document());
        if old.as_ref().is_some_and(|d| d.text == text) {
            return old;
        }
        // For large buffers keep the native value and actions. Bound the
        // additional per-character data retained by the desktop adapter.
        if text.len() > 256 * 1024 {
            return None;
        }
        let mut runs = Vec::new();
        let mut start = 0;
        for (i, body) in text.split('\n').enumerate() {
            if i >= 2048 {
                return None;
            }
            let end = (start + body.len() + 1).min(text.len());
            let line = &text[start..end];
            let mut offsets = vec![0];
            let mut lengths = Vec::new();
            for (at, ch) in line.grapheme_indices(true) {
                lengths.push(u8::try_from(ch.len()).ok()?);
                offsets.push(at + ch.len());
            }
            let mut words = Vec::new();
            let mut at = 0;
            for part in line.split_word_bounds() {
                let mut n = part.graphemes(true).count();
                if part.chars().all(char::is_whitespace)
                    && let Some(prev) = words.last_mut()
                {
                    let extension = n.min(usize::from(u8::MAX - *prev));
                    *prev += extension as u8;
                    n -= extension;
                    at += extension;
                }
                while n > 0 {
                    let len = n.min(255);
                    words.push(len as u8);
                    n -= len;
                    at += len;
                }
            }
            if at != lengths.len() {
                return None;
            }
            let id = old.as_ref().and_then(|d| d.runs.get(i)).map_or_else(
                || {
                    *next += 1;
                    NodeId(*next)
                },
                |run| run.id,
            );
            runs.push(Run {
                id,
                start,
                offsets,
                lengths,
                words,
            });
            start = end;
        }
        Some(Self {
            key: input.editor.document().map(str::to_owned),
            text: text.to_owned(),
            runs,
        })
    }

    fn position(&self, byte: usize) -> TextPosition {
        let i = self.runs.partition_point(|r| r.start <= byte) - 1;
        let run = &self.runs[i];
        TextPosition {
            node: run.id,
            character_index: run.offsets.partition_point(|x| *x <= byte - run.start) - 1,
        }
    }

    fn byte(&self, p: TextPosition) -> Option<usize> {
        let run = self.runs.iter().find(|r| r.id == p.node)?;
        Some(run.start + run.offsets.get(p.character_index)?)
    }

    pub(super) fn selection(
        &self,
        input: &input::TextInput,
        selection: TextSelection,
    ) -> Option<(usize, usize)> {
        if input.editor.marked().is_some()
            || input.editor.document() != self.key.as_deref()
            || input.editor.text() != self.text
        {
            return None;
        }
        Some((self.byte(selection.anchor)?, self.byte(selection.focus)?))
    }

    pub(super) fn append(
        &self,
        input: &input::TextInput,
        parent: &mut accesskit::Node,
        nodes: &mut Vec<(NodeId, accesskit::Node)>,
        scale: f64,
    ) {
        let selection = input.editor.selection();
        let anchor = if input.editor.reversed() {
            selection.end
        } else {
            selection.start
        };
        parent.add_action(Action::SetTextSelection);
        parent.set_text_selection(TextSelection {
            anchor: self.position(anchor),
            focus: self.position(input.editor.cursor()),
        });
        if parent.value() != Some(&self.text) {
            parent.set_value(self.text.clone());
        }
        let mut visible = input.visible_lines().peekable();
        for run in &self.runs {
            let mut node = accesskit::Node::new(Role::TextRun);
            let end = run.start + run.offsets.last().unwrap();
            let line = &self.text[run.start..end];
            node.set_value(line);
            node.set_character_lengths(run.lengths.clone());
            node.set_word_lengths(run.words.clone());
            if visible
                .peek()
                .is_some_and(|(start, _, _, _)| *start == run.start)
            {
                let (_, shape, origin, height) = visible.next().unwrap();
                node.set_bounds(physical(
                    &Bounds::new(origin, size(shape.width.max(px(1.)), height)),
                    scale,
                ));
                if run.lengths.len() <= 4096 && !run.lengths.is_empty() {
                    let x: Vec<_> = run
                        .offsets
                        .iter()
                        .map(|&i| {
                            f32::from(shape.x_for_index(i.min(shape.text.len()))) * scale as f32
                        })
                        .collect();
                    if x.windows(2).all(|w| w[0] <= w[1]) {
                        node.set_text_direction(TextDirection::LeftToRight);
                        node.set_character_widths(
                            x.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>(),
                        );
                        node.set_character_positions(x[..run.lengths.len()].to_vec());
                    }
                }
            }
            parent.push_child(run.id);
            nodes.push((run.id, node));
        }
    }
}

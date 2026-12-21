//! Intrinsic measurement for cached content. Flex geometry belongs to GPUI.
use super::*;
use crate::label;
// If only part of a flex line changes, Taffy still needs its other items to
// determine wrapping and alignment. Re-submit their compiled styles and GPUI
// text measurements, without rebuilding controls, listeners or fixed subtrees.
// Neither rounded pixel sizes nor frame-local layout IDs are cached here.
pub(super) struct Measurement {
    style: gpui::Style,
    text: Option<label::Label>,
    children: Vec<Measurement>,
}

impl Measurement {
    pub(super) fn compile(node: &Node, cache: &label::Cache) -> Option<Self> {
        if node.moves() {
            return None;
        }
        let mut result = Self {
            style: node.flow_style(),
            text: None,
            children: Vec::new(),
        };
        if node.fixed() {
            return Some(result);
        }
        match node.kind.as_str() {
            "Text" => result.text = Some(cache.measure(&node.text)),
            "Div" | "Button" | "Tab" => {
                if node.kind != "Div" && !node.text.is_empty() {
                    result.text = Some(cache.measure(&node.text));
                }
                result.children = node
                    .children
                    .iter()
                    .map(|n| Self::compile(n, cache))
                    .collect::<Option<_>>()?;
            }
            // Widgets with their own native sizing keep the normal layout path.
            _ => return None,
        }
        Some(result)
    }

    // Only update text in an otherwise identical layout. If any child changes
    // constraints, the caller discards the whole plan and reruns native flex.
    pub(super) fn relabel(&mut self, old: &Node, new: &Node) -> bool {
        if !old.layout_style_eq(new) || new.moves() {
            return false;
        }
        if old.fixed() {
            return true;
        }
        if let Some(label) = &mut self.text {
            if new.kind != "Text" && new.text.is_empty() {
                return false;
            }
            if old.text != new.text {
                label.text = new.text.clone().into();
            }
        } else if new.kind != "Div" && !new.text.is_empty() {
            return false;
        }
        if self.children.len() != new.children.len() || self.children.len() != old.children.len() {
            return false;
        }
        self.children
            .iter_mut()
            .zip(old.children.iter().zip(&new.children))
            .all(|(plan, (old, new))| Rc::ptr_eq(old, new) || plan.relabel(old, new))
    }

    pub(super) fn unchanged(&self, node: &Node, window: &Window, stretched: bool) -> bool {
        // For a column with a definite width and the default stretch
        // alignment, child text cannot change the column's width. Still check
        // all observed wrapping widths; a line break always invalidates it.
        let s = &node.style;
        let definite = s.width.is_some() || (stretched && !s.absolute);
        if let Some(text) = &self.text
            && !text.unchanged(
                window,
                definite && node.kind == "Text" && !s.row && !s.center,
            )
        {
            return false;
        }
        let stretch = definite && node.kind == "Div" && !s.row && !s.center;
        self.children
            .iter()
            .zip(&node.children)
            .all(|(plan, node)| plan.unchanged(node, window, stretch))
    }

    pub(super) fn request(&self, window: &mut Window, cx: &mut App) -> LayoutId {
        let mut layouts =
            Vec::with_capacity(self.children.len() + usize::from(self.text.is_some()));
        if self.text.is_some() || !self.children.is_empty() {
            window.with_text_style(self.style.text_style().cloned(), |window| {
                if let Some(text) = &self.text {
                    layouts.push(text.request(window, cx));
                }
                for child in &self.children {
                    layouts.push(child.request(window, cx));
                }
            });
        }
        window.request_layout(self.style.clone(), layouts, cx)
    }
}

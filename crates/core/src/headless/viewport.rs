use super::{Bounds, Headless};
use crate::{Error, Node, Result, Row};

fn inset(node: &Node) -> f32 {
    node.style.padding + node.style.border
}

impl Headless {
    pub fn bounds(&self, id: &str) -> Option<Bounds> {
        fn shift(s: &Headless, node: &Node, id: &str) -> Option<f32> {
            let dy = node
                .animation
                .as_ref()
                .filter(|a| a.property == "translate_y")
                .map_or(0., |a| s.clocks[&node.id].value(a));
            if node.id == id {
                return Some(dy);
            }
            node.children
                .iter()
                .find_map(|n| shift(s, n, id))
                .map(|child| child + dy - s.scroll_offset(&node.id))
        }
        let mut b = *self.layout.bounds.get(id)?;
        if !self.clocks.is_empty() || !self.offsets.is_empty() {
            b.y += shift(self, &self.frame.as_ref()?.root, id)?;
        }
        Some(b)
    }

    pub(super) fn hit(&self, x: f32, y: f32) -> Option<String> {
        fn descend(s: &Headless, node: &Node, x: f32, y: f32) -> Option<String> {
            let bounds = s.bounds(&node.id)?;
            if (node.style.scroll || node.slot) && !bounds.contains(x, y) {
                return None;
            }
            node.children
                .iter()
                .rev()
                .find_map(|n| descend(s, n, x, y))
                .or_else(|| (node.focusable() && bounds.contains(x, y)).then(|| node.id.clone()))
        }
        let frame = self.frame.as_ref()?;
        let (width, height) = self.viewport.unwrap_or((frame.width, frame.height));
        if !(0. ..width).contains(&x) || !(0. ..height).contains(&y) {
            return None;
        }
        descend(self, &frame.root, x, y)
    }

    fn maximum(&self, id: &str) -> Option<f32> {
        let node = self.frame.as_ref()?.find(id)?;
        let b = self.layout.bounds.get(id)?;
        let bottom = if let Some(grid) = &node.grid {
            grid.source.len() as f32 * grid.row_height + grid.header_height + 2. * inset(node)
        } else if node.style.scroll {
            node.children
                .iter()
                .filter_map(|child| {
                    let c = self.layout.bounds.get(&child.id)?;
                    Some(c.y + c.height + child.style.margin - b.y + inset(node))
                })
                .fold(0., f32::max)
        } else {
            return None;
        };
        Some((bottom - b.height).max(0.))
    }

    pub(super) fn clamp_viewports(&mut self) {
        for (id, offset) in std::mem::take(&mut self.offsets) {
            if let Some(max) = self.maximum(&id).filter(|n| *n > 0.) {
                self.offsets.insert(id, offset.min(max));
            }
        }
    }

    pub fn scroll_offset(&self, id: &str) -> f32 {
        self.offsets.get(id).copied().unwrap_or_default()
    }

    /// Vertical offset in logical pixels. Clamped on resize and data changes.
    pub fn scroll_to(&mut self, id: &str, offset: f32) -> Result<f32> {
        if !offset.is_finite() {
            return Err(Error::new("invalid scroll offset"));
        }
        let max = self
            .maximum(id)
            .ok_or_else(|| Error::new("not a scrollable view"))?;
        let y = offset.clamp(0., max);
        if y == 0. {
            self.offsets.remove(id);
        } else {
            self.offsets.insert(id.to_owned(), y);
        }
        Ok(y)
    }

    pub(super) fn reveal_row(&mut self, id: &str, index: usize) {
        if let Some(grid) = self
            .frame
            .as_ref()
            .and_then(|f| f.find(id))
            .and_then(|n| n.grid.as_ref())
        {
            let _ = self.scroll_to(id, grid.row_height * index as f32);
        }
    }

    pub(super) fn reveal(&mut self, id: &str) {
        fn path(n: &Node, id: &str, out: &mut Vec<String>) -> bool {
            if n.id == id {
                return true;
            }
            if n.children.iter().any(|c| path(c, id, out)) {
                if n.style.scroll {
                    out.push(n.id.clone());
                }
                return true;
            }
            false
        }
        let mut parents = Vec::new();
        let Some(frame) = &self.frame else { return };
        path(&frame.root, id, &mut parents);
        for parent in parents {
            let (Some(view), Some(target)) = (self.bounds(&parent), self.bounds(id)) else {
                continue;
            };
            let dy = if target.y < view.y {
                target.y - view.y
            } else {
                (target.y + target.height - view.y - view.height).max(0.)
            };
            let _ = self.scroll_to(&parent, self.scroll_offset(&parent) + dy);
        }
    }

    /// Fetch a window starting exactly at the given zero-based row, without
    /// moving the scroller. Use rows_in_view for a partially scrolled viewport.
    pub fn visible_rows(&self, id: &str, first: usize) -> Result<Vec<Row>> {
        self.rows_at(id, first, 0.)
    }

    pub fn rows_in_view(&self, id: &str) -> Result<Vec<Row>> {
        let grid = self
            .frame
            .as_ref()
            .and_then(|f| f.find(id))
            .and_then(|n| n.grid.as_ref())
            .ok_or_else(|| Error::new("not a list"))?;
        let offset = self.scroll_offset(id);
        self.rows_at(
            id,
            (offset / grid.row_height) as usize,
            offset % grid.row_height,
        )
    }

    fn rows_at(&self, id: &str, first: usize, partial: f32) -> Result<Vec<Row>> {
        let node = self
            .frame
            .as_ref()
            .and_then(|f| f.find(id))
            .ok_or_else(|| Error::new("unknown list"))?;
        let grid = node.grid.as_ref().ok_or_else(|| Error::new("not a list"))?;
        let h = self.bounds(id).unwrap().height - 2. * inset(node) - grid.header_height;
        let count = if h > 0. {
            ((h + partial) / grid.row_height).ceil() as usize
        } else {
            0
        };
        Ok((first..first.saturating_add(count).min(grid.source.len()))
            .filter_map(|i| grid.source.get(i))
            .collect())
    }
}

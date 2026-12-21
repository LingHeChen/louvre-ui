use super::Bounds;
use crate::Node;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};
use taffy::prelude::*;
use unicode_width::UnicodeWidthStr;

fn style(node: &Node) -> Style {
    let s = &node.style;
    let mut style = Style {
        flex_direction: if s.row {
            FlexDirection::Row
        } else {
            FlexDirection::Column
        },
        flex_wrap: if s.wrap {
            FlexWrap::Wrap
        } else {
            FlexWrap::NoWrap
        },
        flex_grow: if s.grow { 1. } else { 0. },
        flex_shrink: if s.grow { 1. } else { 0. },
        align_items: if s.center || node.is_button() {
            Some(AlignItems::Center)
        } else {
            None
        },
        justify_content: if s.justify_center || node.is_button() {
            Some(JustifyContent::Center)
        } else if s.between {
            Some(JustifyContent::SpaceBetween)
        } else if s.end {
            Some(JustifyContent::End)
        } else {
            None
        },
        margin: length(s.margin),
        gap: length(s.gap),
        padding: length(s.padding),
        border: length(s.border),
        size: Size {
            width: s.width.map_or_else(
                || {
                    if s.auto_width || node.kind == "Text" {
                        auto()
                    } else {
                        percent(1.0_f32)
                    }
                },
                length,
            ),
            height: s.height.map_or_else(auto, length),
        },
        ..Style::default()
    };
    if s.grow {
        style.min_size = length(0.0_f32);
        style.flex_basis = length(0.0_f32);
    }
    if s.absolute {
        style.position = Position::Absolute;
        style.inset.left = length(s.left);
        style.inset.top = length(s.top);
    }
    style
}

struct Mounted {
    node: Rc<Node>,
    id: NodeId,
    children: Vec<NodeId>,
}

pub(super) struct Layout {
    tree: TaffyTree<(String, f32)>,
    mounted: HashMap<String, Mounted>,
    viewport: Option<NodeId>,
    pub bounds: HashMap<String, Bounds>,
    pub measurements: usize,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            tree: TaffyTree::new(),
            mounted: HashMap::new(),
            viewport: None,
            bounds: HashMap::new(),
            measurements: 0,
        }
    }
}

impl Layout {
    fn sync(&mut self, node: &Rc<Node>) -> NodeId {
        if let Some(m) = self.mounted.get(&node.id)
            && Rc::ptr_eq(node, &m.node)
        {
            return m.id;
        }
        let children: Vec<_> = if node.kind == "Canvas" {
            Vec::new()
        } else {
            node.children.iter().map(|n| self.sync(n)).collect()
        };
        let layout = style(node);
        let text = if node.kind == "Text" || node.is_button() {
            Some((node.text.clone(), node.style.font))
        } else {
            None
        };
        let id = if let Some(m) = self.mounted.get(&node.id) {
            if self.tree.style(m.id).unwrap() != &layout {
                self.tree.set_style(m.id, layout).unwrap();
            }
            if m.children != children {
                self.tree.set_children(m.id, &children).unwrap();
            }
            if self.tree.get_node_context(m.id) != text.as_ref() {
                self.tree.set_node_context(m.id, text).unwrap();
            }
            m.id
        } else {
            let id = self.tree.new_with_children(layout, &children).unwrap();
            if text.is_some() {
                self.tree.set_node_context(id, text).unwrap();
            }
            id
        };
        self.mounted.insert(
            node.id.clone(),
            Mounted {
                node: node.clone(),
                id,
                children,
            },
        );
        id
    }
    pub fn apply(&mut self, root: &Rc<Node>, width: f32, height: f32) {
        let mut live = HashSet::new();
        root.walk(&mut |n| {
            live.insert(n.id.as_str());
        });
        self.mounted.retain(|name, m| {
            if !live.contains(name.as_str()) {
                self.tree.remove(m.id).unwrap();
                false
            } else {
                true
            }
        });
        let id = self.sync(root);
        let style = Style {
            flex_direction: FlexDirection::Column,
            size: Size {
                width: length(width),
                height: length(height),
            },
            ..Style::default()
        };
        let viewport = if let Some(v) = self.viewport {
            if self.tree.style(v).unwrap() != &style {
                self.tree.set_style(v, style).unwrap();
            }
            if self.tree.children(v).unwrap() != [id] {
                self.tree.set_children(v, &[id]).unwrap();
            }
            v
        } else {
            let v = self.tree.new_with_children(style, &[id]).unwrap();
            self.viewport = Some(v);
            v
        };
        // The headless backend uses deterministic Unicode column widths.
        // Native glyph metrics remain the desktop renderer's responsibility.
        self.measurements = 0;
        self.tree
            .compute_layout_with_measure(viewport, Size::MAX_CONTENT, |known, space, _, ctx, _| {
                let Some((text, font)) = ctx else {
                    return Size::ZERO;
                };
                self.measurements += 1;
                let natural =
                    text.lines().map(|s| s.width()).max().unwrap_or_default() as f32 * *font * 0.55;
                let limit = match space.width {
                    AvailableSpace::Definite(w) => w,
                    _ => natural,
                };
                let width = known.width.unwrap_or(natural.min(limit));
                let lines = text
                    .split('\n')
                    .map(|s| {
                        (s.width() as f32 * *font * 0.55 / width.max(1.))
                            .ceil()
                            .max(1.)
                    })
                    .sum::<f32>();
                Size {
                    width,
                    height: known.height.unwrap_or(*font * 1.5 * lines),
                }
            })
            .unwrap();
        self.bounds.clear();
        self.collect(root, 0., 0.);
    }
    fn collect(&mut self, node: &Node, x: f32, y: f32) {
        let item = self.tree.layout(self.mounted[&node.id].id).unwrap();
        let x = x + item.location.x;
        let y = y + item.location.y;
        self.bounds.insert(
            node.id.clone(),
            Bounds {
                x,
                y,
                width: item.size.width,
                height: item.size.height,
            },
        );
        if node.kind != "Canvas" {
            for child in &node.children {
                self.collect(child, x, y);
            }
        }
    }
}

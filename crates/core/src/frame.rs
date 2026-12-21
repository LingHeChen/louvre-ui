use crate::{Animation, Grid};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Shadow {
    pub color: u32,
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
}

#[derive(Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct Style {
    pub grow: bool,
    pub wrap: bool,
    pub end: bool,
    pub border_color: Option<u32>,
    pub focus_color: u32,
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub background: Option<u32>,
    pub foreground: Option<u32>,
    pub padding: f32,
    pub margin: f32,
    pub gap: f32,
    pub radius: f32,
    pub font: f32,
    pub border: f32,
    pub opacity: f32,
    pub row: bool,
    pub center: bool,
    pub justify_center: bool,
    pub auto_width: bool,
    pub weight: f32,
    pub gradient: Option<(f32, u32, u32)>,
    pub hover_color: Option<u32>,
    pub active_color: Option<u32>,
    pub between: bool,
    pub scroll: bool,
    pub absolute: bool,
    pub left: f32,
    pub top: f32,
    pub shadows: Vec<Shadow>,
}
#[derive(Clone, PartialEq)]
#[non_exhaustive]
pub struct Node {
    pub kind: String,
    pub id: String,
    /// Project-relative creation site when Bundle::with_debug is enabled.
    pub location: Option<String>,
    pub component_keys: Vec<String>,
    // A Canvas owns its shapes. Only UI children form view boundaries.
    pub has_slots: bool,
    /// An empty host-provided mount point for isolated modules.
    pub slot: bool,
    pub(crate) contains_slot: bool,
    pub style: Style,
    pub label: String,
    pub placeholder: String,
    pub checked: bool,
    pub document: Option<String>,
    pub multiline: bool,
    pub autofocus: bool,
    pub shortcut: Option<String>,
    pub text: String,
    pub src: String,
    pub value: f32,
    pub min: f32,
    pub max: f32,
    pub disabled: bool,
    pub grid: Option<Rc<Grid>>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub stroke: f32,
    pub paint: u32,
    pub alpha: f32,
    pub points: Vec<(f32, f32)>,
    pub closed: bool,
    pub animation: Option<Animation>,
    pub children: Vec<Rc<Node>>,
}
impl Node {
    /// Origin of a projected node, or None for a host node.
    pub fn module_name(&self) -> Option<&str> {
        self.id
            .strip_prefix("@module/")?
            .split_once('/')
            .map(|(name, _)| name)
    }

    /// The source-level id, without any mount or page generation.
    pub fn local_id(&self) -> &str {
        self.id
            .strip_prefix("@module/")
            .and_then(|id| id.splitn(4, '/').nth(3))
            .unwrap_or(&self.id)
    }

    pub(crate) fn has_slot(&self, id: &str) -> bool {
        self.contains_slot
            && ((self.slot && self.id == id)
                || self.children.iter().any(|child| child.has_slot(id)))
    }

    pub fn find(&self, id: &str) -> Option<&Self> {
        if self.id == id {
            Some(self)
        } else {
            self.children.iter().find_map(|child| child.find(id))
        }
    }
}
impl Node {
    /// Preorder iteration without entering virtual row data.
    pub fn walk<'a>(&'a self, visit: &mut impl FnMut(&'a Node)) {
        visit(self);
        for node in &self.children {
            node.walk(visit);
        }
    }

    pub fn is_button(&self) -> bool {
        matches!(self.kind.as_str(), "Button" | "Checkbox" | "Toggle" | "Tab")
    }

    pub fn focusable(&self) -> bool {
        !self.disabled
            && (self.is_button()
                || self.kind == "Input"
                || self.kind == "Slider"
                || self.grid.is_some())
    }
}

/// Both adapters use the same tagged events. No VM or platform value crosses this boundary.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Event {
    Press,
    Text(String),
    Submit,
    Value(f32),
    /// Both fields must refer to the same row in the current source.
    Row {
        index: usize,
        key: String,
    },
}

#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct Stats {
    pub nodes: usize,
    pub reused: usize,
    pub rendered_components: usize,
    pub passes: usize,
}

#[derive(Clone)]
#[non_exhaustive]
pub struct Frame {
    pub root: Rc<Node>,
    pub title: String,
    pub width: f32,
    pub height: f32,
    pub route: Option<String>,
    /// Changes when a route is replaced or a fresh VM takes over.
    pub scope: u64,
    pub revision: u64,
    pub stats: Stats,
}

impl Frame {
    pub fn find(&self, id: &str) -> Option<&Node> {
        self.root.find(id)
    }

    pub fn focus_order(&self) -> Vec<String> {
        let mut ids = Vec::new();
        self.root.walk(&mut |node| {
            if node.focusable() {
                ids.push(node.id.clone())
            }
        });
        ids
    }

    pub fn shortcut(&self, chord: &str) -> Option<&str> {
        fn find<'a>(node: &'a Node, chord: &str) -> Option<&'a str> {
            if !node.disabled && node.shortcut.as_deref() == Some(chord) {
                Some(&node.id)
            } else {
                node.children.iter().find_map(|n| find(n, chord))
            }
        }
        find(&self.root, chord)
    }
}

/// Backends may retain Rc subtrees and skip work on pointer equality within a
/// scope. Event handlers always belong to the latest committed runtime.
pub trait Renderer {
    type Output;
    fn present(&mut self, frame: &Frame) -> Self::Output;
}

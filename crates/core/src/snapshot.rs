//! One anchored generation in preorder. Only SDK-resolved immutable nodes
//! qualify for sharing. A failed transaction drops its candidate generation.
use crate::{Animation, Grid, Node, Shadow, Style};
use mlua::{Function, Table};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

pub(crate) fn number(t: &Table, key: &str, default: f32) -> mlua::Result<f32> {
    let n = t.get::<Option<f32>>(key)?.unwrap_or(default);
    if !n.is_finite() {
        return Err(mlua::Error::runtime(format!("non-finite {key}")));
    }
    Ok(n)
}
fn color(t: &Table, key: &str) -> mlua::Result<Option<u32>> {
    let value = t.get::<Option<String>>(key)?;
    value
        .map(|v| {
            let hex = v.strip_prefix('#').unwrap_or(&v);
            if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
                return Err(mlua::Error::runtime(format!(
                    "expected #RRGGBB for {key}, got {v}"
                )));
            }
            u32::from_str_radix(hex, 16).map_err(mlua::Error::external)
        })
        .transpose()
}
impl Style {
    fn parse(t: Table) -> mlua::Result<Self> {
        let mut shadows = Vec::new();
        if let Some(list) = t.get::<Option<Table>>("box_shadow")? {
            for v in list.sequence_values::<Table>() {
                let v = v?;
                shadows.push(Shadow {
                    color: color(&v, "color")?.unwrap_or(0),
                    x: number(&v, "x", 0.)?,
                    y: number(&v, "y", 0.)?,
                    blur: number(&v, "blur", 0.)?,
                    spread: number(&v, "spread", 0.)?,
                });
            }
        }
        let gradient = t
            .get::<Option<Table>>("gradient")?
            .map(|g| -> mlua::Result<_> {
                Ok((
                    number(&g, "angle", 135.)?,
                    color(&g, "from")?
                        .ok_or_else(|| mlua::Error::runtime("gradient.from required"))?,
                    color(&g, "to")?.ok_or_else(|| mlua::Error::runtime("gradient.to required"))?,
                ))
            })
            .transpose()?;
        let s = Self {
            grow: t.get::<Option<bool>>("grow")?.unwrap_or(false),
            wrap: t.get::<Option<bool>>("wrap")?.unwrap_or(false),
            end: t.get::<Option<String>>("justify_content")?.as_deref() == Some("end"),
            border_color: color(&t, "border_color")?,
            focus_color: color(&t, "focus_color")?.unwrap_or(0x3767ec),
            justify_center: t.get::<Option<String>>("justify_content")?.as_deref()
                == Some("center"),
            auto_width: t.get::<Option<bool>>("auto_width")?.unwrap_or(false),
            weight: number(&t, "font_weight", 400.)?,
            gradient,
            hover_color: color(&t, "hover_background")?,
            active_color: color(&t, "active_background")?,
            width: t.get("width")?,
            height: t.get("height")?,
            background: color(&t, "background")?,
            foreground: color(&t, "color")?,
            padding: number(&t, "padding", 0.)?,
            margin: number(&t, "margin", 0.)?,
            gap: number(&t, "gap", 0.)?,
            radius: number(&t, "border_radius", 0.)?,
            font: number(&t, "font_size", 16.)?,
            border: number(&t, "border_width", 0.)?,
            opacity: number(&t, "opacity", 1.)?,
            row: t.get::<Option<String>>("flex_direction")?.as_deref() == Some("row"),
            center: t.get::<Option<String>>("align_items")?.as_deref() == Some("center"),
            between: t.get::<Option<String>>("justify_content")?.as_deref()
                == Some("space-between"),
            scroll: t.get::<Option<String>>("overflow")?.as_deref() == Some("scroll"),
            absolute: t.get::<Option<String>>("position")?.as_deref() == Some("absolute"),
            left: number(&t, "left", 0.)?,
            top: number(&t, "top", 0.)?,
            shadows,
        };
        if s.width.is_some_and(|x| !x.is_finite() || x < 0.)
            || s.height.is_some_and(|x| !x.is_finite() || x < 0.)
            || !(0. ..=1000.).contains(&s.gap)
            || !(0. ..=1.).contains(&s.opacity)
            || s.padding < 0.
            || s.radius < 0.
            || s.border < 0.
            || !(1. ..=1000.).contains(&s.font)
            || !(1. ..=1000.).contains(&s.weight)
            || s.shadows.iter().any(|s| s.blur < 0.)
        {
            return Err(mlua::Error::runtime(
                "invalid style dimensions, gap or opacity",
            ));
        }
        Ok(s)
    }
}
#[derive(Clone)]
struct CachedSnapshotNode {
    // Keeping the Lua table alive prevents its address being reused by the VM.
    _table: Table,
    node: Rc<Node>,
    size: usize,
    depth: usize,
    movable: bool,
}
type Entry = Option<Rc<CachedSnapshotNode>>;

#[derive(Default, Clone)]
pub(crate) struct SnapshotCache {
    // Staging a transaction is O(1) even when every node is reusable.
    nodes: Rc<Vec<Entry>>,
    pub(crate) reused: usize,
}
impl SnapshotCache {
    pub(crate) fn len(&self) -> usize {
        self.nodes.len()
    }
}
struct SnapshotParser<'a> {
    namespace: &'a str,
    restricted: bool,
    annotated: bool,
    cache: &'a [Entry],
    pending: Vec<Entry>,
    cacheable: Option<Function>,
    reused: usize,
    ids_changed: bool,
    shortcuts_changed: bool,
    positions: Option<HashMap<usize, usize>>,
}
impl SnapshotParser<'_> {
    fn previous(&mut self, t: &Table, start: usize) -> mlua::Result<Option<usize>> {
        let old = self.cache.get(start).and_then(Option::as_ref);
        if old.is_some_and(|entry| entry._table.to_pointer() == t.to_pointer()) {
            return Ok(Some(start));
        }
        // Most updates preserve the order. Build the address index only when a
        // named subtree could actually have moved. All addresses are anchored by
        // the previous generation of Lua handles, never by bare pointers alone.
        if self.cache.is_empty() || start == 0 {
            return Ok(None);
        }
        let Some(id) = t.get::<Option<mlua::LuaString>>("id")? else {
            return Ok(None);
        };
        if old.is_some_and(|entry| {
            entry
                .node
                .id
                .strip_prefix(self.namespace)
                .is_some_and(|s| s.as_bytes() == &*id.as_bytes())
        }) {
            return Ok(None);
        }
        let positions = self.positions.get_or_insert_with(|| {
            self.cache
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| {
                    let entry = entry.as_ref()?;
                    entry
                        .movable
                        .then(|| (entry._table.to_pointer() as usize, i))
                })
                .collect()
        });
        Ok(positions.get(&(t.to_pointer() as usize)).copied())
    }
}
fn parse(
    t: Table,
    depth: usize,
    parser: &mut SnapshotParser<'_>,
) -> mlua::Result<(Rc<Node>, usize, bool)> {
    let location = t.raw_get::<Option<String>>("__location")?;
    parse_node(t, depth, parser).map_err(|err| match location {
        Some(site) if !parser.annotated => {
            parser.annotated = true;
            mlua::Error::runtime(format!("{site}: {err}"))
        }
        _ => err,
    })
}

fn parse_node(
    t: Table,
    depth: usize,
    parser: &mut SnapshotParser<'_>,
) -> mlua::Result<(Rc<Node>, usize, bool)> {
    let start = parser.pending.len();
    if let Some(offset) = parser.previous(&t, start)? {
        let entry = parser.cache[offset]
            .as_ref()
            .expect("previous immutable node");
        if depth + entry.depth > 48 || start + entry.size > 5000 {
            return Err(mlua::Error::runtime("UI budget exceeded"));
        }
        parser.ids_changed |= start != offset;
        parser.shortcuts_changed |= start != offset;
        parser
            .pending
            .extend_from_slice(&parser.cache[offset..offset + entry.size]);
        parser.reused += entry.size;
        return Ok((entry.node.clone(), entry.depth, entry.movable));
    }
    parser.pending.push(None);
    if depth > 48 || start >= 5000 {
        return Err(mlua::Error::runtime("UI budget exceeded"));
    }
    let kind: String = t.get("kind")?;
    if ![
        "Div",
        "Text",
        "Image",
        "Button",
        "Toggle",
        "Table",
        "Input",
        "Slider",
        "Canvas",
        "Group",
        "Circle",
        "Rect",
        "Path",
        "Progress",
        "VirtualList",
        "Checkbox",
        "Tab",
    ]
    .contains(&kind.as_str())
    {
        return Err(mlua::Error::runtime(format!(
            "unknown element kind: {kind}"
        )));
    }
    let explicit = t.get::<Option<String>>("id")?;
    let slot = t.raw_get::<Option<bool>>("__slot")?.unwrap_or(false);
    if slot
        && (kind != "Div" || explicit.is_none() || t.raw_len() != 0 || !parser.namespace.is_empty())
    {
        return Err(mlua::Error::runtime(
            "Slot requires an explicit id and no children in the host",
        ));
    }
    let mut movable = explicit.is_some();
    let id = explicit.unwrap_or_else(|| format!("node-{}", start + 1));
    if id.starts_with("@module/") {
        return Err(mlua::Error::runtime("reserved @module/ identifier"));
    }
    let id = if parser.namespace.is_empty() {
        id
    } else {
        format!("{}{id}", parser.namespace)
    };
    parser.ids_changed |= parser
        .cache
        .get(start)
        .and_then(Option::as_ref)
        .is_none_or(|entry| entry.node.id != id);
    let style = Style::parse(t.get::<Option<Table>>("style")?.unwrap_or(t.clone()))?;
    let mut points = Vec::new();
    if let Some(p) = t.get::<Option<Table>>("points")? {
        for p in p.sequence_values::<Table>() {
            let p = p?;
            let (x, y): (f32, f32) = (p.get(1)?, p.get(2)?);
            if !x.is_finite() || !y.is_finite() {
                return Err(mlua::Error::runtime("invalid path point"));
            }
            points.push((x, y));
        }
    }
    let animation = if let Some(a) = t.get::<Option<Table>>("animate")? {
        let duration = number(&a, "duration_ms", 8000.)? / 1000.;
        if duration <= 0. || !duration.is_finite() {
            return Err(mlua::Error::runtime("animation duration must be positive"));
        }
        let property = a
            .get::<Option<String>>("property")?
            .unwrap_or_else(|| "rotation".into());
        if !["rotation", "opacity", "translate_y"].contains(&property.as_str()) {
            return Err(mlua::Error::runtime("unsupported animation property"));
        }
        if (property == "rotation") != matches!(kind.as_str(), "Group" | "Circle" | "Rect" | "Path")
        {
            return Err(mlua::Error::runtime(
                "rotation requires a canvas shape; use opacity or translate_y on controls",
            ));
        }
        Some(Animation {
            delay: number(&a, "delay_ms", 0.)?.max(0.) / 1000.,
            property,
            key: a.get::<Option<String>>("key")?.unwrap_or_default(),
            duration,
            running: a.get::<Option<bool>>("running")?.unwrap_or(true),
            from: number(&a, "from", 0.)?,
            to: number(&a, "to", 360.)?,
            repeat: a.get::<Option<bool>>("repeat_forever")?.unwrap_or(true),
        })
    } else {
        None
    };
    let mut children = Vec::new();
    let mut subtree_depth = 0;
    for child in t.clone().sequence_values::<Table>() {
        let (node, child_depth, child_movable) = parse(child?, depth + 1, parser)?;
        subtree_depth = subtree_depth.max(child_depth + 1);
        movable &= child_movable;
        children.push(node);
    }
    let n = Node {
        location: t.raw_get("__location")?,
        label: t.get::<Option<String>>("label")?.unwrap_or_default(),
        placeholder: t.get::<Option<String>>("placeholder")?.unwrap_or_default(),
        checked: t.get::<Option<bool>>("checked")?.unwrap_or_default(),
        document: t.get("document")?,
        multiline: t.get::<Option<bool>>("multiline")?.unwrap_or_default(),
        autofocus: t.get::<Option<bool>>("autofocus")?.unwrap_or_default(),
        shortcut: t.get("shortcut")?,
        grid: matches!(kind.as_str(), "Table" | "VirtualList")
            .then(|| Grid::parse(&t, kind == "VirtualList"))
            .transpose()?,
        text: match kind.as_str() {
            "Input" => t
                .get::<Option<String>>("value")?
                .or(t.get::<Option<String>>("text")?)
                .unwrap_or_default(),

            _ => t.get::<Option<String>>("text")?.unwrap_or_default(),
        },
        value: if kind == "Input" {
            0.
        } else {
            number(&t, "value", 0.)?
        },
        slot,
        contains_slot: slot || children.iter().any(|node| node.contains_slot),
        has_slots: slot
            || matches!(
                kind.as_str(),
                "Div" | "Button" | "Toggle" | "Checkbox" | "Tab"
            ) && children
                .iter()
                .any(|child| child.has_slots || !child.component_keys.is_empty()),
        kind,
        id,
        component_keys: {
            let mut keys = Vec::new();
            if let Some(components) = t.get::<Option<Table>>("__component_keys")? {
                for component in components.sequence_values::<String>() {
                    let key = component?;
                    if key.starts_with("@module/") {
                        return Err(mlua::Error::runtime("reserved component key"));
                    }
                    keys.push(if parser.namespace.is_empty() {
                        key
                    } else {
                        format!("{}{key}", parser.namespace)
                    });
                }
            }
            keys
        },
        style,
        src: t.get::<Option<String>>("src")?.unwrap_or_default(),
        min: number(&t, "min", 0.)?,
        max: number(&t, "max", 100.)?,
        disabled: t.get::<Option<bool>>("disabled")?.unwrap_or(false),
        x: number(&t, "x", 0.)?,
        y: number(&t, "y", 0.)?,
        width: number(&t, "width", 0.)?,
        height: number(&t, "height", 0.)?,
        radius: number(&t, "radius", 0.)?,
        stroke: number(&t, "stroke_width", 0.)?,
        paint: color(&t, "fill")?
            .or(color(&t, "stroke")?)
            .unwrap_or(0x222222),
        alpha: number(&t, "alpha", 1.)?,
        points,
        closed: t.get::<Option<bool>>("closed")?.unwrap_or(true),
        animation,
        children,
    };
    if parser.restricted && (n.kind == "Image" || n.autofocus || n.shortcut.is_some()) {
        return Err(mlua::Error::runtime(format!(
            "sandbox denied local image, autofocus or global shortcut: {}",
            n.id
        )));
    }
    parser.shortcuts_changed |= n.shortcut.is_some()
        && parser
            .cache
            .get(start)
            .and_then(Option::as_ref)
            .is_none_or(|old| old.node.shortcut != n.shortcut || old.node.kind != n.kind);
    if matches!(n.kind.as_str(), "Slider" | "Progress")
        && (n.max <= n.min || n.value < n.min || n.value > n.max)
    {
        return Err(mlua::Error::runtime(format!(
            "invalid range or value for '{}', max {}, min {}",
            n.id, n.max, n.min
        )));
    }
    if n.kind == "Input" && !n.multiline && n.text.contains(['\n', '\r']) {
        return Err(mlua::Error::runtime("use TextArea for multiline text"));
    }
    if n.children.iter().any(|child| {
        let shape = matches!(child.kind.as_str(), "Group" | "Circle" | "Rect" | "Path");
        match n.kind.as_str() {
            "Canvas" | "Group" => !shape,
            "Div" | "Button" | "Toggle" | "Checkbox" | "Tab" => shape,
            _ => true,
        }
    }) {
        return Err(mlua::Error::runtime(format!(
            "invalid child for {}",
            n.kind
        )));
    }
    let n = Rc::new(n);
    if let Some(cacheable) = &parser.cacheable
        && cacheable.call::<bool>(t.clone())?
    {
        parser.pending[start] = Some(Rc::new(CachedSnapshotNode {
            _table: t,
            node: n.clone(),
            size: parser.pending.len() - start,
            depth: subtree_depth,
            movable,
        }));
    }
    Ok((n, subtree_depth, movable))
}
pub(crate) fn parse_snapshot(
    table: Table,
    cacheable: Option<Function>,
    cache: &mut SnapshotCache,
    restricted: bool,
    namespace: &str,
) -> mlua::Result<Rc<Node>> {
    if let Some(Some(entry)) = cache.nodes.first()
        && entry._table.to_pointer() == table.to_pointer()
    {
        cache.reused = entry.size;
        return Ok(entry.node.clone());
    }
    let mut parser = SnapshotParser {
        annotated: false,
        restricted,
        namespace,
        cache: &cache.nodes,
        pending: Vec::with_capacity(cache.nodes.len()),
        cacheable,
        reused: 0,
        ids_changed: false,
        shortcuts_changed: false,
        positions: None,
    };
    let (root, _, _) = parse(table, 0, &mut parser)?;
    if matches!(root.kind.as_str(), "Group" | "Circle" | "Rect" | "Path") {
        return Err(mlua::Error::runtime("shapes require a Canvas"));
    }
    // An unchanged preorder ID sequence is already known to be unique.
    // Reorders, anonymous offsets, insertions and custom snapshots revalidate.
    if parser.ids_changed {
        fn check<'a>(node: &'a Node, ids: &mut HashSet<&'a str>) -> mlua::Result<()> {
            if !ids.insert(&node.id) {
                return Err(mlua::Error::runtime(format!(
                    "duplicate node ID: {}",
                    node.id
                )));
            }
            for child in &node.children {
                check(child, ids)?;
            }
            Ok(())
        }
        check(&root, &mut HashSet::with_capacity(parser.pending.len()))?;
    }
    if parser.shortcuts_changed {
        validate_shortcuts(&root, &mut HashSet::new())?;
    }
    cache.reused = parser.reused;
    cache.nodes = Rc::new(parser.pending);
    Ok(root)
}

fn valid_shortcut(chord: &str) -> bool {
    let Some(rest) = chord.strip_prefix("mod+") else {
        return false;
    };
    let key = rest.strip_prefix("shift+").unwrap_or(rest);
    (key.len() == 1
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()))
        || matches!(key, "enter" | "space")
}

fn validate_shortcuts<'a>(node: &'a Node, chords: &mut HashSet<&'a str>) -> mlua::Result<()> {
    if let Some(chord) = &node.shortcut
        && (!node.is_button() || !valid_shortcut(chord) || !chords.insert(chord))
    {
        return Err(mlua::Error::runtime(format!(
            "invalid or duplicate shortcut: {chord}"
        )));
    }
    for child in &node.children {
        validate_shortcuts(child, chords)?;
    }
    Ok(())
}

//! The inspector omits text, input contents, host data and row values.
mod replay;
use louvre_ui::{Node, Runtime, headless::Headless};
pub(crate) use replay::Replay;
use serde_json::{Value, json};

pub(super) fn inspect(app: &Runtime, as_json: bool) {
    let mut layout = Headless::default();
    app.render(&mut layout);
    let frame = app.frame();
    let mut nodes = Vec::new();
    fn visit(node: &Node, depth: usize, layout: &Headless, nodes: &mut Vec<Value>) {
        let bounds = layout
            .bounds(&node.id)
            .map(|b| [b.x, b.y, b.width, b.height]);
        let semantics = node.semantics();
        nodes.push(json!({
            "module":node.module_name(), "slot":node.slot, "local_id":node.local_id(),
            "id": node.id, "kind": node.kind, "depth": depth, "location": node.location,
            "components": node.component_keys, "bounds": bounds, "disabled": node.disabled,
            "role": format!("{:?}", semantics.role),
            "actions": semantics.actions.iter().map(|a| format!("{a:?}")).collect::<Vec<_>>(),
            "shortcut": node.shortcut, "animated": node.animation.is_some(),
        }));
        for child in &node.children {
            visit(child, depth + 1, layout, nodes);
        }
    }
    visit(&frame.root, 0, &layout, &mut nodes);
    let counts = app.resources();
    let modules=app.modules().map(|m|json!({
        "id":m.id(),"entry":m.bundle().entry(),"slot":m.slot(),"active":app.is_mounted(m.id()),"grants":m.grants()
    })).collect::<Vec<_>>();
    if as_json {
        println!(
            "{}",
            json!({
                "modules":modules,
                "resources":{"listeners":counts.listeners,"guards":counts.guards,"timers":counts.timers,"tasks":counts.tasks},
                "revision": frame.revision, "route": frame.route, "memory_bytes": app.memory_bytes(),
                "pending_tasks": app.pending_tasks(), "nodes": nodes, "focus":frame.focus_order(),
                "reused": frame.stats.reused, "renders":frame.stats.rendered_components,
            })
        );
    } else {
        println!(
            "frame {} · {} nodes · {} KiB · {} tasks",
            frame.revision,
            nodes.len(),
            app.memory_bytes() / 1024,
            app.pending_tasks()
        );
        for m in app.modules() {
            println!(
                "module {} · #{} · {} · {}",
                m.id(),
                m.slot(),
                m.bundle().entry(),
                if app.is_mounted(m.id()) {
                    "active"
                } else {
                    "dormant"
                }
            );
        }
        for row in &nodes {
            let depth = row["depth"].as_u64().unwrap_or(0);
            println!(
                "{}{} #{} {}  {}  {}",
                "  ".repeat(depth as usize),
                row["kind"].as_str().unwrap_or(""),
                row["id"].as_str().unwrap_or(""),
                row["components"],
                row["bounds"],
                row["location"].as_str().unwrap_or("")
            );
        }
    }
}

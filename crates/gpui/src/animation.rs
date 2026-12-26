use super::*;

pub(super) fn advance_local(node: &Node, dt: f32, clocks: &mut HashMap<String, Clock>) -> bool {
    let mut active = false;
    if let Some(a) = &node.animation {
        active = clocks.entry(node.id.clone()).or_default().advance(a, dt);
    }
    if !node.has_slots {
        for child in &node.children {
            active |= advance_local(child, dt, clocks);
        }
    }
    active
}
pub(super) fn animation_active_local(node: &Node, clocks: &HashMap<String, Clock>) -> bool {
    node.animation
        .as_ref()
        .is_some_and(|a| clocks.get(&node.id).unwrap_or(&Clock::default()).active(a))
        || (!node.has_slots
            && node
                .children
                .iter()
                .any(|child| animation_active_local(child, clocks)))
}
pub(super) fn animation_value(node: &Node, clocks: &HashMap<String, Clock>) -> f32 {
    node.animation.as_ref().map_or(0., |a| {
        clocks.get(&node.id).unwrap_or(&Clock::default()).value(a)
    })
}

#[cfg(louvre_cap = "canvas")]
fn angle(node: &Node, clocks: &HashMap<String, Clock>) -> f32 {
    if node
        .animation
        .as_ref()
        .is_some_and(|a| a.property == "rotation")
    {
        animation_value(node, clocks).to_radians()
    } else {
        0.
    }
}

#[cfg(louvre_cap = "canvas")]
pub(super) fn paint(
    node: &Node,
    origin: gpui::Point<gpui::Pixels>,
    rotation: f32,
    clocks: &HashMap<String, Clock>,
    window: &mut Window,
) {
    let rotation = rotation + angle(node, clocks);
    let transform = |x: f32, y: f32| {
        point(
            origin.x + px(x * rotation.cos() - y * rotation.sin()),
            origin.y + px(x * rotation.sin() + y * rotation.cos()),
        )
    };
    if node.kind == "Group" {
        let parent_rotation = rotation - angle(node, clocks);
        let at = point(
            origin.x + px(node.x * parent_rotation.cos() - node.y * parent_rotation.sin()),
            origin.y + px(node.x * parent_rotation.sin() + node.y * parent_rotation.cos()),
        );
        for child in &node.children {
            paint(child, at, rotation, clocks, window);
        }
        return;
    }
    let mut path = if node.stroke > 0. {
        PathBuilder::stroke(px(node.stroke))
    } else {
        PathBuilder::fill()
    };
    let points = match node.kind.as_str() {
        "Circle" => (0..=96)
            .map(|i| {
                let a = i as f32 / 96. * std::f32::consts::TAU;
                (
                    node.x + a.cos() * node.radius,
                    node.y + a.sin() * node.radius,
                )
            })
            .collect::<Vec<_>>(),
        "Rect" => vec![
            (node.x, node.y),
            (node.x + node.width, node.y),
            (node.x + node.width, node.y + node.height),
            (node.x, node.y + node.height),
        ],
        "Path" => node.points.clone(),
        _ => Vec::new(),
    };
    for (i, (x, y)) in points.iter().enumerate() {
        if i == 0 {
            path.move_to(transform(*x, *y));
        } else {
            path.line_to(transform(*x, *y));
        }
    }
    if node.closed {
        path.close();
    }
    if !points.is_empty()
        && let Ok(path) = path.build()
    {
        window.paint_path(
            path,
            rgba((node.paint << 8) | (node.alpha.clamp(0., 1.) * 255.) as u32),
        );
    }
    for child in &node.children {
        paint(child, origin, rotation, clocks, window);
    }
}

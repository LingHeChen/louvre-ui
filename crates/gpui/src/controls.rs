//! One control renderer for the application root, composed containers and
//! independently cached content. Intrinsic measurement uses the same styles.
use super::render::Placement;
use super::*;

pub(super) fn frame(
    n: &Node,
    placement: Placement,
    clocks: &HashMap<String, Clock>,
) -> gpui::Stateful<gpui::Div> {
    let s = &n.style;
    let mut e = div()
        .id(SharedString::from(n.id.clone()))
        .flex()
        .flex_col()
        .p(px(s.padding))
        .gap(px(s.gap))
        .rounded(px(s.radius))
        .text_size(px(s.font))
        .opacity(s.opacity)
        .flex_shrink_0()
        .font_weight(FontWeight(s.weight));
    let mut translation = 0.;
    if let Some(a) = &n.animation {
        let value = animation_value(n, clocks);
        if a.property == "opacity" {
            e = e.opacity(value.clamp(0., 1.) * s.opacity);
        }
        if a.property == "translate_y" {
            translation = value;
        }
    }
    if s.row {
        e = e.flex_row();
    }
    if s.wrap {
        e = e.flex_wrap();
    }
    if s.end {
        e = e.justify_end();
    }
    if s.center {
        e = e.items_center();
    }
    if s.justify_center {
        e = e.justify_center();
    }
    if s.between {
        e = e.justify_between();
    }
    if n.is_button() {
        e = e.items_center().justify_center();
    }
    match placement {
        Placement::Flow => {
            e = e.m(px(s.margin));
            if s.grow {
                e = e.flex_1().min_w_0().min_h_0();
            }
            if let Some(w) = s.width {
                e = e.w(px(w));
            } else if !s.auto_width && n.kind != "Text" {
                e = e.w_full();
            }
            if let Some(h) = s.height {
                e = e.h(px(h));
            }
            if s.absolute {
                e = e.absolute().left(px(s.left)).top(px(s.top + translation));
            } else if translation != 0. {
                e = e.relative().top(px(translation));
            }
        }
        Placement::Content(size) => {
            e = e.w(size.width).h(size.height);
        }
    }
    if let Some(c) = s.background {
        e = e.bg(rgb(c));
    }
    if let Some((angle, from, to)) = s.gradient {
        e = e.bg(linear_gradient(
            angle,
            linear_color_stop(rgb(from), 0.),
            linear_color_stop(rgb(to), 1.),
        ));
    }
    if let Some(c) = s.foreground {
        e = e.text_color(rgb(c));
    }
    if s.border > 0. {
        e = e
            .border(px(s.border))
            .border_color(rgb(s.border_color.unwrap_or(0xd4dce5)));
    }
    if !s.shadows.is_empty() {
        e = e.shadow(
            s.shadows
                .iter()
                .map(|shadow| BoxShadow {
                    color: rgb(shadow.color).into(),
                    offset: point(px(shadow.x), px(shadow.y)),
                    blur_radius: px(shadow.blur),
                    spread_radius: px(shadow.spread),
                })
                .collect::<Vec<_>>(),
        );
    }
    if n.slot {
        e = e.overflow_hidden();
    }
    if s.scroll {
        e = e.overflow_y_scroll();
    }
    e
}

impl ComponentView {
    fn release(&mut self, id: &str, active: bool, cx: &mut Context<Self>) -> bool {
        if self.pressed.as_deref() != Some(id) {
            return false;
        }
        self.pressed = None;
        if active {
            cx.notify()
        }
        true
    }

    fn send(&self, id: &str, event: Event, cx: &mut Context<Self>) {
        let id = id.to_owned();
        let parent = self.parent.clone();
        let source = cx.weak_entity();
        cx.defer(move |cx| {
            if source.upgrade().is_some() {
                let _ = parent.update(cx, |view, cx| view.dispatch(&id, event, cx));
            }
        });
    }
    pub(super) fn element(
        &mut self,
        n: &Node,
        placement: Placement,
        measure: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let s = &n.style;
        let mut e = frame(n, placement, &self.clocks);
        let id = n.id.clone();
        // GPUI supplies the actual hit area, including padding. Only sliders
        // additionally need the inner track bounds to map x to a value.
        let track = matches!(n.kind.as_str(), "Slider" | "Progress")
            .then(|| Rc::new(Cell::new(Bounds::default())));
        if !measure && n.focusable() && n.kind != "Input" {
            let handle = self
                .focus
                .entry(id.clone())
                .or_insert_with(|| cx.focus_handle().tab_stop(true))
                .clone();
            let target = id.clone();
            let ring = s.focus_color;
            e = e
                .track_focus(&handle)
                .focus(move |style| {
                    style.shadow(vec![BoxShadow {
                        color: rgb(ring).into(),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(0.),
                        spread_radius: px(2.),
                    }])
                })
                .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                    let key = &event.keystroke;
                    if key.modifiers.modified() {
                        return;
                    }
                    let Some(node) = this.node.find(&target) else {
                        return;
                    };
                    if event.is_held && node.is_button() {
                        return;
                    }
                    if let Some(event) = node.key_event(&key.key) {
                        if let Event::Row { index, .. } = &event
                            && let Some(table) = this.tables.get(&target)
                        {
                            table.scroll_to_item(*index, gpui::ScrollStrategy::Top);
                        }
                        this.send(&target, event, cx);
                        cx.stop_propagation();
                    }
                }));
            if n.grid.is_none() {
                let slider = track.clone().map(|bounds| (bounds, n.min, n.max));
                let down = id.clone();
                let up = id.clone();
                let outside = id.clone();
                let active = s.active_color.is_some();
                e = e
                    .cursor_pointer()
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            if window.default_prevented() {
                                return;
                            }
                            window.focus(&handle);
                            this.pressed = Some(down.clone());
                            if active {
                                cx.notify()
                            }
                        }),
                    )
                    .on_mouse_up_out(
                        gpui::MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.release(&outside, active, cx);
                        }),
                    )
                    .on_mouse_up(
                        gpui::MouseButton::Left,
                        cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
                            if !this.release(&up, active, cx) {
                                return;
                            }
                            let action = if let Some((bounds, min, max)) = &slider {
                                let b: Bounds<gpui::Pixels> = bounds.get();
                                if b.size.width <= px(0.) {
                                    return;
                                }
                                let x =
                                    ((event.position.x - b.left()) / b.size.width).clamp(0., 1.);
                                Event::Value((*min + x * (*max - *min)).clamp(*min, *max))
                            } else {
                                Event::Press
                            };
                            this.send(&up, action, cx);
                        }),
                    );
                if let Some(bounds) = track.clone() {
                    let target = id.clone();
                    let (min, max) = (n.min, n.max);
                    e = e.on_mouse_move(cx.listener(
                        move |this, event: &gpui::MouseMoveEvent, _, cx| {
                            if this.pressed.as_deref() != Some(&target) || !event.dragging() {
                                return;
                            }
                            let b: Bounds<gpui::Pixels> = bounds.get();
                            if b.size.width > px(0.) {
                                let x =
                                    ((event.position.x - b.left()) / b.size.width).clamp(0., 1.);
                                this.send(
                                    &target,
                                    Event::Value((min + x * (max - min)).clamp(min, max)),
                                    cx,
                                );
                            }
                        },
                    ));
                }
            }
        }
        match n.kind.as_str() {
            "Text" if measure => e = e.child(n.text.clone()),
            "Text" => e = e.child(self.resources.labels.label(&n.text)),
            #[cfg(louvre_cap = "grid")]
            "Table" | "VirtualList" => {
                e = e.child(table::element(
                    n,
                    self.parent.clone(),
                    &mut self.tables,
                    self.resources.labels.cells.clone(),
                    self.resources.bounds.clone(),
                ))
            }
            #[cfg(louvre_cap = "image")]
            "Image" => {
                e = e.child(img(self.resources.images.source(&n.src)).size_full());
            }
            #[cfg(louvre_cap = "canvas")]
            "Canvas" => {
                let nodes = n.children.clone();
                let angles = self.clocks.clone();
                e = e.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            for node in &nodes {
                                paint(node, bounds.origin, 0., &angles, window);
                            }
                        },
                    )
                    .size_full(),
                );
            }
            "Button" | "Toggle" | "Checkbox" | "Tab" => {
                if matches!(n.kind.as_str(), "Toggle" | "Checkbox") {
                    let symbol = match (n.kind.as_str(), n.checked) {
                        ("Toggle", true) => "●",
                        ("Toggle", false) => "○",
                        (_, true) => "☑",
                        _ => "☐",
                    };
                    e = e.child(format!("{}  {}", symbol, n.text));
                } else if !n.text.is_empty() {
                    e = if measure {
                        e.child(n.text.clone())
                    } else {
                        e.child(self.resources.labels.label(&n.text))
                    };
                }
                for i in 0..n.children.len() {
                    e = e.child(self.child(n, i, measure, cx));
                }
                if measure {
                    return e.into_any_element();
                }
                if !n.disabled
                    && let Some(target) = s.hover_color
                {
                    let progress = self.hover.get(&id).map_or(0., |pair| pair.0);
                    let blend = |source: u32| {
                        let channel = |shift: u32| {
                            let a = ((source >> shift) & 255) as f32;
                            let b = ((target >> shift) & 255) as f32;
                            (a + (b - a) * progress) as u32
                        };
                        rgb((channel(16) << 16) | (channel(8) << 8) | channel(0))
                    };
                    if let Some((angle, from, to)) = s.gradient {
                        e = e.bg(linear_gradient(
                            angle,
                            linear_color_stop(blend(from), 0.),
                            linear_color_stop(blend(to), 1.),
                        ));
                    } else if let Some(color) = s.background {
                        e = e.bg(blend(color));
                    } else if progress > 0. {
                        e = e.bg(rgba((target << 8) | (255. * progress) as u32));
                    }
                    let hover = id.clone();
                    e = e.on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                        let entry = this.hover.entry(hover.clone()).or_default();
                        if entry.1 != *inside {
                            entry.1 = *inside;
                            if !animation_active_local(&this.node, &this.clocks) {
                                this.last = Instant::now();
                            }
                            cx.notify();
                        }
                    }));
                }
                if let Some(c) = s.active_color
                    && self.pressed.as_ref() == Some(&id)
                {
                    e = e.bg(rgb(c));
                }
            }
            "Input" if n.disabled => {
                e = e.truncate().child(n.text.clone());
            }
            "Input" => {
                let input = self
                    .inputs
                    .entry(id.clone())
                    .or_insert_with(|| {
                        let parent = self.parent.clone();
                        cx.new(|cx| input::TextInput::new(parent, n, cx))
                    })
                    .clone();
                if !measure {
                    input.update(cx, |input, cx| input.sync(n, cx));
                    self.resources.bounds.register(&n.id, &input);
                    let ring = s.focus_color;
                    e = e
                        .track_focus(&input.read(cx).handle)
                        .focus(move |s| s.border_color(rgb(ring)));
                }
                e = e.child(input);
            }
            "Slider" | "Progress" => {
                let progress = n.kind == "Progress";
                let track_color = s.border_color.unwrap_or(0xdce2ec);
                let value = n.value;
                let min = n.min;
                let max = n.max;
                let active = s.foreground.unwrap_or(0xc58464);
                let track = track.expect("slider bounds");
                if s.height.is_none() && matches!(placement, Placement::Flow) {
                    e = e.h(px(20.));
                }
                e = e.child(
                    canvas(
                        move |bounds, _, _| track.set(bounds),
                        move |bounds, _, window, _| {
                            let y = bounds.origin.y + bounds.size.height / 2. - px(3.);
                            window.paint_quad(
                                fill(
                                    Bounds::new(
                                        point(bounds.origin.x, y),
                                        size(bounds.size.width, px(6.)),
                                    ),
                                    rgb(track_color),
                                )
                                .corner_radii(px(4.)),
                            );
                            window.paint_quad(
                                fill(
                                    Bounds::new(
                                        point(bounds.origin.x, y),
                                        size(
                                            bounds.size.width
                                                * ((value - min) / (max - min)).clamp(0., 1.),
                                            px(6.),
                                        ),
                                    ),
                                    rgb(active),
                                )
                                .corner_radii(px(4.)),
                            );
                            if progress {
                                return;
                            }
                            let x = bounds.origin.x
                                + bounds.size.width * ((value - min) / (max - min)).clamp(0., 1.);
                            window.paint_quad(
                                fill(
                                    Bounds::new(
                                        point(x - px(7.), y - px(4.)),
                                        size(px(14.), px(14.)),
                                    ),
                                    linear_gradient(
                                        135.,
                                        linear_color_stop(rgb(0xffffff), 0.),
                                        linear_color_stop(rgb(0xd4d7df), 1.),
                                    ),
                                )
                                .corner_radii(px(7.)),
                            );
                        },
                    )
                    .size_full(),
                );
            }
            _ => {
                for i in 0..n.children.len() {
                    e = e.child(self.child(n, i, measure, cx));
                }
            }
        }
        let element = e.into_any_element();
        if measure {
            element
        } else {
            self.resources.bounds.track(&n.id, element)
        }
    }
}

//! Inspect the actual retained GPUI layout. No extra frame traversal when closed.
use super::*;

#[derive(Default)]
pub(super) struct Inspector {
    pub open: bool,
    selected: Option<String>,
}

impl Inspector {
    pub fn render(&self, view: &View, window: &Window, cx: &mut Context<View>) -> AnyElement {
        let frame = view.runtime.frame();
        let geometry = view.root.read(cx).resources.bounds.clone();
        let rects = geometry.rects.borrow();
        let selected = self
            .selected
            .as_deref()
            .and_then(|id| frame.find(id))
            .unwrap_or(&frame.root);
        let bounds = rects.get(&selected.id);
        let metrics = if let Some(b) = bounds {
            format!(
                "{:.0} × {:.0}   @ {:.0}, {:.0}",
                f32::from(b.size.width),
                f32::from(b.size.height),
                f32::from(b.origin.x),
                f32::from(b.origin.y)
            )
        } else {
            "未绘制".into()
        };
        let mut items = Vec::new();
        fn flatten<'a>(node: &'a Node, depth: usize, dest: &mut Vec<(usize, &'a Node)>) {
            dest.push((depth, node));
            for child in &node.children {
                flatten(child, depth + 1, dest);
            }
        }
        flatten(&frame.root, 0, &mut items);
        let width = f32::from(window.viewport_size().width).min(336.);
        let mut shell = div().absolute().size_full();
        if let Some(b) = bounds {
            shell = shell.child(
                div()
                    .absolute()
                    .top(b.origin.y)
                    .left(b.origin.x)
                    .w(b.size.width)
                    .h(b.size.height)
                    .border_2()
                    .border_color(rgb(0x45deb8))
                    .bg(rgba(0x45deb81a)),
            );
        }
        let mut list = div()
            .id("ui-inspector-tree")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_2();
        for (depth, node) in &items {
            let id = node.id.clone();
            let focused = selected.id == id;
            let name = if node.component_keys.is_empty() {
                format!("{}   #{}", node.kind, id)
            } else {
                format!("◆   {}    {}", node.component_keys.join(" / "), node.kind)
            };
            list = list.child(
                div()
                    .id(SharedString::from(format!("inspect-{id}")))
                    .rounded_md()
                    .py_1()
                    .pr_2()
                    .pl(px(8. + (*depth as f32 * 11.).min(122.)))
                    .text_color(rgb(if focused { 0x80f7d6 } else { 0xd0d9e9 }))
                    .when(focused, |e| e.bg(rgb(0x214849)))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(0x2a384c)))
                    .child(
                        div()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(name),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(inspector) = this.inspector.as_mut() {
                            inspector.selected = Some(id.clone());
                            cx.notify();
                        }
                    })),
            );
        }
        let stats = frame.stats;
        let detail = format!("{:?}   ·   {}", selected.semantics().role, metrics);
        let location = selected.location.as_deref().unwrap_or("未启用源码定位");
        let panel = div()
            .absolute()
            .top_2()
            .bottom_2()
            .right_2()
            .w(px((width - 16.).max(0.)))
            .occlude()
            .bg(rgb(0x141e2c))
            .text_color(rgb(0xebf3ff))
            .text_size(px(12.))
            .flex()
            .flex_col()
            .rounded_lg()
            .border_1()
            .border_color(rgb(0x384861))
            .shadow_lg()
            .overflow_hidden()
            .child(
                div()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("组件检查器"),
                            )
                            .child(
                                div()
                                    .id("close-ui-inspector")
                                    .cursor_pointer()
                                    .px_2()
                                    .rounded_md()
                                    .hover(|s| s.bg(rgb(0x35455d)))
                                    .child("关闭")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if let Some(inspector) = this.inspector.as_mut() {
                                            inspector.open = false;
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    .child(div().text_color(rgb(0x80f7d6)).child(format!(
                        "帧 {}    {} 节点    {} 复用    {} 组件渲染",
                        frame.revision,
                        items.len(),
                        stats.reused,
                        stats.rendered_components
                    )))
                    .child(div().text_color(rgb(0xa3b3cc)).child(format!(
                        "Luau {} KiB     {} 待处理任务",
                        view.runtime.memory_bytes() / 1024,
                        view.runtime.pending_tasks()
                    ))),
            )
            .child(list)
            .child(
                div()
                    .p_3()
                    .bg(rgb(0x202d40))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(format!("{}   #{}", selected.kind, selected.id)),
                    )
                    .child(detail)
                    .child(div().text_color(rgb(0x80f7d6)).child(location.to_owned())),
            );
        shell.child(panel).into_any_element()
    }
}

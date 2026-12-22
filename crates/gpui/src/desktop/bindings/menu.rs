//! In-window menu bar and pointer-relative popup, shared by all renderers.
use super::*;
use gpui::{AnyElement, MouseButton, MouseDownEvent, div, prelude::*, px, rgb};

#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Item {
    pub id: String,
    pub label: String,
    pub disabled: bool,
    pub separator: bool,
}
pub(in crate::desktop) struct Menu {
    pub key: String,
    pub(super) items: Vec<Item>,
}
impl Menu {
    pub fn read(req: &Value, key: String) -> Result<Self> {
        let items: Vec<Item> = serde_json::from_value(req["items"].clone()).map_err(error)?;
        if items.is_empty() || items.len() > 64 {
            return Err(error("expected 1 to 64 menu items"));
        }
        let mut names = std::collections::HashSet::new();
        for item in &items {
            if !item.separator
                && (item.id.is_empty()
                    || !names.insert(&item.id)
                    || item.label.is_empty()
                    || item.label.len() > 512
                    || item.id.len() > 128
                    || item.id.contains('\0')
                    || item.label.contains('\0'))
            {
                return Err(error("menu items need distinct ids and nonempty labels"));
            }
        }
        Ok(Self { key, items })
    }
    fn select(&self, handle: &DesktopHandle, index: Option<usize>) {
        let value = index
            .and_then(|i| self.items.get(i))
            .filter(|m| !m.disabled && !m.separator)
            .map(|i| &i.id);
        handle.signal(json!({"kind":"menu","key":self.key,"value":value}))
    }
    fn draw(
        &self,
        active: Option<usize>,
        popup: bool,
        dark: bool,
        cx: &mut Context<View>,
    ) -> AnyElement {
        let (bg, fg, hover, soft, border) = if dark {
            (0x242932, 0xf2f5fa, 0x404a5e, 0x969fad, 0x414958)
        } else {
            (0xffffff, 0x16212c, 0xe7edf7, 0x8490a0, 0xe0e5ec)
        };
        let mut content = div()
            .flex()
            .text_color(rgb(fg))
            .text_sm()
            .bg(rgb(bg))
            .border_color(rgb(border));
        if popup {
            content = content
                .flex_col()
                .p_1()
                .w(px(226.))
                .rounded_lg()
                .border_1()
                .shadow_lg();
        } else {
            content = content
                .items_center()
                .w_full()
                .h(px(34.))
                .flex_shrink_0()
                .border_b_1()
                .px_2();
        }
        for (index, item) in self.items.iter().enumerate() {
            if item.separator {
                content = content.child(if popup {
                    div().h(px(1.)).my_1().bg(rgb(border))
                } else {
                    div().w(px(1.)).h(px(18.)).mx_1().bg(rgb(border))
                });
                continue;
            }
            let mut row = div()
                .id(("louvre-menu", index))
                .h(px(28.))
                .px_3()
                .flex()
                .items_center()
                .rounded_md()
                .overflow_hidden()
                .child(item.label.clone());
            if item.disabled {
                row = row
                    .text_color(rgb(soft))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
            } else {
                row = row
                    .cursor_pointer()
                    .hover(move |el| el.bg(rgb(hover)))
                    .when(active == Some(index), |el| el.bg(rgb(hover)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if popup {
                                view.choose(Some(index), cx);
                            } else if let Some(menu) = &view.services.bindings.menu {
                                menu.select(&view.services.handle, Some(index));
                            }
                        }),
                    );
            }
            content = content.child(row)
        }
        content.into_any_element()
    }
}
pub(in crate::desktop) struct Popup {
    pub menu: Menu,
    x: f32,
    y: f32,
    active: Option<usize>,
}
impl Popup {
    pub(super) fn new(menu: Menu, w: &Window) -> Self {
        let cursor = w.mouse_position();
        Self {
            menu,
            x: cursor.x.into(),
            y: cursor.y.into(),
            active: None,
        }
    }
    pub(super) fn dismiss(self, handle: &DesktopHandle) {
        self.menu.select(handle, None)
    }
    fn step(&mut self, delta: isize) {
        let count = self.menu.items.len() as isize;
        let mut i = self
            .active
            .map(|x| x as isize)
            .unwrap_or(if delta == 1 { -1 } else { 0 });
        for _ in 0..count {
            i = (i + delta).rem_euclid(count);
            let item = &self.menu.items[i as usize];
            if !item.disabled && !item.separator {
                self.active = Some(i as usize);
                break;
            }
        }
    }
}
impl View {
    pub(crate) fn menu_bar(&self, w: &Window, cx: &mut Context<View>) -> Option<AnyElement> {
        self.services
            .bindings
            .menu
            .as_ref()
            .map(|menu| menu.draw(None, false, super::super::windows::theme(w) == "dark", cx))
    }
    pub(crate) fn popup(&self, w: &Window, cx: &mut Context<View>) -> Option<AnyElement> {
        let popup = self.services.bindings.popup.as_ref()?;
        let bounds = w.viewport_size();
        let h = (popup.menu.items.len() as f32 * 28. + 12.)
            .min((f32::from(bounds.height) - 12.).max(20.));
        let x = popup.x.clamp(4., (f32::from(bounds.width) - 232.).max(4.));
        let y = popup
            .y
            .clamp(4., (f32::from(bounds.height) - h - 6.).max(4.));
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _, _, cx| view.choose(None, cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|view, _, _, cx| view.choose(None, cx)),
                )
                .child(
                    div()
                        .id("louvre-popup")
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .max_h(px(h))
                        .overflow_y_scroll()
                        .child(popup.menu.draw(
                            popup.active,
                            true,
                            super::super::windows::theme(w) == "dark",
                            cx,
                        )),
                )
                .into_any_element(),
        )
    }
    fn choose(&mut self, index: Option<usize>, cx: &mut Context<View>) {
        if let Some(popup) = self.services.bindings.popup.take() {
            popup.menu.select(&self.services.handle, index);
            cx.notify();
        }
    }
    pub(super) fn menu_key(&mut self, stroke: &Keystroke, cx: &mut Context<View>) -> bool {
        let Some(p) = self.services.bindings.popup.as_mut() else {
            return false;
        };
        let current = p.active;
        match stroke.key.as_str() {
            "up" | "down" => {
                p.step(if stroke.key == "up" { -1 } else { 1 });
                cx.notify();
            }
            "escape" => self.choose(None, cx),
            "enter" => self.choose(current, cx),
            _ => return false,
        }
        true
    }
}

//! In-window menu bar and pointer-relative popup, shared by all renderers.
use super::*;
use gpui::{AnyElement, MouseButton, MouseDownEvent, div, prelude::*, px, rgb};

#[derive(serde::Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Item {
    pub id: String,
    pub label: String,
    pub disabled: bool,
    pub separator: bool,
}
#[derive(Clone)]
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
    fn draw(&self, active: Option<usize>, dark: bool, cx: &mut Context<View>) -> AnyElement {
        let (bg, fg, hover, soft, border) = if dark {
            (0x242932, 0xf2f5fa, 0x404a5e, 0x969fad, 0x414958)
        } else {
            (0xffffff, 0x16212c, 0xe7edf7, 0x8490a0, 0xe0e5ec)
        };
        let mut content = div()
            .flex()
            .flex_col()
            .p_1()
            .w(px(226.))
            .rounded_lg()
            .border_1()
            .shadow_lg()
            .text_color(rgb(fg))
            .text_sm()
            .bg(rgb(bg))
            .border_color(rgb(border));
        for (index, item) in self.items.iter().enumerate() {
            if item.separator {
                content = content.child(div().h(px(1.)).my_1().bg(rgb(border)));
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
                            view.choose(Some(index), cx);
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
    once: bool,
    x: f32,
    y: f32,
    active: Option<usize>,
}
impl Popup {
    pub(super) fn new(menu: Menu, w: &Window, once: bool) -> Self {
        let cursor = w.mouse_position();
        Self {
            menu,
            once,
            x: cursor.x.into(),
            y: cursor.y.into(),
            active: None,
        }
    }
    pub(super) fn dismiss(self, handle: &DesktopHandle) {
        if self.once {
            self.menu.select(handle, None)
        }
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
        let bar = self
            .services
            .bindings
            .menu
            .as_ref()
            .filter(|bar| bar.visible_in_window())?;
        let dark = super::super::windows::theme(w) == "dark";
        let (bg, fg, hover, border) = if dark {
            (0x242932, 0xf2f5fa, 0x404a5e, 0x414958)
        } else {
            (0xffffff, 0x16212c, 0xe7edf7, 0xe0e5ec)
        };
        let mut row = div()
            .flex()
            .items_center()
            .w_full()
            .h(px(34.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(border))
            .px_2()
            .text_sm()
            .text_color(rgb(fg))
            .bg(rgb(bg));
        for (i, (label, _)) in bar.groups.iter().enumerate() {
            row = row.child(
                div()
                    .id(("louvre-bar", i))
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |el| el.bg(rgb(hover)))
                    .child(label.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, _: &MouseDownEvent, w, cx| {
                            cx.stop_propagation();
                            let bindings = &mut view.services.bindings;
                            if let Some((_, menu)) =
                                bindings.menu.as_ref().and_then(|bar| bar.groups.get(i))
                            {
                                bindings.popup = Some(Popup::new(menu.clone(), w, false));
                                cx.notify();
                            }
                        }),
                    ),
            );
        }
        Some(row.into_any_element())
    }
    pub(crate) fn context_menu(
        &mut self,
        _: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bindings = &mut self.services.bindings;
        if bindings.popup.is_none()
            && let Some(menu) = bindings.context.clone()
        {
            bindings.popup = Some(Popup::new(menu, w, false));
            cx.stop_propagation();
            cx.notify();
        }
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
                            super::super::windows::theme(w) == "dark",
                            cx,
                        )),
                )
                .into_any_element(),
        )
    }
    fn choose(&mut self, index: Option<usize>, cx: &mut Context<View>) {
        if let Some(popup) = self.services.bindings.popup.take() {
            if popup.once || index.is_some() {
                popup.menu.select(&self.services.handle, index);
            }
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

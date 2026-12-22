use super::*;
use gpui::{AppContext, Bounds, Pixels, WindowAppearance, WindowBounds, WindowOptions, px, size};
pub(super) fn theme(w: &Window) -> &'static str {
    match w.appearance() {
        WindowAppearance::Light | WindowAppearance::VibrantLight => "light",
        WindowAppearance::Dark | WindowAppearance::VibrantDark => "dark",
    }
}
fn geometry(b: Bounds<Pixels>) -> Value {
    json!({"x":f32::from(b.origin.x),"y":f32::from(b.origin.y),
        "width":f32::from(b.size.width),"height":f32::from(b.size.height)})
}
pub(super) fn info(services: &Services, window: &Window) -> Value {
    let mut result = geometry(window.bounds());
    result["id"] = services.id.clone().into();
    // GPUI's platform getter returns an empty string on X11, Wayland and
    // Windows. Report the same value we actually sent to the native window.
    result["title"] = services.applied_title.clone().into();
    result["focused"] = window.is_window_active().into();
    result["fullscreen"] = window.is_fullscreen().into();
    result["maximized"] = window.is_maximized().into();
    result["scale"] = window.scale_factor().into();
    result["theme"] = theme(window).into();
    result
}
pub(super) fn displays(window: &Window, cx: &gpui::App) -> Value {
    let current = window.display(cx).map(|d| d.id());
    let primary = cx.primary_display().map(|d| d.id());
    Value::Array(
        cx.displays()
            .iter()
            .map(|d| {
                let mut v = geometry(d.bounds());
                v["id"] = u32::from(d.id()).into();
                let active = Some(d.id()) == current;
                v["current"] = active.into();
                v["primary"] = (Some(d.id()) == primary).into();
                if active {
                    v["scale"] = window.scale_factor().into()
                }
                v
            })
            .collect(),
    )
}
fn dimension(req: &Value, key: &str, default: f32) -> Result<f32> {
    let value = match req.get(key) {
        Some(v) => v.as_f64().unwrap_or_default() as f32,
        None => default,
    };
    if !(1.0..=16384.).contains(&value) {
        return Err(error("invalid window bounds"));
    }
    Ok(value)
}
impl Services {
    pub(super) fn window(
        &mut self,
        req: &Value,
        op: &str,
        w: &mut Window,
        cx: &mut Context<View>,
    ) -> Result<Value> {
        match op {
            "window.list" => return Ok(json!(self.windows.borrow().keys().collect::<Vec<_>>())),
            "window.info" => return Ok(info(self, w)),
            "window.title" => {
                let title = text(req, "title")?;
                w.set_window_title(title);
                self.title = Some(title.into());
                self.applied_title = title.into();
            }
            "window.resize" => w.resize(size(
                px(dimension(req, "width", 0.)?),
                px(dimension(req, "height", 0.)?),
            )),
            "window.focus" => {
                cx.activate(true);
                w.activate_window();
            }
            "window.minimize" => w.minimize_window(),
            "window.maximize" => {
                if req["enabled"].as_bool().unwrap_or(true) != w.is_maximized() {
                    w.zoom_window()
                }
            }
            "window.fullscreen" => {
                if req["enabled"]
                    .as_bool()
                    .is_none_or(|on| on != w.is_fullscreen())
                {
                    w.toggle_fullscreen()
                }
            }
            "window.close" => w.remove_window(),
            _ => return Err(error("unknown window operation")),
        }
        Ok(true.into())
    }
}
impl View {
    pub(super) fn open(
        &mut self,
        req: &Value,
        create: Option<WindowFactory>,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let id = text(req, "id")?.to_owned();
        if id.is_empty() || id.len() > 128 || self.services.windows.borrow().contains_key(&id) {
            return Err(error("invalid or duplicate window id"));
        }
        if self.services.windows.borrow().len() >= 16 {
            return Err(error("too many open windows"));
        }
        let mut desktop = Desktop::new();
        desktop.images = (*self.root.read(cx).resources.images).clone();
        desktop.id = id.clone();
        desktop.windows = self.services.windows.clone();
        if req.get("title").is_some() {
            desktop.title = Some(text(req, "title")?.into())
        }
        let runtime = create.ok_or_else(|| error("missing window factory"))?(
            self.runtime.bundle(),
            desktop.handle(),
        )?;
        let width = dimension(req, "width", runtime.frame().width)?;
        let height = dimension(req, "height", runtime.frame().height)?;
        let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                show: !cfg!(windows),
                focus: !cfg!(windows),
                ..Default::default()
            },
            move |win, cx| {
                win.set_window_title(desktop.title.as_deref().unwrap_or(&runtime.frame().title));
                let view = cx.new(|cx| Self::new(runtime, desktop, win, cx));
                #[cfg(windows)]
                win.activate_window();
                view
            },
        )
        .map_err(error)?;
        Ok(id.into())
    }
}

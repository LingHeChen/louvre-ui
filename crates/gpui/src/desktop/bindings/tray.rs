use super::*;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use tray_icon::{
    Icon, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu as NativeMenu, MenuEvent, MenuItem, PredefinedMenuItem},
};
pub(super) fn events() {
    MenuEvent::set_event_handler(Some(|event: MenuEvent| {
        if let Some((key, action)) = event.id.0.split_once('/')
            && let Some(handle) = TRAYS.lock().expect("tray routes").get(key)
        {
            handle.signal(json!({"kind":"tray","key":key,"value":action}))
        }
    }));
    TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
        if let TrayIconEvent::Click {
            id,
            button_state: MouseButtonState::Up,
            ..
        } = event
            && let Some(handle) = TRAYS.lock().expect("tray routes").get(&id.0)
        {
            handle.signal(json!({"kind":"tray","key":id.0,"value":"click"}))
        }
    }));
}
pub(super) struct Tray {
    key: String,
    _tray: TrayIcon,
}
impl Drop for Tray {
    fn drop(&mut self) {
        TRAYS.lock().expect("tray routes").remove(&self.key);
    }
}
fn icon(req: &Value) -> Result<Icon> {
    if let Some(raw) = req["icon"].as_str() {
        if raw.len() > 1024 * 1024 {
            return Err(error("tray PNG exceeds size limit"));
        }
        let bytes = B64.decode(raw).map_err(error)?;
        let mut reader =
            image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(512);
        limits.max_image_height = Some(512);
        reader.limits(limits);
        let image = reader.decode().map_err(error)?.to_rgba8();
        let (width, height) = image.dimensions();
        return Icon::from_rgba(image.into_raw(), width, height).map_err(error);
    }
    let mut bytes = Vec::with_capacity(4096);
    for y in 0..32i32 {
        for x in 0..32i32 {
            let mark = (8..13).contains(&x) && (7..25).contains(&y)
                || (8..24).contains(&x) && (20..25).contains(&y);
            let inside = (x * 2 - 31).pow(2) + (y * 2 - 31).pow(2) <= 31 * 31;
            bytes.extend_from_slice(if mark {
                &[255, 255, 255, 255]
            } else if inside {
                &[23, 104, 90, 255]
            } else {
                &[0, 0, 0, 0]
            });
        }
    }
    Icon::from_rgba(bytes, 32, 32).map_err(error)
}
impl Tray {
    pub(super) fn new(key: &str, req: &Value, handle: &DesktopHandle) -> Result<Self> {
        if TRAYS.lock().expect("tray routes").contains_key(key) {
            return Err(error("duplicate tray id"));
        }
        let items = Menu::read(req, key.into())?;
        let menu = NativeMenu::new();
        for item in &items.items {
            if item.separator {
                menu.append(&PredefinedMenuItem::separator())
                    .map_err(error)?;
            } else {
                menu.append(&MenuItem::with_id(
                    format!("{key}/{}", item.id),
                    &item.label,
                    !item.disabled,
                    None,
                ))
                .map_err(error)?;
            }
        }
        let mut builder = TrayIconBuilder::new()
            .with_id(key)
            .with_menu(Box::new(menu))
            .with_icon(icon(req)?);
        if let Some(label) = req["tooltip"].as_str() {
            builder = builder.with_tooltip(label)
        }
        let tray = builder.build().map_err(error)?;
        TRAYS
            .lock()
            .expect("tray routes")
            .insert(key.into(), handle.clone());
        Ok(Self {
            key: key.into(),
            _tray: tray,
        })
    }
}

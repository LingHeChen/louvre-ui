//! A window owns its local bindings. Only data and event senders are shared
//! with OS callbacks. Registration and teardown always run on the GPUI thread.
mod bar;
mod menu;
#[cfg(feature = "tray")]
mod tray;
use super::*;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use gpui::Keystroke;
pub(in crate::desktop) use menu::{Menu, Popup};
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex, Once},
};

type Route = (DesktopHandle, String);
static HOTKEYS: LazyLock<Mutex<HashMap<u32, Route>>> = LazyLock::new(Default::default);
static MENUS: LazyLock<Mutex<HashMap<String, DesktopHandle>>> = LazyLock::new(Default::default);
static TRAYS: LazyLock<Mutex<HashMap<String, DesktopHandle>>> = LazyLock::new(Default::default);

fn routes() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed
                && let Some((handle, key)) = HOTKEYS.lock().expect("hotkey table").get(&event.id)
            {
                handle.signal(json!({"kind":"shortcut","key":key}))
            }
        }));
        use tray_icon::menu::MenuEvent;
        MenuEvent::set_event_handler(Some(|event: MenuEvent| {
            let Some((key, action)) = event.id.0.split_once('/') else {
                return;
            };
            if let Some(handle) = MENUS.lock().expect("menu routes").get(key) {
                handle.signal(json!({"kind":"menu","key":key,"value":action}));
            } else if let Some(handle) = TRAYS.lock().expect("tray routes").get(key) {
                handle.signal(json!({"kind":"tray","key":key,"value":action}))
            }
        }));
        #[cfg(feature = "tray")]
        tray::events();
    });
}
struct Registered {
    manager: Rc<GlobalHotKeyManager>,
    hotkey: HotKey,
}
impl Drop for Registered {
    fn drop(&mut self) {
        HOTKEYS
            .lock()
            .expect("hotkey table")
            .remove(&self.hotkey.id());
        let _ = self.manager.unregister(self.hotkey);
    }
}
#[derive(Default)]
pub(super) struct Bindings {
    manager: Option<Rc<GlobalHotKeyManager>>,
    globals: HashMap<String, Registered>,
    local: HashMap<String, Keystroke>,
    #[cfg(feature = "tray")]
    icons: HashMap<String, tray::Tray>,
    menu: Option<bar::Bar>,
    context: Option<Menu>,
    popup: Option<Popup>,
}
fn key_name(chord: &str, global: bool) -> String {
    let mut chord = chord.to_ascii_lowercase();
    chord = chord.replace(
        "mod+",
        if global {
            "cmdorctrl+"
        } else if cfg!(target_os = "macos") {
            "cmd+"
        } else {
            "ctrl+"
        },
    );
    if !global {
        chord = chord.replace('+', "-")
    }
    chord
}
impl Bindings {
    pub(super) fn remove(&mut self, key: &str, cx: &mut Context<View>) {
        self.local.remove(key);
        self.globals.remove(key);
        #[cfg(feature = "tray")]
        self.icons.remove(key);
        if self.menu.as_ref().is_some_and(|m| m.key == key) {
            self.menu = None;
            cx.notify();
        }
        if self.context.as_ref().is_some_and(|m| m.key == key) {
            self.context = None;
        }
        if self.popup.as_ref().is_some_and(|m| m.menu.key == key) {
            self.popup = None;
            cx.notify();
        }
    }
    pub(super) fn install(
        &mut self,
        req: &Value,
        handle: &DesktopHandle,
        window: &mut Window,
        cx: &mut Context<View>,
    ) -> Result<Value> {
        let key = text(req, "key")?.to_owned();
        if key.is_empty() || key.len() > 128 || key.contains('/') {
            return Err(error("invalid binding id"));
        }
        #[cfg(feature = "tray")]
        let trays = self.icons.len();
        #[cfg(not(feature = "tray"))]
        let trays = 0;
        if self.local.len() + self.globals.len() + trays >= 64 {
            return Err(error("too many active bindings"));
        }
        match text(req, "op")? {
            "shortcut.register" if cfg!(louvre_cap = "shortcut") => {
                let chord = text(req, "chord")?;
                if req["global"].as_bool() == Some(true) {
                    routes();
                    let hotkey = key_name(chord, true).parse::<HotKey>().map_err(error)?;
                    if hotkey.mods.is_empty() {
                        return Err(error("a global shortcut needs a modifier"));
                    }
                    if HOTKEYS
                        .lock()
                        .expect("hotkey table")
                        .contains_key(&hotkey.id())
                    {
                        return Err(error("shortcut already registered"));
                    }
                    if self.manager.is_none() {
                        self.manager = Some(Rc::new(GlobalHotKeyManager::new().map_err(error)?))
                    }
                    let manager = self.manager.as_ref().unwrap().clone();
                    manager.register(hotkey).map_err(error)?;
                    HOTKEYS
                        .lock()
                        .expect("hotkey table")
                        .insert(hotkey.id(), (handle.clone(), key.clone()));
                    self.globals.insert(key, Registered { manager, hotkey });
                } else {
                    let stroke = Keystroke::parse(&key_name(chord, false)).map_err(error)?;
                    if self.local.values().any(|s| s == &stroke) {
                        return Err(error("shortcut already registered"));
                    }
                    self.local.insert(key, stroke);
                }
            }
            #[cfg(feature = "tray")]
            "tray.create" => {
                routes();
                let icon = tray::Tray::new(&key, req, handle)?;
                self.icons.insert(key, icon);
            }
            "menu.set" if cfg!(louvre_cap = "menu") => {
                let mut bar = bar::Bar::parse(req, key)?;
                // Windows can have only one subclass for this menu library.
                self.menu = None;
                bar.attach(window, handle)?;
                self.menu = Some(bar);
                cx.notify()
            }
            "menu.context" if cfg!(louvre_cap = "menu") => {
                self.context = Some(Menu::read(req, key)?);
            }
            "menu.popup" if cfg!(louvre_cap = "menu") => {
                let menu = Menu::read(req, key)?;
                if let Some(old) = self.popup.take() {
                    old.dismiss(handle);
                }
                self.popup = Some(Popup::new(menu, window, true));
                cx.notify()
            }
            _ => return Err(error("unsupported desktop operation")),
        }
        Ok(true.into())
    }
    fn local(&self, stroke: &Keystroke) -> Option<String> {
        self.local.iter().find_map(|(id, s)| {
            (s.modifiers == stroke.modifiers && s.key.eq_ignore_ascii_case(&stroke.key))
                .then(|| id.clone())
        })
    }
}
impl View {
    pub(crate) fn desktop_key(&mut self, stroke: &Keystroke, cx: &mut Context<View>) -> bool {
        if self.services.bindings.popup.is_some() {
            return self.menu_key(stroke, cx);
        }
        if let Some(key) = self.services.bindings.local(stroke) {
            self.signal(json!({"kind":"shortcut","key":key}), cx);
            true
        } else {
            false
        }
    }
}

//! System menu bars for AppKit and Win32. GPUI draws the same groups when
//! the window has no supported native menu host (Linux and secondary Macs).
use super::*;

pub(super) struct Bar {
    pub key: String,
    pub groups: Vec<(String, Menu)>,
    #[cfg(any(target_os = "macos", windows))]
    native: Option<native::Bar>,
}

impl Bar {
    pub(super) fn parse(req: &Value, key: String) -> Result<Self> {
        let groups = req["groups"]
            .as_array()
            .ok_or_else(|| error("expected menu groups"))?;
        if !(1..=16).contains(&groups.len()) {
            return Err(error("expected 1 to 16 menu groups"));
        }
        let mut names = std::collections::HashSet::new();
        let mut entries = Vec::new();
        for group in groups {
            let label = text(group, "label")?;
            if label.is_empty() || label.len() > 128 {
                return Err(error("invalid menu group title"));
            }
            let menu = Menu::read(group, key.clone())?;
            for item in &menu.items {
                if !item.separator && !names.insert(item.id.clone()) {
                    return Err(error("menu ids must be unique across groups"));
                }
            }
            entries.push((label.to_owned(), menu));
        }
        Ok(Self {
            key,
            groups: entries,
            #[cfg(any(target_os = "macos", windows))]
            native: None,
        })
    }
    pub(super) fn attach(&mut self, _window: &Window, _handle: &DesktopHandle) -> Result<()> {
        #[cfg(any(target_os = "macos", windows))]
        if !cfg!(test) && (!cfg!(target_os = "macos") || _handle.window_id() == "main") {
            self.native = Some(native::install(_window, _handle, self)?);
        }
        Ok(())
    }
    pub(super) fn visible_in_window(&self) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        if self.native.is_some() {
            return false;
        }
        true
    }
}

#[cfg(any(target_os = "macos", windows))]
mod native {
    use super::*;
    use tray_icon::menu::{Menu as NativeMenu, MenuItem, PredefinedMenuItem, Submenu};

    pub(super) struct Bar {
        key: String,
        _menu: NativeMenu,
    }
    impl Drop for Bar {
        fn drop(&mut self) {
            MENUS.lock().expect("menu routes").remove(&self.key);
            // The last muda Menu owns and detaches its HWND subclass or
            // clears its own NSApp menu when the native menu is dropped.
        }
    }
    pub(super) fn install(
        window: &Window,
        handle: &DesktopHandle,
        bar: &super::Bar,
    ) -> Result<Bar> {
        routes();
        let menu = NativeMenu::new();
        #[cfg(target_os = "macos")]
        {
            let _ = window;
            let app = Submenu::new("Application", true);
            app.append(&PredefinedMenuItem::hide(None)).map_err(error)?;
            app.append(&PredefinedMenuItem::separator())
                .map_err(error)?;
            app.append(&PredefinedMenuItem::quit(None)).map_err(error)?;
            menu.append(&app).map_err(error)?;
        }
        for (label, items) in &bar.groups {
            let group = Submenu::new(label, true);
            for item in &items.items {
                if item.separator {
                    group
                        .append(&PredefinedMenuItem::separator())
                        .map_err(error)?;
                } else {
                    group
                        .append(&MenuItem::with_id(
                            format!("{}/{}", bar.key, item.id),
                            &item.label,
                            !item.disabled,
                            None,
                        ))
                        .map_err(error)?;
                }
            }
            menu.append(&group).map_err(error)?;
        }
        #[cfg(target_os = "macos")]
        menu.init_for_nsapp();
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(window)
                .map_err(error)?
                .as_raw()
            else {
                return Err(error("window has no Win32 menu host"));
            };
            // SAFETY: this live HWND is owned by the current GPUI UI thread.
            // The binding and the subclass are dropped with this window.
            unsafe { menu.init_for_hwnd(raw.hwnd.get()).map_err(error)? };
            if !unsafe { menu.is_visible_on_hwnd(raw.hwnd.get()) } {
                return Err(error("failed to attach the Windows menu"));
            }
        }
        MENUS
            .lock()
            .expect("menu routes")
            .insert(bar.key.clone(), handle.clone());
        Ok(Bar {
            key: bar.key.clone(),
            _menu: menu,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_ids_are_unique_across_groups() {
        let mut req = json!({"groups":[
            {"label":"File","items":[{"id":"open","label":"Open"}]},
            {"label":"Edit","items":[{"id":"copy","label":"Copy"}]}
        ]});
        assert_eq!(Bar::parse(&req, "x".into()).unwrap().groups.len(), 2);
        req["groups"][1]["items"][0]["id"] = "open".into();
        assert!(Bar::parse(&req, "x".into()).is_err());
    }
}

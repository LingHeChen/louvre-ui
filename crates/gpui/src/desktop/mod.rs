//! Typed ownership at the GPUI boundary. Requests and replies are Send. Window
//! state, system menus, application runtimes and clipboard access stay on the UI thread.
mod bindings;
mod dialogs;
mod windows;
use super::{Context, Desktop, DesktopHandle, Error, Request, Result, Runtime, View, Window};
use louvre_ui::{Bundle, Cancellation, Completion};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap, path::Path, rc::Rc};

const TOPIC: &str = "std.desktop";
type WindowFactory = Box<dyn FnOnce(&Bundle, DesktopHandle) -> Result<Runtime> + Send>;
type Grant = Box<dyn Fn(&Path, bool) -> Result<()> + Send>;
pub struct DesktopCall {
    pub request: Value,
    pub token: Cancellation,
    pub done: Completion,
    pub create: Option<WindowFactory>,
    pub grant: Option<Grant>,
}
impl DesktopCall {
    pub fn new(request: Value, token: Cancellation, done: Completion) -> Self {
        Self {
            request,
            token,
            done,
            create: None,
            grant: None,
        }
    }
    fn fail(self, err: impl ToString) {
        self.done.finish(Err(error(err)))
    }
}
pub struct DesktopLease(DesktopHandle, String);
impl Drop for DesktopLease {
    fn drop(&mut self) {
        let _ = self
            .0
            .0
            .try_send(Request::Release(std::mem::take(&mut self.1)));
    }
}
impl DesktopHandle {
    pub fn quit(&self) -> Result<()> {
        self.0
            .try_send(Request::Quit)
            .map_err(|_| error("desktop queue unavailable"))
    }
    pub fn request(&self, call: DesktopCall) {
        if let Err(e) = self.enqueue(Request::Service(Box::new(call)))
            && let Request::Service(call) = e.into_inner()
        {
            call.fail("desktop queue unavailable")
        }
    }
    pub fn lease(&self, key: String) -> DesktopLease {
        DesktopLease(self.clone(), key)
    }
    fn signal(&self, value: Value) {
        let _ = self.enqueue(Request::Signal(value));
    }
}

pub(super) type Windows = Rc<RefCell<BTreeMap<String, (DesktopHandle, gpui::WindowHandle<View>)>>>;

/// A child keeps its own VM, entry point and window handle. The caller can
/// choose to close a stale child when retaining its old host would be unsafe.
type ApplyChild = dyn Fn(&mut Runtime, DesktopHandle) -> Result<Option<Error>>;
pub struct ChildRefresh {
    apply: Box<ApplyChild>,
    close_on_error: bool,
}
impl ChildRefresh {
    pub fn new(
        close_on_error: bool,
        apply: impl Fn(&mut Runtime, DesktopHandle) -> Result<Option<Error>> + 'static,
    ) -> Self {
        Self {
            apply: Box::new(apply),
            close_on_error,
        }
    }
}
pub(super) struct Services {
    pub title: Option<String>,
    pub applied_title: String,
    id: String,
    handle: DesktopHandle,
    windows: Windows,
    bindings: bindings::Bindings,
}
impl Services {
    pub(super) fn new(
        desktop: &Desktop,
        runtime: &Runtime,
        window: &mut Window,
        cx: &mut Context<View>,
    ) -> Self {
        let id = desktop.id.clone();
        let handle = desktop.handle();
        let windows = desktop.windows.clone();
        let native = gpui::WindowHandle::<View>::new(window.window_handle().window_id());
        windows
            .borrow_mut()
            .insert(id.clone(), (handle.clone(), native));
        if desktop.inspector || runtime.accepts_event(TOPIC) {
            cx.observe_window_bounds(window, |view, win, _| {
                view.services
                    .handle
                    .signal(json!({"kind":"resize","value":windows::info(&view.services,win)}));
            })
            .detach();
            cx.observe_window_activation(window, |view, win, _| {
                view.services
                    .handle
                    .signal(json!({"kind":"focus","value":win.is_window_active()}));
            })
            .detach();
            cx.observe_window_appearance(window, |view, win, _| {
                view.services
                    .handle
                    .signal(json!({"kind":"theme","value":windows::theme(win)}));
            })
            .detach();
        }
        Self {
            title: desktop.title.clone(),
            applied_title: desktop
                .title
                .clone()
                .unwrap_or_else(|| runtime.frame().title.clone()),
            id,
            handle,
            windows,
            bindings: Default::default(),
        }
    }
}
impl Drop for Services {
    fn drop(&mut self) {
        self.handle.0.close();
        let mut group = self.windows.borrow_mut();
        group.remove(&self.id);
        for (peer, _) in group.values() {
            peer.signal(json!({"kind":"closed","value":self.id}));
        }
    }
}
fn error(e: impl ToString) -> Error {
    Error::new(e.to_string())
}
fn text<'a>(req: &'a Value, key: &str) -> Result<&'a str> {
    req[key]
        .as_str()
        .filter(|s| s.len() <= 65536 && !s.contains('\0'))
        .ok_or_else(|| error(format!("invalid {key}")))
}
impl View {
    pub(super) fn finish_reload(
        &mut self,
        outcome: Result<Option<Error>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inspector.is_some() {
            self.reload_error = outcome.as_ref().err().map(ToString::to_string);
        }
        if outcome.is_ok() {
            if self.services.id == "main" {
                self.services.title = None;
            }
            let title = self
                .services
                .title
                .as_ref()
                .unwrap_or(&self.runtime.frame().title);
            if title != &self.services.applied_title {
                window.set_window_title(title);
                self.services.applied_title = title.clone();
            }
        }
        self.refresh(outcome.unwrap_or_else(Some), cx);
    }

    pub(super) fn refresh_children(&self, refresh: ChildRefresh, cx: &mut Context<Self>) {
        // Never borrow the registry over an update. A failed reload can
        // synchronously dispose the window and unregister its handle.
        let peers: Vec<_> = self
            .services
            .windows
            .borrow()
            .iter()
            .filter(|(id, _)| *id != &self.services.id)
            .map(|(_, entry)| entry.clone())
            .collect();
        for (handle, native) in peers {
            let _ = native.update(cx, |view, window, cx| {
                let result = (refresh.apply)(&mut view.runtime, handle);
                let close = refresh.close_on_error && result.is_err();
                view.finish_reload(result, window, cx);
                if close {
                    window.remove_window();
                }
            });
        }
    }

    pub(super) fn signal(&mut self, payload: Value, cx: &mut Context<Self>) {
        if !self.runtime.accepts_event(TOPIC) {
            return;
        }
        let result = self.runtime.emit(TOPIC, payload);
        if !matches!(result, Ok(0)) {
            self.refresh(result.err(), cx)
        }
    }
    pub(super) fn desktop_release(&mut self, key: &str, cx: &mut Context<Self>) {
        self.services.bindings.remove(key, cx);
    }
    pub(super) fn desktop_call(
        &mut self,
        mut call: DesktopCall,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if call.token.is_cancelled() {
            return;
        }
        let req = &call.request;
        let op = req["op"].as_str().unwrap_or("");
        if cfg!(louvre_cap = "window")
            && op.starts_with("window.")
            && op != "window.open"
            && let Some(id) = req.get("target").and_then(Value::as_str)
            && id != self.services.id
        {
            let target = self
                .services
                .windows
                .borrow()
                .get(id)
                .map(|(handle, _)| handle.clone());
            return if let Some(target) = target {
                target.request(call)
            } else {
                call.fail("window not found")
            };
        }
        if cfg!(louvre_cap = "dialog") && op.starts_with("dialog.") {
            return dialogs::show(call, window, cx);
        }
        let result = match op {
            "clipboard.read" if cfg!(louvre_cap = "clipboard") => {
                Ok(json!(cx.read_from_clipboard().and_then(|c| c.text())))
            }
            "clipboard.write" if cfg!(louvre_cap = "clipboard") => req["text"]
                .as_str()
                .filter(|s| s.len() <= 8 * 1024 * 1024 && !s.contains('\0'))
                .ok_or_else(|| error("invalid clipboard text"))
                .map(|s| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(s.into()));
                    Value::Bool(true)
                }),
            "shell.url" if cfg!(louvre_cap = "shell") => text(req, "url").map(|s| {
                cx.open_url(s);
                true.into()
            }),
            "shell.reveal" if cfg!(louvre_cap = "shell") => text(req, "path").map(|s| {
                cx.reveal_path(Path::new(s));
                true.into()
            }),
            "shell.open" if cfg!(louvre_cap = "shell") => text(req, "path").map(|s| {
                cx.open_with_system(Path::new(s));
                true.into()
            }),
            "screen.list" if cfg!(louvre_cap = "screen") => Ok(windows::displays(window, cx)),
            "system.theme" if cfg!(louvre_cap = "system") => Ok(windows::theme(window).into()),
            "window.open" if cfg!(louvre_cap = "window") => self.open(req, call.create.take(), cx),
            "window.post" if cfg!(louvre_cap = "window") => {
                self.signal(
                    json!({"kind":"message","value":req["data"],"from":req["from"]}),
                    cx,
                );
                Ok(true.into())
            }
            _ if cfg!(louvre_cap = "window") && op.starts_with("window.") => {
                self.services.window(req, op, window, cx)
            }
            _ => self
                .services
                .bindings
                .install(req, &self.services.handle, window, cx),
        };
        call.done.finish(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[gpui::test]
    fn context_menu_scopes_selection_cancellation_and_release(cx: &mut gpui::TestAppContext) {
        use gpui::{Modifiers, MouseButton, point, px};
        cx.update(crate::install_keys);
        let mut host = louvre_ui::Host::new();
        host.register_event(TOPIC).unwrap();
        let runtime = host
            .load(
                r#"
            local ui=require("ui")
            local value=ui.state("")
            require("host").listen("menu","std.desktop",function(e)
                if e.kind=="menu" then value:set(value:get()..(e.value or "!")) end
            end)
            return ui.Text{id="choice",text=value}
        "#,
            )
            .unwrap();
        let (view, cx) = cx.add_window_view(move |w, cx| View::new(runtime, Desktop::new(), w, cx));
        cx.update(|w,cx|view.update(cx,|v,cx|{
            v.services.bindings.install(&json!({"op":"menu.context","key":"test",
                "items":[{"disabled":true,"id":"a","label":"disabled"},{"separator":true},{"id":"b","label":"choose"}]}),
                &v.services.handle,w,cx).unwrap();
        }));
        cx.run_until_parked();
        for (keys, expected) in [("escape", ""), ("down enter", "b"), ("up enter", "bb")] {
            let at = point(px(75.), px(70.));
            cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
            cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
            cx.run_until_parked();
            cx.simulate_keystrokes(keys);
            cx.run_until_parked();
            cx.update(|_, cx| assert_eq!(view.read(cx).runtime.frame().root.text, expected));
        }
        cx.update(|_, cx| view.update(cx, |v, cx| v.desktop_release("test", cx)));
        cx.simulate_mouse_down(
            point(px(75.), px(70.)),
            MouseButton::Right,
            Modifiers::default(),
        );
        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(view.read(cx).runtime.frame().root.text, "bb"));
    }
    #[test]
    fn saturated_inbox_still_orders_teardown_and_quit() {
        let desktop = Desktop::new();
        let handle = desktop.handle();
        let lease = handle.lease("example".into());
        for _ in 0..96 {
            handle.signal(Value::Null);
        }
        assert_eq!(desktop.receiver.len(), 64);
        drop(lease);
        handle.quit().unwrap();
        for _ in 0..64 {
            assert!(matches!(
                desktop.receiver.try_recv(),
                Ok(Request::Signal(_))
            ));
        }
        assert!(matches!(desktop.receiver.try_recv(),Ok(Request::Release(id)) if id=="example"));
        assert!(matches!(desktop.receiver.try_recv(), Ok(Request::Quit)));
    }
}

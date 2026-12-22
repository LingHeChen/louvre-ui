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
        if let Err(e) = self.0.try_send(Request::Service(Box::new(call)))
            && let Request::Service(call) = e.into_inner()
        {
            call.fail("desktop queue unavailable")
        }
    }
    pub fn lease(&self, key: String) -> DesktopLease {
        DesktopLease(self.clone(), key)
    }
    fn signal(&self, value: Value) {
        let _ = self.0.try_send(Request::Signal(value));
    }
}

pub(super) type Windows = Rc<RefCell<BTreeMap<String, DesktopHandle>>>;
pub(super) struct Services {
    pub title: Option<String>,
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
        windows.borrow_mut().insert(id.clone(), handle.clone());
        if runtime.accepts_event(TOPIC) {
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
        for peer in group.values() {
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
        if op.starts_with("window.")
            && op != "window.open"
            && let Some(id) = req.get("target").and_then(Value::as_str)
            && id != self.services.id
        {
            let target = self.services.windows.borrow().get(id).cloned();
            return if let Some(target) = target {
                target.request(call)
            } else {
                call.fail("window not found")
            };
        }
        if op.starts_with("dialog.") {
            return dialogs::show(call, window, cx);
        }
        let result = match op {
            "clipboard.read" => Ok(json!(cx.read_from_clipboard().and_then(|c| c.text()))),
            "clipboard.write" => req["text"]
                .as_str()
                .filter(|s| s.len() <= 8 * 1024 * 1024 && !s.contains('\0'))
                .ok_or_else(|| error("invalid clipboard text"))
                .map(|s| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(s.into()));
                    Value::Bool(true)
                }),
            "shell.url" => text(req, "url").map(|s| {
                cx.open_url(s);
                true.into()
            }),
            "shell.reveal" => text(req, "path").map(|s| {
                cx.reveal_path(Path::new(s));
                true.into()
            }),
            "shell.open" => text(req, "path").map(|s| {
                cx.open_with_system(Path::new(s));
                true.into()
            }),
            "screen.list" => Ok(windows::displays(window, cx)),
            "system.theme" => Ok(windows::theme(window).into()),
            "window.open" => self.open(req, call.create.take(), cx),
            "window.post" => {
                self.signal(
                    json!({"kind":"message","value":req["data"],"from":req["from"]}),
                    cx,
                );
                Ok(true.into())
            }
            _ if op.starts_with("window.") => self.services.window(req, op, window, cx),
            _ => self
                .services
                .bindings
                .install(req, &self.services.handle, window, cx),
        };
        call.done.finish(result)
    }
}

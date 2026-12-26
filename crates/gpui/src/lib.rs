//! Native renderer for Louvre UI. All GPUI types are private to this crate.
mod accessibility;
mod animation;
mod controls;
mod desktop;
pub use desktop::{ChildRefresh, DesktopCall, DesktopLease};

/// Verify the linked GPUI crate itself when building a standalone runtime.
#[doc(hidden)]
pub fn compiled_renderers() -> &'static [&'static str] {
    &[
        #[cfg(louvre_cap = "canvas")]
        "canvas",
        #[cfg(louvre_cap = "grid")]
        "grid",
        #[cfg(louvre_cap = "image")]
        "image",
    ]
}

mod images;
mod input;
mod inspector;
mod label;
mod render;
#[cfg(louvre_cap = "grid")]
mod table;

#[cfg(louvre_cap = "canvas")]
use animation::paint;
use animation::{advance_local, animation_active_local, animation_value};
#[cfg(louvre_cap = "canvas")]
use gpui::PathBuilder;
#[cfg(louvre_cap = "image")]
use gpui::img;
use gpui::{
    AnyElement, App, Application, Bounds, BoxShadow, Context, FontWeight, IntoElement, Render,
    SharedString, Window, WindowBounds, WindowOptions, canvas, div, fill, linear_color_stop,
    linear_gradient, point, prelude::*, px, rgb, rgba, size,
};
use louvre_ui::{Clock, Error, Event, Frame, Node, Renderer, Result, Runtime, Style};
use render::ComponentView;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    time::Instant,
};

#[derive(Default, Clone)]
struct Resources {
    images: Rc<images::Images>,
    labels: label::Cache,
    bounds: accessibility::Geometry,
}

type UpdateResult = Result<(Option<Error>, Option<ChildRefresh>)>;
type Update = Box<dyn FnOnce(&mut Runtime) -> UpdateResult + Send>;

enum Request {
    Update(Update),
    Accessible(accesskit::ActionRequest),
    Activate,
    Quit,
    Service(Box<DesktopCall>),
    Release(String),
    Signal(serde_json::Value),
}

/// A host may replace an open window's application without re-entering GPUI.
#[derive(Clone)]
pub struct DesktopHandle(async_channel::Sender<Request>, String);
impl DesktopHandle {
    // Close and lease release share the ordered inbox with other requests,
    // but must still be delivered when a busy window reaches its soft limit.
    fn enqueue(
        &self,
        event: Request,
    ) -> std::result::Result<(), async_channel::TrySendError<Request>> {
        if self.0.len() >= 64 {
            return Err(async_channel::TrySendError::Full(event));
        }
        self.0.try_send(event)
    }
    pub fn window_id(&self) -> &str {
        &self.1
    }
    pub fn reload(&self, source: impl Into<String>) -> Result<()> {
        let source = source.into();
        self.update(move |runtime| runtime.reload(&source))
    }

    pub fn is_closed(&self) -> bool {
        self.0.is_closed()
    }

    /// Queue a host operation on the UI thread. Only the closure crosses
    /// threads. Its result is displayed in the window and the diagnostic log.
    pub fn update(
        &self,
        apply: impl FnOnce(&mut Runtime) -> Result<Option<Error>> + Send + 'static,
    ) -> Result<()> {
        self.update_project(move |app| apply(app).map(|warning| (warning, None)))
    }

    /// Commit the main runtime first. Only a successful change may update
    /// other open windows. All updates run on the same UI turn.
    pub fn update_project(
        &self,
        apply: impl FnOnce(&mut Runtime) -> Result<(Option<Error>, Option<ChildRefresh>)>
        + Send
        + 'static,
    ) -> Result<()> {
        self.enqueue(Request::Update(Box::new(apply)))
            .map_err(|_| Error::new("desktop queue unavailable"))
    }
}

pub struct Desktop {
    id: String,
    windows: desktop::Windows,
    title: Option<String>,
    images: images::Images,
    inspector: bool,
    sender: async_channel::Sender<Request>,
    receiver: async_channel::Receiver<Request>,
}
impl Default for Desktop {
    fn default() -> Self {
        Self::new()
    }
}
impl Desktop {
    pub fn new() -> Self {
        let (sender, receiver) = async_channel::unbounded();
        Self {
            id: "main".into(),
            windows: Default::default(),
            title: None,
            sender,
            receiver,
            inspector: false,
            images: images::Images::default(),
        }
    }
    /// Reserve Cmd/Ctrl+Shift+I for the live tree inspector.
    pub fn with_inspector(mut self) -> Self {
        self.inspector = true;
        self
    }

    pub fn handle(&self) -> DesktopHandle {
        DesktopHandle(self.sender.clone(), self.id.clone())
    }
    pub fn run(self, runtime: Runtime) -> Result<()> {
        let error = Rc::new(RefCell::new(None));
        let failed = error.clone();
        Application::new().run(move |cx| {
            install_keys(cx);
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let bounds = Bounds::centered(
                None,
                size(px(runtime.frame().width), px(runtime.frame().height)),
                cx,
            );
            let result = cx.open_window(
                WindowOptions {
                    // The Windows accessibility adapter must attach before visibility.
                    show: !cfg!(target_os = "windows"),
                    focus: !cfg!(target_os = "windows"),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                move |window, cx| {
                    window.set_window_title(&runtime.frame().title);
                    let view = cx.new(|cx| View::new(runtime, self, window, cx));
                    #[cfg(target_os = "windows")]
                    window.activate_window();
                    view
                },
            );
            if let Err(err) = result {
                failed.replace(Some(Error::new(err.to_string())));
                cx.quit();
            } else {
                cx.activate(true);
            }
        });
        error.take().map_or(Ok(()), Err)
    }
}

pub fn run(runtime: Runtime) -> Result<()> {
    Desktop::new().run(runtime)
}

fn install_keys(cx: &mut App) {
    cx.intercept_keystrokes(|event, window, cx| {
        let Some(Some(root)) = window.root::<View>() else {
            return;
        };
        let stroke = &event.keystroke;
        let m = stroke.modifiers;
        if (stroke.key == "tab" || m.platform || m.control)
            && root.read(cx).root.read(cx).composing(window, cx)
        {
            // A platform may forward an unhandled composition key back to
            // GPUI. Do not traverse focus or turn Tab into a literal edit.
            cx.stop_propagation();
            return;
        }
        if !root.read(cx).root.read(cx).composing(window, cx)
            && root.update(cx, |view, cx| view.desktop_key(stroke, cx))
        {
            cx.stop_propagation();
            return;
        }
        if stroke.key == "tab" && !m.platform && !m.control && !m.alt && !m.function {
            if m.shift {
                window.focus_prev();
            } else {
                window.focus_next();
            }
            cx.stop_propagation();
            return;
        }
        let primary = if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control
        };
        if primary && !m.alt && !m.function {
            if m.shift && stroke.key.eq_ignore_ascii_case("i") && root.read(cx).inspector.is_some()
            {
                root.update(cx, |view, cx| {
                    let inspector = view.inspector.as_mut().unwrap();
                    inspector.open = !inspector.open;
                    cx.notify();
                });
                cx.stop_propagation();
                return;
            }
            let chord = format!("mod+{}{}", if m.shift { "shift+" } else { "" }, stroke.key);
            let target = root
                .read(cx)
                .runtime
                .frame()
                .shortcut(&chord)
                .map(str::to_owned);
            if let Some(id) = target {
                root.update(cx, |view, cx| view.dispatch(&id, Event::Press, cx));
                cx.stop_propagation();
            }
        }
    })
    .detach();
}

struct View {
    services: desktop::Services,
    runtime: Runtime,
    root: gpui::Entity<ComponentView>,
    scope: u64,
    error: Option<String>,
    reload_error: Option<String>,
    accessibility: accessibility::Bridge,
    autofocus: bool,
    inspector: Option<inspector::Inspector>,
}

struct Surface<'a, 'b> {
    root: &'a mut gpui::Entity<ComponentView>,
    scope: &'a mut u64,
    cx: &'a mut Context<'b, View>,
}
impl Renderer for Surface<'_, '_> {
    type Output = bool;
    fn present(&mut self, frame: &Frame) -> bool {
        if *self.scope != frame.scope || !ComponentView::matches(self.root, &frame.root, self.cx) {
            *self.scope = frame.scope;
            let images = self.root.read(self.cx).resources.images.clone();
            *self.root = ComponentView::mount(
                self.cx.weak_entity(),
                frame.root.clone(),
                Resources {
                    images,
                    ..Default::default()
                },
                self.cx,
            );
            self.cx.notify();
            true
        } else {
            let mounted = self.root.read(self.cx);
            mounted.resources.bounds.retain(&mounted.node, &frame.root);
            ComponentView::sync(self.root, &frame.root, self.cx);
            false
        }
    }
}

impl View {
    fn new(
        runtime: Runtime,
        desktop: Desktop,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let services = desktop::Services::new(&desktop, &runtime, window, cx);
        let accessibility = accessibility::Bridge::new(window, desktop.handle());
        let root = ComponentView::mount(
            cx.weak_entity(),
            runtime.frame().root.clone(),
            Resources {
                images: Rc::new(desktop.images),
                ..Default::default()
            },
            cx,
        );
        let scope = runtime.frame().scope;
        let updates = runtime.updates();
        cx.spawn_in(window, async move |view, cx| {
            while updates.changed().await {
                if cx
                    .update(|_, cx| {
                        view.update(cx, |this, cx| {
                            let result = this.runtime.poll();
                            this.refresh(result.err(), cx);
                        })
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let requests = desktop.receiver;
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(request) = requests.recv().await {
                if cx
                    .update(|window, cx| {
                        view.update(cx, |this, cx| match request {
                            Request::Update(apply) => {
                                let result = apply(&mut this.runtime);
                                let (outcome, refresh) = match result {
                                    Ok((warning, refresh)) => (Ok(warning), refresh),
                                    Err(error) => (Err(error), None),
                                };
                                this.finish_reload(outcome, window, cx);
                                if let Some(refresh) = refresh {
                                    this.refresh_children(refresh, cx);
                                }
                            }
                            Request::Quit => cx.quit(),
                            Request::Service(call) => this.desktop_call(*call, window, cx),
                            Request::Release(id) => this.desktop_release(&id, cx),
                            Request::Signal(payload) => this.signal(payload, cx),
                            Request::Activate => cx.notify(),
                            Request::Accessible(request) => this.accessible(request, window, cx),
                        })
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            root,
            services,
            runtime,
            scope,
            accessibility,
            error: None,
            reload_error: None,
            autofocus: true,
            inspector: desktop.inspector.then(inspector::Inspector::default),
        }
    }

    fn refresh(&mut self, error: Option<Error>, cx: &mut Context<Self>) {
        let previous = self.error.take();
        self.error = error
            .map(|e| e.to_string())
            .or_else(|| self.reload_error.clone());
        if self.runtime.render(&mut Surface {
            root: &mut self.root,
            scope: &mut self.scope,
            cx,
        }) {
            self.autofocus = true;
        }
        if self
            .inspector
            .as_ref()
            .is_some_and(|inspector| inspector.open)
        {
            cx.notify();
        }
        if previous != self.error {
            if let Some(msg) = &self.error {
                eprintln!("UI: {msg}");
            }
            cx.notify();
        }
    }

    fn dispatch(&mut self, id: &str, event: Event, cx: &mut Context<Self>) {
        let result = self.runtime.dispatch(id, event);
        self.refresh(result.err(), cx);
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.runtime.frame();
        let title = self.services.title.as_deref().unwrap_or(&frame.title);
        if self.services.applied_title != title {
            window.set_window_title(title);
            self.services.applied_title = title.into();
        }
        if std::mem::take(&mut self.autofocus) {
            let mut preferred = None;
            frame.root.walk(&mut |n| {
                if n.autofocus && n.focusable() && preferred.is_none() {
                    preferred = Some(n.id.clone());
                }
            });
            if let Some(id) = preferred {
                let root = self.root.downgrade();
                window.on_next_frame(move |window, cx| {
                    if let Some(root) = root.upgrade()
                        && let Some(handle) = root.read(cx).handle(&id, cx)
                    {
                        window.focus(&handle);
                    }
                });
            }
        }
        let view = cx.weak_entity();
        div()
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(rgb(0xf4f6fa))
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(Self::context_menu))
            .children(self.menu_bar(window, cx))
            .child(render::Slot::root(self.root.clone()))
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, cx| {
                        let _ = view.update(cx, |this, cx| {
                            this.accessibility.update(
                                this.runtime.frame(),
                                this.root.read(cx),
                                window,
                                cx,
                            );
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(self.popup(window, cx))
            .when_some(
                self.inspector.as_ref().filter(|i| i.open),
                |el, inspector| el.child(inspector.render(self, window, cx)),
            )
            .when_some(self.error.as_ref(), |el, msg| {
                el.child(
                    div()
                        .absolute()
                        .left_3()
                        .right_3()
                        .bottom_3()
                        .p_3()
                        .rounded_md()
                        .bg(rgb(0x8c2034))
                        .text_color(rgb(0xffffff))
                        .text_sm()
                        .flex()
                        .gap_3()
                        .occlude()
                        .child(
                            div()
                                .id("ui-diagnostic")
                                .flex_1()
                                .min_w_0()
                                .max_h(px(116.))
                                .overflow_y_scroll()
                                .child(msg.clone()),
                        )
                        .child(
                            div()
                                .id("dismiss-ui-diagnostic")
                                .cursor_pointer()
                                .rounded_md()
                                .px_2()
                                .hover(|s| s.bg(rgb(0x6d1929)))
                                .child("关闭")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.error = None;
                                    view.reload_error = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod tests;

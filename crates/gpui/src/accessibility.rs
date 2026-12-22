//! Retain actual GPUI prepaint bounds, including scrolled and cached elements.
//! AccessKit requests are queued onto the same UI thread as mouse events.
mod text;
use super::*;
use accesskit::{Action, ActionData, ActionRequest, NodeId, Role, Tree, TreeUpdate};
use gpui::{Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels};
use louvre_ui::{Action as UiAction, Role as UiRole, Row, Rows};
use std::collections::HashSet;

#[derive(Clone, Default)]
pub(super) struct Geometry {
    pub(super) rects: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    rows: Rc<RefCell<HashMap<String, VisibleRows>>>,
    editors: Rc<RefCell<HashMap<String, gpui::WeakEntity<input::TextInput>>>>,
    #[cfg(test)]
    pub(super) paints: Rc<RefCell<HashMap<String, usize>>>,
}

// Store the same rows the list just painted. An accessibility update must
// never enumerate the entire source or call its reader a second time.
struct VisibleRows {
    source: Rows,
    items: Vec<(usize, Row, Bounds<Pixels>)>,
}

impl Geometry {
    pub(super) fn register(&self, id: &str, input: &gpui::Entity<input::TextInput>) {
        self.editors
            .borrow_mut()
            .insert(id.to_owned(), input.downgrade());
    }
    fn editor(&self, id: &str) -> Option<gpui::Entity<input::TextInput>> {
        self.editors.borrow().get(id)?.upgrade()
    }

    pub(super) fn track(&self, id: &str, element: AnyElement) -> AnyElement {
        Tracked {
            geometry: self.clone(),
            id: id.to_owned(),
            element,
        }
        .into_any_element()
    }
    pub(super) fn record(&self, id: &str, bounds: Bounds<Pixels>) {
        let mut map = self.rects.borrow_mut();
        if let Some(rect) = map.get_mut(id) {
            *rect = bounds;
        } else {
            map.insert(id.to_owned(), bounds);
        }
    }
    pub(super) fn record_row(
        &self,
        id: &str,
        source: &Rows,
        index: usize,
        row: Row,
        bounds: Bounds<Pixels>,
    ) {
        if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
            return;
        }
        let mut rows = self.rows.borrow_mut();
        let list = rows.entry(id.to_owned()).or_insert_with(|| VisibleRows {
            source: source.clone(),
            items: Vec::new(),
        });
        list.items.push((index, row, bounds));
    }
    pub(super) fn retain(&self, old: &Rc<Node>, root: &Rc<Node>) {
        fn same_ids(a: &Rc<Node>, b: &Rc<Node>) -> bool {
            Rc::ptr_eq(a, b)
                || (a.id == b.id
                    && a.children.len() == b.children.len()
                    && a.children
                        .iter()
                        .zip(&b.children)
                        .all(|(x, y)| same_ids(x, y)))
        }
        if same_ids(old, root) {
            return;
        }
        let mut live = HashSet::new();
        root.walk(&mut |n| {
            live.insert(n.id.as_str());
        });
        self.rects
            .borrow_mut()
            .retain(|id, _| live.contains(id.as_str()));
        self.rows
            .borrow_mut()
            .retain(|id, _| live.contains(id.as_str()));
        self.editors
            .borrow_mut()
            .retain(|id, _| live.contains(id.as_str()));
    }
}

struct Tracked {
    id: String,
    geometry: Geometry,
    element: AnyElement,
}

impl IntoElement for Tracked {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl Element for Tracked {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.element.request_layout(window, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.geometry.record(&self.id, bounds);
        self.element.prepaint(window, cx);
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // This hook runs only on actual repaint. Cached siblings keep the
        // rows and bounds of the last painted frame.
        self.geometry.rows.borrow_mut().remove(&self.id);
        #[cfg(test)]
        {
            *self
                .geometry
                .paints
                .borrow_mut()
                .entry(self.id.clone())
                .or_default() += 1;
        }
        self.element.paint(window, cx);
    }
}

struct RowTarget {
    table: String,
    index: usize,
    key: String,
    source: Rows,
}

fn physical(b: &Bounds<Pixels>, scale: f64) -> accesskit::Rect {
    let scaled = |n: Pixels| f64::from(f32::from(n)) * scale;
    accesskit::Rect {
        x0: scaled(b.left()),
        y0: scaled(b.top()),
        x1: scaled(b.right()),
        y1: scaled(b.bottom()),
    }
}

#[derive(Default)]
struct TreeState {
    rows: HashMap<NodeId, RowTarget>,
    documents: HashMap<NodeId, text::Document>,
    ids: HashMap<String, NodeId>,
    next: u64,
    scope: u64,
}

impl TreeState {
    fn build(
        &mut self,
        frame: &Frame,
        geometry: &Geometry,
        focused: Option<String>,
        scale: f32,
        cx: &App,
    ) -> TreeUpdate {
        let mut nodes = Vec::new();
        let mut window = accesskit::Node::new(Role::Window);
        window.set_label(frame.title.clone());
        let root = NodeId(0);
        let mut focus = root;
        let scale = f64::from(scale);
        if self.scope != frame.scope {
            self.ids.clear();
            self.rows.clear();
            self.documents.clear();
            self.scope = frame.scope;
        }
        let mut old = std::mem::take(&mut self.ids);
        let mut old_documents = std::mem::take(&mut self.documents);
        let mut old_rows: HashMap<_, _> = self
            .rows
            .drain()
            .map(|(id, row)| ((row.table, row.key), id))
            .collect();
        let bounds = geometry.rects.borrow();
        let visible = geometry.rows.borrow();
        frame.root.walk(&mut |n| {
            let sem = n.semantics();
            let role = match sem.role {
                UiRole::Label => Role::Label,
                UiRole::Button => Role::Button,
                UiRole::Image => Role::Image,
                UiRole::CheckBox => Role::CheckBox,
                UiRole::Switch => Role::Switch,
                UiRole::Tab => Role::Tab,
                UiRole::TextInput => Role::TextInput,
                UiRole::MultilineTextInput => Role::MultilineTextInput,
                UiRole::Progress => Role::ProgressIndicator,
                UiRole::Slider => Role::Slider,
                UiRole::List => Role::ListBox,
                UiRole::Table => Role::Table,
                _ if !n.label.is_empty() => Role::Group,
                _ => return,
            };
            let id = old.remove(&n.id).unwrap_or_else(|| {
                self.next += 1;
                NodeId(self.next)
            });
            self.ids.insert(n.id.clone(), id);
            if focused.as_deref() == Some(&n.id) {
                focus = id;
            }
            let mut node = accesskit::Node::new(role);
            if role == Role::Label {
                node.set_value(sem.label);
            } else if !sem.label.is_empty() {
                node.set_label(sem.label);
            }
            if let Some(value) = sem.value {
                node.set_value(value);
            }
            if n.kind == "Input"
                && !n.disabled
                && let Some(editor) = geometry.editor(&n.id)
            {
                let input = editor.read(cx);
                if let Some(doc) =
                    text::Document::capture(input, old_documents.remove(&id), &mut self.next)
                {
                    doc.append(input, &mut node, &mut nodes, scale);
                    self.documents.insert(id, doc);
                }
            }
            if let Some(value) = sem.checked {
                if role == Role::Tab {
                    node.set_selected(value);
                } else {
                    node.set_toggled(if value {
                        accesskit::Toggled::True
                    } else {
                        accesskit::Toggled::False
                    });
                }
            }
            if sem.disabled {
                node.set_disabled();
            }
            if let Some(grid) = &n.grid {
                let list = role == Role::ListBox;
                if list {
                    node.set_size_of_set(grid.source.len());
                } else {
                    node.set_row_count(grid.source.len());
                    node.set_column_count(grid.columns.len());
                }
                if let Some(rows) = visible.get(&n.id).filter(|v| v.source == grid.source) {
                    for (index, row, b) in &rows.items {
                        let row_id = old_rows
                            .remove(&(n.id.clone(), row.key.clone()))
                            .unwrap_or_else(|| {
                                self.next += 1;
                                NodeId(self.next)
                            });
                        let mut child = accesskit::Node::new(if list {
                            Role::ListBoxOption
                        } else {
                            Role::Row
                        });
                        if list {
                            child.set_position_in_set(index + 1);
                        } else {
                            child.set_row_index(*index);
                        }
                        let shown = row.cells.len().min(grid.columns.len());
                        child.set_label(row.cells[..shown].join(" · "));
                        child.set_selected(grid.selected == Some(*index));
                        child.set_bounds(physical(b, scale));
                        if n.disabled {
                            child.set_disabled();
                        } else {
                            child.add_action(Action::Click);
                        }
                        self.rows.insert(
                            row_id,
                            RowTarget {
                                table: n.id.clone(),
                                source: grid.source.clone(),
                                index: *index,
                                key: row.key.clone(),
                            },
                        );
                        node.push_child(row_id);
                        nodes.push((row_id, child));
                    }
                }
            }
            if matches!(role, Role::Slider | Role::ProgressIndicator) {
                node.set_numeric_value(n.value.into());
                node.set_min_numeric_value(n.min.into());
                node.set_max_numeric_value(n.max.into());
                node.set_numeric_value_step(f64::from(n.max - n.min) / 100.);
            }
            for action in sem.actions {
                node.add_action(match action {
                    UiAction::Focus => Action::Focus,
                    UiAction::Press => Action::Click,
                    UiAction::Increment => Action::Increment,
                    UiAction::Decrement => Action::Decrement,
                    UiAction::SetValue => Action::SetValue,
                    _ => continue,
                });
            }
            if let Some(b) = bounds.get(&n.id) {
                node.set_bounds(physical(b, scale));
            }
            window.push_child(id);
            nodes.push((id, node));
        });
        nodes.push((root, window));
        TreeUpdate {
            nodes,
            tree: Some(Tree::new(root)),
            focus,
        }
    }
}

struct Handler(async_channel::Sender<Request>);
impl accesskit::ActivationHandler for Handler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let _ = self.0.try_send(Request::Activate);
        None
    }
}
impl accesskit::ActionHandler for Handler {
    fn do_action(&mut self, action: ActionRequest) {
        let _ = self.0.try_send(Request::Accessible(action));
    }
}

pub(super) struct Bridge {
    state: TreeState,
    #[cfg(target_os = "macos")]
    adapter: Option<accesskit_macos::SubclassingAdapter>,
    #[cfg(target_os = "windows")]
    adapter: Option<accesskit_windows::SubclassingAdapter>,
}

impl Bridge {
    pub(super) fn new(window: &Window, sender: async_channel::Sender<Request>) -> Self {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        // TestWindow deliberately has no OS view.
        let adapter = if cfg!(test) {
            None
        } else {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
                #[cfg(target_os = "windows")]
                Ok(RawWindowHandle::Win32(handle)) => {
                    Some(accesskit_windows::SubclassingAdapter::new(
                        accesskit_windows::HWND(handle.hwnd.get() as *mut std::ffi::c_void),
                        Handler(sender.clone()),
                        Handler(sender),
                    ))
                }
                #[cfg(target_os = "macos")]
                Ok(RawWindowHandle::AppKit(handle)) => {
                    // SAFETY: GPUI supplies this live NSView on the main thread.
                    // The adapter retains it and is dropped with the window's View.
                    Some(unsafe {
                        accesskit_macos::SubclassingAdapter::new(
                            handle.ns_view.as_ptr(),
                            Handler(sender.clone()),
                            Handler(sender),
                        )
                    })
                }
                _ => None,
            }
        };
        Self {
            state: TreeState::default(),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            adapter,
        }
    }
    pub(super) fn update(
        &mut self,
        frame: &Frame,
        root: &ComponentView,
        window: &Window,
        cx: &App,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(adapter) = self.adapter.as_mut() {
            if let Some(events) = adapter.update_if_active(|| {
                self.state.build(
                    frame,
                    &root.resources.bounds,
                    root.focused(window, cx),
                    window.scale_factor(),
                    cx,
                )
            }) {
                events.raise();
            }
            #[cfg(target_os = "macos")]
            if let Some(events) = adapter.update_view_focus_state(window.is_window_active()) {
                events.raise();
            }
        }
    }
}

impl View {
    pub(super) fn accessible(
        &mut self,
        request: ActionRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.accessibility.state.scope != self.runtime.frame().scope {
            return;
        }
        if let Some(row) = self.accessibility.state.rows.get(&request.target) {
            let id = row.table.clone();
            if request.action == Action::Click
                && self
                    .runtime
                    .frame()
                    .find(&id)
                    .filter(|node| node.focusable())
                    .and_then(|n| n.grid.as_ref())
                    .is_some_and(|g| g.source == row.source)
            {
                let event = Event::Row {
                    index: row.index,
                    key: row.key.clone(),
                };
                if let Some(handle) = self.root.read(cx).handle(&id, cx) {
                    window.focus(&handle);
                }
                self.dispatch(&id, event, cx);
            }
            return;
        }
        let Some(id) = self
            .accessibility
            .state
            .ids
            .iter()
            .find_map(|(id, &n)| (n == request.target).then(|| id.clone()))
        else {
            return;
        };
        let Some(node) = self.runtime.frame().find(&id).filter(|n| n.focusable()) else {
            return;
        };
        let event = match (request.action, request.data) {
            (Action::Focus, _) => {
                if let Some(h) = self.root.read(cx).handle(&id, cx) {
                    window.focus(&h);
                }
                None
            }
            (Action::Click, _) if node.is_button() => Some(Event::Press),
            (Action::Increment, _) => node.key_event("right"),
            (Action::Decrement, _) => node.key_event("left"),
            (Action::SetTextSelection, Some(ActionData::SetTextSelection(range)))
                if node.kind == "Input" =>
            {
                if let Some(doc) = self.accessibility.state.documents.get(&request.target)
                    && let Some(editor) = self.root.read(cx).resources.bounds.editor(&id)
                    && let Some((anchor, focus)) = doc.selection(editor.read(cx), range)
                {
                    editor.update(cx, |input, cx| {
                        input.set_selection(anchor, focus, window, cx)
                    });
                }
                None
            }
            (Action::SetValue, Some(ActionData::Value(s))) if node.kind == "Input" => {
                Some(Event::Text(s.into()))
            }
            (Action::SetValue, Some(ActionData::NumericValue(n))) if node.kind == "Slider" => {
                Some(Event::Value(n as f32))
            }
            _ => None,
        };
        if let Some(event) = event {
            self.dispatch(&id, event, cx);
        }
    }
}

#[cfg(test)]
mod tests;

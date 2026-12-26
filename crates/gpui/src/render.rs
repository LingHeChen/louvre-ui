//! Mounted view hierarchy. Containers compose independent GPUI views, never
//! nest AnyView::cached inside another cached view (GPUI refreshes descendants
//! on such a miss). A snapshot pointer match stops reconciliation at that edge.
mod measure;
use super::*;
use gpui::{
    AnyView, Element, ElementId, Entity, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    Size, StyleRefinement, WeakEntity,
};
use measure::Measurement;
use std::cell::OnceCell;

type Surface = Entity<ComponentView>;
type Rect = Bounds<Pixels>;

#[derive(Clone, Copy, Default)]
pub(super) enum Placement {
    #[default]
    Flow,
    // GPUI lays out a cached view as a separate root. Its margin and offset
    // have already been applied by the surrounding layout.
    Content(Size<Pixels>),
}

#[derive(Default)]
struct Geometry {
    last: Cell<Option<Rect>>,
    dirty: Cell<bool>,
    check_text: Cell<bool>,
    placement: Cell<Placement>,
    inherited_opacity: Cell<f32>,
    environment: RefCell<Option<Environment>>,
}

#[derive(PartialEq)]
struct Environment {
    size: Size<Pixels>,
    scale: f32,
    rem: Pixels,
    text: gpui::TextStyle,
}

pub(super) struct ComponentView {
    pub(super) parent: WeakEntity<View>,
    pub(super) node: Rc<Node>,
    pub(super) children: Vec<Surface>,
    shell: Option<Rc<gpui::Style>>,
    measurement: OnceCell<Option<Rc<Measurement>>>,
    geometry: Geometry,
    pub(super) clocks: HashMap<String, Clock>,
    pub(super) tables: HashMap<String, gpui::UniformListScrollHandle>,
    pub(super) resources: Resources,
    pub(super) inputs: HashMap<String, Entity<input::TextInput>>,
    pub(super) hover: HashMap<String, (f32, bool)>,
    pub(super) pressed: Option<String>,
    pub(super) focus: HashMap<String, gpui::FocusHandle>,
    pub(super) last: Instant,
}

pub(super) trait RenderNode {
    fn flow_style(&self) -> gpui::Style;
    fn shell(&self) -> Option<Rc<gpui::Style>>;
    fn identity(&self) -> (bool, &str);
    fn same_view(&self, new: &Node) -> bool;
    fn fixed(&self) -> bool;
    fn moves(&self) -> bool;
    fn cached_content(&self) -> bool;
    fn layout_style_eq(&self, other: &Self) -> bool;
    fn same_content_layout(&self, other: &Self) -> bool;
    fn same_outer_layout(&self, other: &Self, inner_changed: bool) -> bool;
}
impl RenderNode for Node {
    fn flow_style(&self) -> gpui::Style {
        use gpui::Refineable;
        let mut frame = controls::frame(self, Placement::Flow, &HashMap::new());
        let mut style = gpui::Style::default();
        style.refine(frame.style());
        style
    }
    fn shell(&self) -> Option<Rc<gpui::Style>> {
        // These containers have no event state or scroll offsets. Compile their
        // style once, then let Slot lay out and paint the children directly.
        if self.kind != "Div"
            || self.slot
            || !self.has_slots
            || self.style.scroll
            || self.style.opacity != 1.
            || self.animation.is_some()
        {
            return None;
        }
        Some(Rc::new(self.flow_style()))
    }

    fn identity(&self) -> (bool, &str) {
        self.component_keys
            .first()
            .map_or((false, &self.id), |key| (true, key))
    }
    fn same_view(&self, new: &Node) -> bool {
        self.identity() == new.identity()
            && self.kind == new.kind
            && self.component_keys == new.component_keys
            && self.has_slots == new.has_slots
            && self.slot == new.slot
    }
    fn fixed(&self) -> bool {
        // With an undersized border box, Taffy expands the box to its
        // padding and border. Let native layout determine that extent.
        let inset = 2. * (self.style.padding.max(0.) + self.style.border.max(0.));
        !self.style.grow
            && self.style.width.is_some_and(|w| w >= inset)
            && self.style.height.is_some_and(|h| h >= inset)
    }
    fn moves(&self) -> bool {
        self.animation
            .as_ref()
            .is_some_and(|a| a.property == "translate_y")
    }
    fn cached_content(&self) -> bool {
        !self.has_slots && !self.moves()
    }
    fn layout_style_eq(&self, other: &Self) -> bool {
        let (s, t) = (&self.style, &other.style);
        self.kind == other.kind
            && s.width == t.width
            && s.height == t.height
            && s.auto_width == t.auto_width
            && s.wrap == t.wrap
            && s.end == t.end
            && s.margin == t.margin
            && s.grow == t.grow
            && s.absolute == t.absolute
            && s.left == t.left
            && s.top == t.top
            && s.padding == t.padding
            && s.gap == t.gap
            && s.border == t.border
            && s.font == t.font
            && s.weight == t.weight
            && s.row == t.row
            && s.center == t.center
            && s.justify_center == t.justify_center
            && s.between == t.between
            && s.scroll == t.scroll
            && self.moves() == other.moves()
    }
    // Within a single mounted view, only a change to intrinsic measurements
    // needs to propagate to an auto-sized ancestor. Paint, handlers and the
    // contents of a fixed-size button cannot change that button's outer box.
    fn same_content_layout(&self, other: &Self) -> bool {
        self.layout_style_eq(other)
            && match self.kind.as_str() {
                "Table" | "VirtualList" => true,
                "Input" => {
                    self.disabled == other.disabled && (!self.disabled || self.text == other.text)
                }
                "Checkbox" | "Toggle" if self.checked != other.checked => false,
                "Image" => self.src == other.src,
                "Text" => self.text == other.text,
                "Slider" | "Canvas" | "Progress" => true,
                _ => {
                    self.text == other.text
                        && self.children.len() == other.children.len()
                        && self.children.iter().zip(&other.children).all(|(a, b)| {
                            Rc::ptr_eq(a, b)
                                || a.same_outer_layout(b, !a.fixed() && !a.same_content_layout(b))
                        })
                }
            }
    }
    // Return true only when the enclosing flex container may reuse its geometry.
    // Changes behind a fixed-size boundary do not propagate to its ancestors.
    fn same_outer_layout(&self, other: &Self, inner_changed: bool) -> bool {
        let (s, t) = (&self.style, &other.style);
        s.width == t.width
            && s.height == t.height
            && s.auto_width == t.auto_width
            && s.margin == t.margin
            && s.grow == t.grow
            && s.absolute == t.absolute
            && s.top == t.top
            && s.left == t.left
            && s.padding == t.padding
            && s.border == t.border
            && !self.moves()
            && !other.moves()
            && (self.fixed() || !inner_changed)
    }
}

impl ComponentView {
    pub(super) fn mount(
        parent: WeakEntity<View>,
        node: Rc<Node>,
        resources: Resources,
        cx: &mut App,
    ) -> Surface {
        let children = if node.has_slots {
            node.children
                .iter()
                .map(|n| Self::mount(parent.clone(), n.clone(), resources.clone(), cx))
                .collect()
        } else {
            Vec::new()
        };
        cx.new(|_| Self {
            parent,
            shell: node.shell(),
            measurement: OnceCell::new(),
            node,
            children,
            geometry: Geometry::default(),
            clocks: HashMap::new(),
            tables: HashMap::new(),
            resources,
            inputs: HashMap::new(),
            hover: HashMap::new(),
            pressed: None,
            focus: HashMap::new(),
            last: Instant::now(),
        })
    }

    pub(super) fn matches(view: &Surface, new: &Node, cx: &App) -> bool {
        view.read(cx).node.same_view(new)
    }

    // Returns whether this child can affect its parent's layout.
    pub(super) fn sync(view: &Surface, new: &Rc<Node>, cx: &mut App) -> bool {
        if Rc::ptr_eq(&view.read(cx).node, new) {
            return false;
        }
        view.update(cx, |this, cx| {
            let old = &this.node;
            let mut layout_changed = !old.layout_style_eq(new);
            if new.has_slots {
                // Compare shared descriptions first. Reading every sibling
                // entity would also register it as a dependency of this view.
                let same_order = old.children.len() == new.children.len()
                    && old
                        .children
                        .iter()
                        .zip(&new.children)
                        .all(|(a, b)| Rc::ptr_eq(a, b) || a.same_view(b));
                if same_order {
                    for (i, (a, b)) in old.children.iter().zip(&new.children).enumerate() {
                        if !Rc::ptr_eq(a, b) {
                            layout_changed |= Self::sync(&this.children[i], b, cx);
                        }
                    }
                    // Child notifications already schedule a frame. Keep
                    // ancestors' snapshots current without dirtying their
                    // local controls or invalidating stable layout.
                    if !layout_changed
                        && old.id == new.id
                        && old.style == new.style
                        && old.text == new.text
                        && old.disabled == new.disabled
                        && old.checked == new.checked
                        && old.animation == new.animation
                    {
                        this.node = new.clone();
                        return false;
                    }
                } else {
                    // Unchanged siblings keep their view and interaction state,
                    // including when a keyed sibling moves or is removed.
                    let mut by_identity: HashMap<_, _> = old
                        .children
                        .iter()
                        .zip(this.children.drain(..))
                        .map(|(n, v)| (n.identity(), v))
                        .collect();
                    this.children = new
                        .children
                        .iter()
                        .map(|n| {
                            if let Some(child) = by_identity.remove(&n.identity())
                                && Self::matches(&child, n, cx)
                            {
                                Self::sync(&child, n, cx);
                                child
                            } else {
                                Self::mount(
                                    this.parent.clone(),
                                    n.clone(),
                                    this.resources.clone(),
                                    cx,
                                )
                            }
                        })
                        .collect();
                    layout_changed = true;
                }
                layout_changed |= old.text != new.text
                    || (old.checked != new.checked
                        && matches!(new.kind.as_str(), "Checkbox" | "Toggle"));
                if old.style != new.style || old.animation != new.animation {
                    this.shell = new.shell();
                }
            } else {
                // Equivalent visuals can have new Lua handlers. Those handlers
                // live in the committed event index, not the painted element.
                if old == new {
                    this.node = new.clone();
                    return false;
                }
                layout_changed = !old.same_content_layout(new);
                if layout_changed
                    && !new.fixed()
                    && !this.geometry.dirty.get()
                    && !this.geometry.check_text.get()
                    && let Some(Some(plan)) = this.measurement.get_mut()
                    && let Some(plan) = Rc::get_mut(plan)
                    && plan.relabel(old, new)
                {
                    // Verify the new strings against the exact previous wrap
                    // constraints when the window's text system is available.
                    this.geometry.check_text.set(true);
                    layout_changed = false;
                }
            }
            if !animation_active_local(old, &this.clocks)
                && animation_active_local(new, &this.clocks)
            {
                this.last = Instant::now();
            }
            let affects_parent = !old.same_outer_layout(new, layout_changed);
            if layout_changed {
                this.geometry.dirty.set(true);
                this.measurement.take();
            }
            this.node = new.clone();
            this.prune_local_state();
            cx.notify();
            affects_parent
        })
    }

    fn prune_local_state(&mut self) {
        if self.clocks.is_empty()
            && self.inputs.is_empty()
            && self.tables.is_empty()
            && self.hover.is_empty()
            && self.pressed.is_none()
            && self.focus.is_empty()
        {
            return;
        }
        // Work is linear even for a single component with many inputs. Never
        // look up local state by descending into a different mounted view.
        fn index<'a>(node: &'a Node, nodes: &mut HashMap<&'a str, &'a Node>) {
            nodes.insert(&node.id, node);
            if !node.has_slots {
                for child in &node.children {
                    index(child, nodes);
                }
            }
        }
        let mut nodes = HashMap::new();
        if !self.node.has_slots && !self.node.children.is_empty() {
            index(&self.node, &mut nodes);
        }
        let local = |id: &str| {
            if self.node.id == id {
                Some(&*self.node)
            } else {
                nodes.get(id).copied()
            }
        };
        self.clocks
            .retain(|id, _| local(id).is_some_and(|n| n.animation.is_some()));
        self.inputs
            .retain(|id, _| local(id).is_some_and(|n| n.kind == "Input" && !n.disabled));
        self.tables
            .retain(|id, _| local(id).is_some_and(|n| n.grid.is_some()));
        self.hover.retain(|id, _| {
            local(id).is_some_and(|n| !n.disabled && n.style.hover_color.is_some())
        });
        self.focus
            .retain(|id, _| local(id).is_some_and(|n| n.focusable()));
        if self
            .pressed
            .as_ref()
            .is_some_and(|id| !self.focus.contains_key(id))
        {
            self.pressed = None;
        }
    }

    pub(super) fn handle(&self, id: &str, cx: &App) -> Option<gpui::FocusHandle> {
        self.focus
            .get(id)
            .cloned()
            .or_else(|| {
                self.inputs
                    .get(id)
                    .map(|input| input.read(cx).handle.clone())
            })
            .or_else(|| {
                self.children
                    .iter()
                    .find_map(|child| child.read(cx).handle(id, cx))
            })
    }
    pub(super) fn composing(&self, window: &Window, cx: &App) -> bool {
        self.inputs
            .values()
            .any(|input| input.read(cx).composing(window))
            || self
                .children
                .iter()
                .any(|child| child.read(cx).composing(window, cx))
    }

    pub(super) fn focused(&self, window: &Window, cx: &App) -> Option<String> {
        self.focus
            .iter()
            .find_map(|(id, h)| h.is_focused(window).then(|| id.clone()))
            .or_else(|| {
                self.inputs.iter().find_map(|(id, input)| {
                    input.read(cx).handle.is_focused(window).then(|| id.clone())
                })
            })
            .or_else(|| {
                self.children
                    .iter()
                    .find_map(|child| child.read(cx).focused(window, cx))
            })
    }
}

fn trace(phase: &str, node: &Node) {
    if std::env::var_os("LOUVRE_UI_TRACE").is_some() {
        if let Some(key) = node.component_keys.last() {
            eprintln!("component-{phase}: {key}");
        } else {
            eprintln!("fragment-{phase}: {}", node.id);
        }
    }
}

impl Render for ComponentView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        let mut active = advance_local(&self.node, dt, &mut self.clocks);
        for (progress, inside) in self.hover.values_mut() {
            let target = if *inside { 1. } else { 0. };
            *progress += (target - *progress) * (dt / 0.14).min(1.);
            if (*progress - target).abs() < 0.001 {
                *progress = target;
            } else {
                active = true;
            }
        }
        if active {
            window.request_animation_frame();
        }
        let node = self.node.clone();
        trace("render", &node);
        self.element(&node, self.geometry.placement.get(), false, cx)
    }
}

impl ComponentView {
    pub(super) fn child(
        &mut self,
        parent: &Node,
        i: usize,
        measure: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !parent.has_slots {
            return self.element(&parent.children[i], Placement::Flow, measure, cx);
        }
        let child = self.children[i].clone();
        let mut opacity = self.geometry.inherited_opacity.get() * parent.style.opacity;
        if parent
            .animation
            .as_ref()
            .is_some_and(|a| a.property == "opacity")
        {
            opacity *= animation_value(parent, &self.clocks).clamp(0., 1.);
        }
        Slot {
            view: child,
            anchor: None,
            opacity,
            root: false,
            stable_parent: false,
        }
        .into_any_element()
    }
}

/// Only live for this frame. The layout ID belongs to the nearest container
/// whose geometry is still valid. Its descendants retain measured *offsets*
/// instead of retaining GPUI LayoutIds or rounding each line height again.
#[derive(Clone, Copy)]
struct Anchor {
    layout: LayoutId,
    relative: Rect,
}

impl ComponentView {
    fn text_fits(&self, window: &Window) -> bool {
        if !self.geometry.check_text.get() {
            return true;
        }
        trace("check-text", &self.node);
        self.measurement
            .get()
            .and_then(Option::as_ref)
            .is_some_and(|plan| plan.unchanged(&self.node, window, false))
    }
    fn can_anchor(&self, window: &Window, cx: &App) -> bool {
        self.geometry.last.get().is_some()
            && ((self.node.cached_content() && self.text_fits(window))
                || (self.shell.is_some()
                    && !self.geometry.dirty.get()
                    && self
                        .children
                        .iter()
                        .all(|child| child.read(cx).can_anchor(window, cx))))
    }
}

pub(super) struct Slot {
    view: Surface,
    anchor: Option<Anchor>,
    opacity: f32,
    root: bool,
    // Taffy rounds edges in absolute coordinates. Even a fixed-size child
    // can round differently when an ancestor shifts by a fraction of a pixel.
    stable_parent: bool,
}

pub(super) enum Prepared {
    View(AnyView, Option<AnyElement>),
    Shell(Rc<gpui::Style>, Vec<AnyElement>),
}

impl Slot {
    pub(super) fn root(view: Surface) -> Self {
        Self {
            view,
            anchor: None,
            opacity: 1.,
            root: true,
            stable_parent: true,
        }
    }

    fn bounds(&self, layout: Rect) -> Rect {
        self.anchor.map_or(layout, |anchor| {
            Bounds::new(layout.origin + anchor.relative.origin, anchor.relative.size)
        })
    }

    fn group(
        &self,
        style: Rc<gpui::Style>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Prepared) {
        let group = self.view.read(cx);
        let node = group.node.clone();
        let old = group.geometry.last.get();
        let children = group.children.clone();
        let mut anchor = self.anchor;
        let mut stable = self.stable_parent && !group.geometry.dirty.get() && old.is_some();
        let candidate = anchor.is_none()
            && stable
            && (self.root || node.fixed())
            && !window.is_inspector_picking(cx);
        if candidate {
            stable = group.can_anchor(window, cx);
        }
        if candidate && stable {
            let size = old.unwrap().size;
            let mut outer = gpui::Style::default();
            use gpui::Refineable;
            outer.refine(&outer_style(&node.style, Some(size)));
            let id = window.request_layout(outer, [], cx);
            anchor = Some(Anchor {
                layout: id,
                relative: Bounds::new(Default::default(), size),
            });
        }
        trace(if anchor.is_some() { "reuse" } else { "layout" }, &node);
        let mut elements = Vec::with_capacity(children.len());
        let mut layouts = Vec::new();
        window.with_text_style(style.text_style().cloned(), |window| {
            for view in children {
                let anchor = anchor.map(|base| {
                    let rect = view.read(cx).geometry.last.get().unwrap();
                    let offset = rect.origin - old.unwrap().origin;
                    Anchor {
                        layout: base.layout,
                        relative: Bounds::new(base.relative.origin + offset, rect.size),
                    }
                });
                let mut element = Slot {
                    view,
                    anchor,
                    opacity: self.opacity,
                    root: false,
                    stable_parent: stable,
                }
                .into_any_element();
                let layout = element.request_layout(window, cx);
                if anchor.is_none() {
                    layouts.push(layout);
                }
                elements.push(element);
            }
        });
        let layout = anchor.map_or_else(
            || window.request_layout((*style).clone(), layouts, cx),
            |a| a.layout,
        );
        (layout, Prepared::Shell(style, elements))
    }
}

fn outer_style(s: &Style, measured: Option<Size<Pixels>>) -> StyleRefinement {
    let mut style = StyleRefinement {
        flex_shrink: Some(if s.grow { 1. } else { 0. }),
        ..Default::default()
    };
    style.size.width = measured
        .map(|r| r.width)
        .or_else(|| s.width.map(px))
        .map(Into::into);
    style.size.height = measured
        .map(|r| r.height)
        .or_else(|| s.height.map(px))
        .map(Into::into);
    if s.grow {
        style.flex_grow = Some(1.);
        style.flex_basis = Some(px(0.).into());
        style.min_size.width = Some(px(0.).into());
        style.min_size.height = Some(px(0.).into());
    }
    let margin = Some(px(s.margin).into());
    style.margin.top = margin;
    style.margin.right = margin;
    style.margin.bottom = margin;
    style.margin.left = margin;
    if s.absolute {
        style.position = Some(gpui::Position::Absolute);
        style.inset.left = Some(px(s.left).into());
        style.inset.top = Some(px(s.top).into());
    }
    style
}
impl IntoElement for Slot {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Slot {
    type RequestLayoutState = Prepared;
    type PrepaintState = Option<AnyElement>;
    fn id(&self) -> Option<ElementId> {
        let id = self.view.entity_id();
        // GPUI 0.2.2 includes inherited text and clips in its key, but not
        // inherited opacity. An animated container must not replay opaque pixels.
        Some(if self.opacity == 1. {
            ElementId::View(id)
        } else {
            ElementId::NamedInteger(
                format!("opacity-{}", self.opacity.to_bits()).into(),
                id.as_u64(),
            )
        })
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Prepared) {
        let this = self.view.read(cx);
        let node = this.node.clone();
        let geometry = &this.geometry;
        if self.anchor.is_none() && (self.root || this.shell.is_some()) {
            let env = Environment {
                size: window.viewport_size(),
                scale: window.scale_factor(),
                rem: window.rem_size(),
                text: window.text_style(),
            };
            if geometry.environment.borrow().as_ref() != Some(&env) {
                geometry.environment.replace(Some(env));
                geometry.dirty.set(true);
            }
        }
        if let Some(style) = &this.shell {
            return self.group(style.clone(), window, cx);
        }
        geometry.inherited_opacity.set(self.opacity);
        geometry.placement.set(Placement::Flow);
        let mut view = AnyView::from(self.view.clone());
        if node.cached_content() && !window.is_inspector_picking(cx) {
            // A cached AnyView has no request state. GPUI still owns the
            // subtree's prepaint/paint, hitboxes, focus tree and invalidation.
            if let Some(anchor) = self.anchor {
                return (
                    anchor.layout,
                    Prepared::View(view.cached(StyleRefinement::default()), None),
                );
            }
            let measured = if self.root && !geometry.dirty.get() && this.text_fits(window) {
                geometry.last.get().map(|b| b.size)
            } else {
                None
            };
            view = view.cached(outer_style(&node.style, measured));
            if measured.is_none() && !node.fixed() {
                if geometry.check_text.get() {
                    trace("measure", &node);
                }
                if let Some(plan) = this
                    .measurement
                    .get_or_init(|| {
                        trace("measure", &node);
                        Measurement::compile(&node, &this.resources.labels).map(Rc::new)
                    })
                    .clone()
                {
                    return (plan.request(window, cx), Prepared::View(view, None));
                }
                trace("native-measure", &node);
                let mut element = self.view.update(cx, |this, cx| {
                    this.element(&node, Placement::Flow, true, cx)
                });
                return (
                    element.request_layout(window, cx),
                    Prepared::View(view, None),
                );
            }
        }
        let (layout, state) = view.request_layout(id, inspector, window, cx);
        (layout, Prepared::View(view, state))
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        layout: Rect,
        prepared: &mut Prepared,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let bounds = self.bounds(layout);
        let this = self.view.read(cx);
        this.geometry.last.set(Some(bounds));
        this.resources.bounds.record(&this.node.id, bounds);
        this.geometry.dirty.set(false);
        this.geometry.check_text.set(false);
        match prepared {
            Prepared::View(view, state) => {
                if state.is_none() {
                    this.geometry.placement.set(Placement::Content(bounds.size));
                }
                view.prepaint(id, inspector, bounds, state, window, cx)
            }
            Prepared::Shell(style, children) => {
                window.set_view_id(self.view.entity_id());
                window.with_text_style(style.text_style().cloned(), |window| {
                    for child in children {
                        child.prepaint(window, cx);
                    }
                });
                None
            }
        }
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        layout: Rect,
        prepared: &mut Prepared,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let bounds = self.bounds(layout);
        match prepared {
            Prepared::View(view, state) => {
                view.paint(id, inspector, bounds, state, prepaint, window, cx)
            }
            Prepared::Shell(style, children) => {
                style.paint(bounds, window, cx, |window, cx| {
                    window.with_text_style(style.text_style().cloned(), |window| {
                        for child in children {
                            child.paint(window, cx);
                        }
                    })
                });
            }
        }
    }
}

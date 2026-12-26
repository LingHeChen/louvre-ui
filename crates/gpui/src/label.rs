//! A per-window cache of short GPUI paragraphs. There is no reference to a
//! view, a Lua value, a dataset, a scroll position or a callback in this cache.
use super::*;
use gpui::{
    AvailableSpace, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    Size, TextStyle, WrappedLine,
};
use std::collections::VecDeque;

#[derive(Clone, Default)]
pub(super) struct Cache {
    #[cfg(louvre_cap = "grid")]
    pub(super) cells: table::TextCache,
    // Move small pointers on LRU hits rather than shifting whole text styles.
    paragraphs: Rc<RefCell<VecDeque<Box<Entry>>>>,
}

type Environment = (TextStyle, Pixels, f32);
type Width = Option<Pixels>;
type Extent = Size<Pixels>;

struct Entry {
    text: SharedString,
    environment: Environment,
    width: Width,
    fits_from: Width,
    paragraph: Rc<Paragraph>,
}

pub(super) struct Paragraph {
    lines: Vec<WrappedLine>,
    height: Pixels,
    size: Extent,
}

impl Cache {
    fn shape(
        &self,
        text: &SharedString,
        env: &Environment,
        width: Width,
        window: &Window,
    ) -> Option<Rc<Paragraph>> {
        let mut cache = self.paragraphs.borrow_mut();
        if let Some(index) = cache.iter().rposition(|entry| {
            entry.text == *text
                && (entry.width == width
                    || entry
                        .fits_from
                        .is_some_and(|min| width.is_none_or(|w| w >= min)))
                && entry.environment == *env
        }) {
            let hit = cache.remove(index).expect("recent paragraph");
            let result = hit.paragraph.clone();
            cache.push_back(hit);
            return Some(result);
        }
        let (style, rem, _) = env;
        let font_size = style.font_size.to_pixels(*rem);
        // Window::line_height rounds to whole pixels. Let Taffy round the
        // final edges at device scale, just like GPUI TextLayout does.
        let height = style.line_height.to_pixels(font_size.into(), *rem);
        let lines = window
            .text_system()
            .shape_text(
                text.clone(),
                font_size,
                &[style.to_run(text.len())],
                width,
                style.line_clamp,
            )
            .ok()?
            .into_vec();
        let mut size = Extent::default();
        for line in &lines {
            let extent = line.size(height);
            size.width = size.width.max(extent.width).ceil();
            size.height += extent.height;
        }
        let paragraph = Rc::new(Paragraph {
            lines,
            height,
            size,
        });
        if text.len() <= 512 && paragraph.lines.len() <= 8 {
            if cache.len() == 256 {
                cache.pop_front();
            }
            // Flex often asks for the same label first unconstrained, then
            // at a definite width. Only reuse between widths when the full
            // line AND every glyph start fit both widths without wrapping.
            let fits_from = if style.line_clamp.is_none() && paragraph.lines.len() == 1 {
                let line = &paragraph.lines[0];
                let natural = &line.unwrapped_layout;
                let min = natural
                    .runs
                    .iter()
                    .flat_map(|r| &r.glyphs)
                    .map(|g| g.position.x)
                    .fold(natural.width, Pixels::max);
                (line.wrap_boundaries().is_empty() && width.is_none_or(|w| w >= min)).then_some(min)
            } else {
                None
            };
            cache.push_back(Box::new(Entry {
                text: text.clone(),
                environment: env.clone(),
                width,
                fits_from,
                paragraph: paragraph.clone(),
            }));
        }
        Some(paragraph)
    }

    pub(super) fn label(&self, text: &str) -> Label {
        Label {
            text: text.to_owned().into(),
            cache: self.clone(),
            history: None,
        }
    }

    pub(super) fn measure(&self, text: &str) -> Label {
        Label {
            history: Some(Default::default()),
            ..self.label(text)
        }
    }
}

// Keep the wrap constraints seen by the flex engine, not the previous
// widget's rounded bounding box. An overflow disables prediction only.
#[derive(Default)]
struct History {
    environment: Option<Environment>,
    text: SharedString,
    sizes: Vec<(Width, Extent)>,
    overflow: bool,
}

pub(super) struct Label {
    pub(super) text: SharedString,
    cache: Cache,
    history: Option<Rc<RefCell<History>>>,
}

impl Label {
    pub(super) fn unchanged(&self, window: &Window, fixed_width: bool) -> bool {
        let Some(history) = &self.history else {
            return false;
        };
        let mut previous = history.borrow_mut();
        if self.text == previous.text {
            return true;
        }
        let Some(env) = &previous.environment else {
            return false;
        };
        if previous.overflow
            || previous.sizes.is_empty()
            || window.scale_factor() != env.2
            || window.rem_size() != env.1
        {
            return false;
        }
        let mut sizes = Vec::with_capacity(previous.sizes.len());
        for &(width, old) in &previous.sizes {
            let Some(paragraph) = self.cache.shape(&self.text, env, width, window) else {
                return false;
            };
            let size = paragraph.size;
            if size.height != old.height || (!fixed_width && size.width != old.width) {
                return false;
            }
            sizes.push((width, size));
        }
        previous.sizes = sizes;
        previous.text = self.text.clone();
        true
    }

    pub(super) fn request(&self, window: &mut Window, cx: &mut App) -> LayoutId {
        self.layout(window, cx).0
    }

    fn layout(&self, window: &mut Window, cx: &mut App) -> (LayoutId, Layout) {
        let style = window.text_style();
        let history = self.history.clone();
        if style.text_overflow.is_some() || style.white_space != gpui::WhiteSpace::Normal {
            if let Some(history) = history {
                *history.borrow_mut() = History::default();
            }
            let (id, layout) = self.text.clone().request_layout(None, None, window, cx);
            return (id, Layout::Native(layout));
        }
        let cache = self.cache.clone();
        let env = (style, window.rem_size(), window.scale_factor());
        let text = self.text.clone();
        if let Some(history) = &history {
            *history.borrow_mut() = History {
                environment: Some(env.clone()),
                text: text.clone(),
                ..Default::default()
            };
        }
        let result = Rc::new(RefCell::new(None::<Rc<Paragraph>>));
        let selected = result.clone();
        let mut last_width = None;
        let layout = window.request_measured_layout(
            Default::default(),
            move |known, available, window, _| {
                let width = known.width.or(match available.width {
                    AvailableSpace::Definite(w) => Some(w),
                    _ => None,
                });
                // GPUI reuses the last measurement for a subsequent unconstrained
                // request in the same pass. A new frame starts with an empty result.
                if (width.is_none() || width == last_width)
                    && let Some(last) = selected.borrow().as_ref()
                {
                    return last.size;
                }
                let Some(paragraph) = cache.shape(&text, &env, width, window) else {
                    if let Some(history) = &history {
                        history.borrow_mut().overflow = true;
                    }
                    return Extent::default();
                };
                let size = paragraph.size;
                if let Some(history) = &history {
                    let mut previous = history.borrow_mut();
                    if previous.sizes.len() < 4 {
                        previous.sizes.push((width, size));
                    } else {
                        previous.overflow = true;
                    }
                }
                last_width = width;
                selected.replace(Some(paragraph));
                size
            },
        );
        (layout, Layout::Shaped(result))
    }
}
pub(super) enum Layout {
    Native(gpui::TextLayout),
    Shaped(Rc<RefCell<Option<Rc<Paragraph>>>>),
}
impl IntoElement for Label {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl Element for Label {
    type RequestLayoutState = Layout;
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
    ) -> (LayoutId, Layout) {
        self.layout(window, cx)
    }
    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Layout,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Layout::Native(native) = layout {
            self.text
                .prepaint(id, inspector, bounds, native, window, cx);
        }
    }
    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Layout,
        prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        match layout {
            Layout::Native(native) => self
                .text
                .paint(id, inspector, bounds, native, prepaint, window, cx),
            Layout::Shaped(result) => {
                let paragraph = result.borrow();
                let Some(paragraph) = paragraph.as_ref() else {
                    return;
                };
                let align = window.text_style().text_align;
                let mut origin = bounds.origin;
                for line in &paragraph.lines {
                    let h = paragraph.height;
                    if let Err(error) = line
                        .paint_background(origin, h, align, Some(bounds), window, cx)
                        .and_then(|_| line.paint(origin, h, align, Some(bounds), window, cx))
                    {
                        eprintln!("Label: {error}");
                    }
                    origin.y += line.size(h).height;
                }
            }
        }
    }
}

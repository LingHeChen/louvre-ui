//! UniformList requests only visible rows from the immutable Rust source.
use super::{Node, View, accessibility::Geometry};
use gpui::{
    AnyElement, App, Bounds, ContentMask, Pixels, ShapedLine, SharedString, TextStyle,
    UniformListScrollHandle, WeakEntity, Window, canvas, div, point, prelude::*, px, rgb, size,
    uniform_list,
};
use louvre_ui::{Event, Grid, Row};

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
};

pub(super) type Tables = HashMap<String, UniformListScrollHandle>;
pub(super) type TextCache = Rc<RefCell<RowCache>>;

// Table keys need only be unique within the current query. Cache the actual
// display value at a particular column width, never the visible position or
// a row key.
type CellKey = (u32, SharedString);
struct CellLine {
    line: Rc<ShapedLine>,
    used: bool,
}
#[derive(Default)]
pub(super) struct RowCache {
    environment: Option<(TextStyle, Pixels, f32)>,
    digits: Option<Rc<Digits>>,
    cells: HashMap<CellKey, CellLine>,
    order: VecDeque<CellKey>,
}

// Columns that explicitly request tabular figures can reuse ten GPUI
// shapes for arbitrary decimal values. Keep proportional text, mixed
// strings, negatives and ellipsized values on the ordinary shaping path.
struct Digits {
    glyphs: [ShapedLine; 10],
    advance: Pixels,
}
impl Digits {
    fn shape(style: &TextStyle, font_size: Pixels, window: &Window) -> Self {
        let run = style.to_run(1);
        let glyphs = std::array::from_fn(|i| {
            window.text_system().shape_line(
                i.to_string().into(),
                font_size,
                std::slice::from_ref(&run),
                None,
            )
        });
        let advance = glyphs.iter().map(|g| g.width).fold(px(0.), Pixels::max);
        Self { glyphs, advance }
    }
}
enum CellDrawing {
    Normal(Rc<ShapedLine>),
    Tabular(Rc<Digits>),
}
pub(super) struct DisplayCell {
    pub(super) text: SharedString,
    drawing: CellDrawing,
}
impl DisplayCell {
    fn line(line: Rc<ShapedLine>) -> Self {
        Self {
            text: line.text.clone(),
            drawing: CellDrawing::Normal(line),
        }
    }
    fn paint(&self, mut x: Pixels, y: Pixels, height: Pixels, window: &mut Window, cx: &mut App) {
        let mut paint = |line: &ShapedLine, left| {
            if let Err(error) = line.paint(point(left, y), height, window, cx) {
                eprintln!("Table text: {error}");
            }
        };
        match &self.drawing {
            CellDrawing::Normal(line) => paint(line, x),
            CellDrawing::Tabular(font) => {
                for digit in self.text.bytes() {
                    let line = &font.glyphs[(digit - b'0') as usize];
                    paint(line, x + (font.advance - line.width) / 2.);
                    x += font.advance;
                }
            }
        }
    }
}

impl RowCache {
    fn lines(&mut self, grid: &Grid, row: &Row, window: &mut Window, cx: &App) -> Vec<DisplayCell> {
        let environment = (
            window.text_style(),
            window.rem_size(),
            window.scale_factor(),
        );
        if self.environment.as_ref() != Some(&environment) {
            self.cells.clear();
            self.order.clear();
            self.digits = None;
            self.environment = Some(environment);
        }
        let (style, rem, _) = self.environment.as_ref().unwrap();
        let font_size = style.font_size.to_pixels(*rem);
        let mut lines = Vec::with_capacity(grid.columns.len());
        for (i, column) in grid.columns.iter().enumerate() {
            let value = row.cells.get(i).map_or("", String::as_str);
            let text: SharedString = if value.contains(['\r', '\n']) {
                value.replace(['\r', '\n'], " ").into()
            } else {
                value.to_owned().into()
            };
            if column.tabular && !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
                let digits = self
                    .digits
                    .get_or_insert_with(|| Rc::new(Digits::shape(style, font_size, window)));
                if digits.advance * text.len() as f32 <= px(column.width) {
                    lines.push(DisplayCell {
                        text,
                        drawing: CellDrawing::Tabular(digits.clone()),
                    });
                    continue;
                }
            }
            let key = (column.width.to_bits(), text.clone());
            if let Some(entry) = self.cells.get_mut(&key) {
                entry.used = true;
                lines.push(DisplayCell::line(entry.line.clone()));
                continue;
            }
            let run = style.to_run(text.len());
            let mut line =
                window
                    .text_system()
                    .shape_line(text, font_size, std::slice::from_ref(&run), None);
            if line.width > px(column.width) {
                let mut runs = vec![run];
                let truncated = cx
                    .text_system()
                    .line_wrapper(style.font(), font_size)
                    .truncate_line(line.text, px(column.width), "…", &mut runs);
                line = window
                    .text_system()
                    .shape_line(truncated, font_size, &runs, None);
            }
            let line = Rc::new(line);
            // Bound both cell count and retained input length. Large text can
            // be shown, but is never held for a future frame.
            if key.1.len() <= 256 {
                // Give repeated labels a second chance. A page full of new
                // IDs should not evict the team and status on every row.
                while self.order.len() == 256 {
                    let old = self.order.pop_front().unwrap();
                    if std::mem::take(&mut self.cells.get_mut(&old).unwrap().used) {
                        self.order.push_back(old);
                    } else {
                        self.cells.remove(&old);
                    }
                }
                self.order.push_back(key.clone());
                self.cells.insert(
                    key,
                    CellLine {
                        line: line.clone(),
                        used: false,
                    },
                );
            }
            lines.push(DisplayCell::line(line));
        }
        lines
    }
}

fn cells(
    grid: Rc<Grid>,
    row: Row,
    rows: TextCache,
    geometry: Geometry,
    id: String,
    index: usize,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, cx| {
            let lines = rows.borrow_mut().lines(&grid, &row, window, cx);
            let height = window.line_height();
            let y = bounds.top() + (bounds.size.height - height) / 2.;
            let mut x = bounds.left();
            let gap = window.rem_size() / 2.;
            for (line, column) in lines.iter().zip(&grid.columns) {
                if x >= bounds.right() {
                    break;
                }
                let width = px(column.width);
                let mask = ContentMask {
                    bounds: Bounds::new(point(x, bounds.top()), size(width, bounds.size.height)),
                };
                window.with_content_mask(Some(mask), |window| {
                    line.paint(x, y, height, window, cx);
                });
                x += width + gap;
            }
            geometry.record_row(
                &id,
                &grid.source,
                index,
                row,
                bounds.intersect(&window.content_mask().bounds),
            );
        },
    )
    .size_full()
}

pub(super) fn element(
    node: &Node,
    parent: WeakEntity<View>,
    tables: &mut Tables,
    rows: TextCache,
    geometry: Geometry,
) -> AnyElement {
    let grid = node.grid.as_ref().expect("validated table").clone();
    let id = node.id.clone();
    let scroll = tables.entry(id.clone()).or_default().clone();
    let style = &node.style;
    let border = style.border_color.unwrap_or(0xdce2ec);
    let hover = style.hover_color.unwrap_or(0xe6edff);
    let active = style.active_color.unwrap_or(0x2456c8);
    let mut container = div().flex().flex_col().size_full().overflow_hidden();
    if grid.header_height > 0. {
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(grid.header_height))
            .flex_shrink_0()
            .bg(rgb(hover))
            .font_weight(gpui::FontWeight::SEMIBOLD);
        for column in &grid.columns {
            header = header.child(
                div()
                    .flex_shrink_0()
                    .truncate()
                    .w(px(column.width))
                    .child(column.title.clone()),
            );
        }
        container = container.child(header);
    }
    if grid.source.is_empty() {
        return container
            .child(div().p_4().child(grid.empty.clone()))
            .into_any_element();
    }
    let disabled = node.disabled;
    let list = uniform_list(
        SharedString::from(format!("rows-{id}")),
        grid.source.len(),
        move |range, _, _| {
            range
                .filter_map(|index| {
                    let row = grid.source.get(index)?;
                    let key = row.key.clone();
                    let selected = grid.selected == Some(index);
                    let element = div()
                        .id(("row", index))
                        .w_full()
                        .h(px(grid.row_height))
                        .flex()
                        .items_center()
                        .px_3()
                        .border_b_1()
                        .border_color(rgb(border))
                        .when(selected, |el| {
                            el.bg(rgb(hover)).border_l_2().border_color(rgb(active))
                        })
                        .child(cells(
                            grid.clone(),
                            row,
                            rows.clone(),
                            geometry.clone(),
                            id.clone(),
                            index,
                        ));
                    let id = id.clone();
                    let parent = parent.clone();
                    let source = grid.source.clone();
                    Some(element.when(!disabled, |el| {
                        el.cursor_pointer().hover(|s| s.bg(rgb(hover))).on_click(
                            move |_, window, cx| {
                                let _ = parent.update(cx, |view, cx| {
                                    if view
                                        .runtime
                                        .frame()
                                        .find(&id)
                                        .and_then(|n| n.grid.as_ref())
                                        .is_some_and(|g| g.source == source)
                                    {
                                        if let Some(h) = view.root.read(cx).handle(&id, cx) {
                                            window.focus(&h);
                                        }
                                        view.dispatch(
                                            &id,
                                            Event::Row {
                                                index,
                                                key: key.clone(),
                                            },
                                            cx,
                                        );
                                    }
                                });
                            },
                        )
                    }))
                })
                .collect::<Vec<_>>()
        },
    )
    .track_scroll(scroll)
    .flex_1()
    .min_h_0()
    .w_full();
    container.child(list).into_any_element()
}

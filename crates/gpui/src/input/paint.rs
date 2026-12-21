use super::*;

pub(super) struct TextElement(pub Entity<TextInput>);

struct Line {
    start: usize,
    shape: ShapedLine,
    origin: Point<Pixels>,
}
pub(super) struct Layout {
    pub bounds: Bounds<Pixels>,
    lines: Vec<Line>,
    height: Pixels,
    style: gpui::TextStyle,
    scroll: Point<Pixels>,
    placeholder: bool,
}

fn visible(
    offset: Pixels,
    start: Pixels,
    len: Pixels,
    view: Pixels,
    extent: Pixels,
    reveal: bool,
) -> Pixels {
    let scroll = if reveal {
        offset.min(start).max(start + len - view)
    } else {
        offset
    };
    scroll.clamp(px(0.), (extent + px(2.) - view).max(px(0.)))
}

impl TextInput {
    pub(crate) fn visible_lines(
        &self,
    ) -> impl Iterator<Item = (usize, &ShapedLine, Point<Pixels>, Pixels)> {
        self.layout.iter().filter(|l| !l.placeholder).flat_map(|l| {
            l.lines
                .iter()
                .map(|line| (line.start, &line.shape, line.origin, l.height))
        })
    }

    pub(super) fn index(&self, position: Point<Pixels>) -> usize {
        let Some(layout) = &self.layout else {
            return self.editor.cursor();
        };
        if layout.placeholder {
            return 0;
        }
        let Some(line) = layout
            .lines
            .iter()
            .find(|line| position.y < line.origin.y + layout.height)
            .or_else(|| layout.lines.last())
        else {
            return 0;
        };
        if self
            .editor
            .text()
            .get(line.start..line.start + line.shape.text.len())
            != Some(line.shape.text.as_ref())
        {
            return self.editor.cursor();
        }
        line.start + line.shape.closest_index_for_x(position.x - line.origin.x)
    }

    pub(super) fn range_bounds(
        &self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &Window,
    ) -> Bounds<Pixels> {
        // The input method can request a candidate position in the same event
        // that changed preedit. Never index old glyphs with new buffer offsets.
        let row = self.editor.line(range.start);
        let start = range.start - row.start;
        let end = range.end.min(row.end) - row.start;
        let text = &self.editor.text()[row.clone()];
        let cached = self.layout.as_ref().and_then(|layout| {
            layout
                .lines
                .iter()
                .find(|l| l.start == row.start && l.shape.text.as_ref() == text)
        });
        let (x, y, x2, h) = if let Some(line) = cached {
            (
                line.origin.x + line.shape.x_for_index(start),
                line.origin.y,
                line.origin.x + line.shape.x_for_index(end),
                self.layout.as_ref().unwrap().height,
            )
        } else {
            let layout = self.layout.as_ref();
            let h = layout.map_or_else(|| window.line_height(), |l| l.height);
            let style = layout.map_or_else(|| window.text_style(), |l| l.style.clone());
            let font_size = style.font_size.to_pixels(window.rem_size());
            let shape = window.text_system().shape_line(
                text.to_string().into(),
                font_size,
                &[style.to_run(text.len())],
                None,
            );
            let x = bounds.left() - self.scroll.x;
            let n = self.editor.text()[..row.start]
                .bytes()
                .filter(|c| *c == b'\n')
                .count();
            (
                x + shape.x_for_index(start),
                bounds.top()
                    + if self.editor.multiline() {
                        h * n as f32
                    } else {
                        ((bounds.size.height - h) / 2.).max(px(0.))
                    }
                    - self.scroll.y,
                x + shape.x_for_index(end),
                h,
            )
        };
        Bounds::new(point(x, y), size((x2 - x).max(px(1.)), h))
    }

    fn prepare(&self, bounds: Bounds<Pixels>, window: &Window) -> Layout {
        let placeholder = self.editor.text().is_empty();
        let text = if placeholder {
            self.placeholder.as_ref()
        } else {
            self.editor.text()
        };
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let height = window.line_height().max(px(1.));
        let cursor = if placeholder { 0 } else { self.editor.cursor() };
        let first_y = if self.editor.multiline() {
            px(0.)
        } else {
            ((bounds.size.height - height) / 2.).max(px(0.))
        };
        let row = text[..cursor].bytes().filter(|c| *c == b'\n').count();
        let count = text.bytes().filter(|c| *c == b'\n').count() + 1;
        let y = visible(
            self.scroll.y,
            height * row as f32,
            height,
            bounds.size.height,
            height * count as f32,
            self.reveal,
        );
        let mut lines = Vec::new();
        let mut start = 0;
        let mut caret_x = px(0.);
        let mut line_width = px(0.);
        for (i, string) in text.split('\n').enumerate() {
            let top = bounds.top() + first_y + height * i as f32 - y;
            if top >= bounds.bottom() {
                break;
            }
            if top + height < bounds.top() {
                start += string.len() + 1;
                continue;
            }
            let mut run = style.to_run(string.len());
            if placeholder {
                run.color.a *= 0.55;
            }
            let mark = self.editor.marked().map(|r| {
                r.start.saturating_sub(start).min(string.len())
                    ..r.end.saturating_sub(start).min(string.len())
            });
            let runs = if let Some(mark) = mark.filter(|m| !m.is_empty()) {
                vec![
                    TextRun {
                        len: mark.start,
                        ..run.clone()
                    },
                    TextRun {
                        len: mark.len(),
                        underline: Some(UnderlineStyle {
                            color: Some(run.color),
                            thickness: px(1.),
                            wavy: false,
                        }),
                        ..run.clone()
                    },
                    TextRun {
                        len: string.len() - mark.end,
                        ..run
                    },
                ]
                .into_iter()
                .filter(|r| r.len > 0)
                .collect()
            } else {
                vec![run]
            };
            let shape =
                window
                    .text_system()
                    .shape_line(string.to_owned().into(), font_size, &runs, None);
            if i == row {
                caret_x = shape.x_for_index(cursor - start);
            }
            line_width = line_width.max(shape.width);
            lines.push(Line {
                shape,
                start,
                origin: point(bounds.left(), top),
            });
            start += string.len() + 1;
        }
        let x = visible(
            self.scroll.x,
            caret_x,
            px(2.),
            bounds.size.width,
            line_width,
            self.reveal,
        );
        for line in &mut lines {
            line.origin.x -= x;
        }
        Layout {
            bounds,
            lines,
            height,
            style,
            scroll: point(x, y),
            placeholder,
        }
    }
}

impl IntoElement for TextElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Option<Layout>;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Layout> {
        Some(self.0.read(cx).prepare(bounds, window))
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepared: &mut Option<Layout>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = prepared.take().unwrap();
        let input = self.0.read(cx);
        let focused = input.handle.is_focused(window);
        let selection = input.editor.selection();
        let color = input.focus_color;
        window.handle_input(
            &input.handle,
            ElementInputHandler::new(bounds, self.0.clone()),
            cx,
        );
        let mask = window.content_mask().bounds.intersect(&bounds);
        window.with_content_mask(Some(gpui::ContentMask { bounds: mask }), |window| {
            for line in &layout.lines {
                let end = line.start + line.shape.text.len();
                let pos = |offset: usize| {
                    line.origin.x
                        + line.shape.x_for_index(
                            offset.saturating_sub(line.start).min(line.shape.text.len()),
                        )
                };
                if focused
                    && !layout.placeholder
                    && !selection.is_empty()
                    && selection.start <= end
                    && selection.end > line.start
                {
                    let left = pos(selection.start);
                    let right = if selection.end > end {
                        pos(end) + px(5.)
                    } else {
                        pos(selection.end)
                    };
                    window.paint_quad(fill(
                        Bounds::new(
                            point(left, line.origin.y),
                            size((right - left).max(px(1.)), layout.height),
                        ),
                        rgba((color << 8) | 0x48),
                    ));
                }
                if let Err(error) = line.shape.paint(line.origin, layout.height, window, cx) {
                    eprintln!("Text: {error}");
                }
                if focused && selection.is_empty() && (line.start..=end).contains(&selection.start)
                {
                    window.paint_quad(fill(
                        Bounds::new(
                            point(pos(selection.start), line.origin.y),
                            size(px(1.5), layout.height),
                        ),
                        gpui::rgb(color),
                    ));
                }
            }
        });
        self.0.update(cx, |input, _| {
            input.scroll = layout.scroll;
            input.layout = Some(layout);
            input.reveal = false;
        });
    }
}

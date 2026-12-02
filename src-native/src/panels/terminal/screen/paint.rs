use super::*;
use ::engine::domain::terminal::vt::{Attrs, Cell, Color, CursorShape};

const FONT_SIZE: Pixels = px(13.);
const PADDING: Pixels = px(8.);

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Colors {
    background: Rgba,
    foreground: Rgba,
    selection: Rgba,
    accent: Rgba,
    ansi: [Rgba; 16],
}

impl Colors {
    pub fn new(theme: &crate::theme::Theme) -> Self {
        let ansi = [
            theme.bg_raised,
            theme.status_red,
            theme.status_green,
            theme.status_yellow,
            theme.accent,
            theme.syn_keyword,
            theme.syn_type,
            theme.text_muted,
            theme.text_subtle,
            theme.status_red,
            theme.status_green,
            theme.status_yellow,
            theme.accent_hover,
            theme.syn_keyword,
            theme.syn_type,
            theme.text_primary,
        ];
        Self {
            background: theme.bg_editor,
            foreground: theme.editor_foreground,
            selection: theme.editor_selection,
            accent: theme.accent,
            ansi,
        }
    }

    pub(super) fn search_background(self) -> Rgba {
        self.background
    }
    pub(super) fn search_foreground(self) -> Rgba {
        self.foreground
    }

    fn resolve(self, value: Color, default: Rgba) -> Rgba {
        match value {
            Color::Default => default,
            Color::Indexed(i) if i < 16 => self.ansi[i as usize],
            _ => vt_color(value).unwrap_or(default),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct CellPoint(pub usize, pub usize);

#[derive(Clone, Copy)]
pub(super) struct GridLayout {
    pub cell: Size<Pixels>,
    pub origin: Point<Pixels>,
    pub bounds: Bounds<Pixels>,
    pub rows: usize,
    pub cols: usize,
    pub first: usize,
    pub history: usize,
}

impl GridLayout {
    pub fn cell_at(self, point: Point<Pixels>) -> CellPoint {
        CellPoint(
            self.first
                + (((point.y - self.origin.y) / self.cell.height) as usize).min(self.rows - 1),
            (((point.x - self.origin.x) / self.cell.width) as usize).min(self.cols),
        )
    }

    fn region(self, row: usize, column: usize, width: usize) -> Bounds<Pixels> {
        Bounds::new(
            point(
                self.origin.x + column * self.cell.width,
                self.origin.y + row * self.cell.height,
            ),
            size(width * self.cell.width, self.cell.height),
        )
    }
}

pub(super) struct TerminalScreenElement {
    pub pty: Option<Arc<NativePtySession>>,
    pub colors: Colors,
    pub layout: Rc<Slot<Option<GridLayout>>>,
    pub row_cache: Rc<RefCell<RowCache>>,
    pub scroll: TerminalScroll,
    pub selection: Option<(CellPoint, CellPoint)>,
    pub cursor_visible: bool,
}

#[derive(Default)]
pub(super) struct RowCache {
    width: Option<Pixels>,
    rows: Vec<Option<CachedRow>>,
}

struct CachedRow {
    cells: Vec<Cell>,
    block_cursor: Option<usize>,
    lines: Vec<(usize, ShapedLine)>,
}

impl RowCache {
    pub fn clear(&mut self) {
        self.rows.clear();
    }
}

pub(super) struct Frame {
    grid: GridLayout,
    lines: Vec<Vec<Cell>>,
    cursor: Option<(usize, usize, CursorShape)>,
    font: Font,
}

impl IntoElement for TerminalScreenElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for TerminalScreenElement {
    type RequestLayoutState = ();
    type PrepaintState = Frame;

    fn id(&self) -> Option<ElementId> {
        Some("terminal-grid".into())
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
        let style = Style {
            flex_grow: 1.0,
            ..Style::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Frame {
        let font = gpui_kit::gpui::font(crate::ui::fonts::TERMINAL_FAMILY);
        let text = window.text_system();
        let id = text.resolve_font(&font);
        let width = text
            .advance(id, FONT_SIZE, 'M')
            .map_or(px(7.25), |advance| advance.width);
        let height = (text.ascent(id, FONT_SIZE) + text.descent(id, FONT_SIZE) + px(2.)).ceil();
        let mut grid = GridLayout {
            cell: size(width.max(px(1.)), height.max(px(1.))),
            origin: bounds.origin + point(PADDING, PADDING),
            bounds,
            rows: (((bounds.size.height - PADDING * 2.) / height.max(px(1.))) as usize)
                .clamp(1, 256),
            cols: (((bounds.size.width - PADDING * 2. - px(4.)) / width.max(px(1.))) as usize)
                .clamp(2, 512),
            first: 0,
            history: 0,
        };
        let mut lines = Vec::new();
        let mut cursor = None;
        if let Some(pty) = &self.pty {
            pty.resize(grid.rows, grid.cols);
            if let Ok(terminal) = pty.grid.lock() {
                let alternate = terminal.in_alternate_screen();
                grid.history = if alternate {
                    0
                } else {
                    terminal.scrollback_len()
                };
                grid.first = grid.history.saturating_sub(self.scroll.rows());
                let history_rows = (grid.history - grid.first).min(grid.rows);
                if !alternate {
                    lines.extend(
                        terminal
                            .scrollback_rows(grid.first, history_rows)
                            .map(<[Cell]>::to_vec),
                    );
                }
                lines.extend((0..grid.rows - history_rows).map(|row| {
                    (0..grid.cols)
                        .filter_map(|col| terminal.cell(row, col).copied())
                        .collect()
                }));
                if terminal.cursor_visible && (self.cursor_visible || !terminal.cursor_blinks()) {
                    let (row, column) = terminal.cursor();
                    cursor = Some((
                        row + grid.history - grid.first,
                        column,
                        terminal.cursor_shape(),
                    ));
                }
            }
        }
        self.layout.set(Some(grid));
        Frame {
            grid,
            lines,
            cursor,
            font,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        frame: &mut Frame,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(fill(bounds, self.colors.background));
            for (index, row) in frame.lines.iter().enumerate() {
                self.paint_row(frame, index, row, window, cx);
            }
        });
    }
}

impl TerminalScreenElement {
    fn paint_row(
        &self,
        frame: &Frame,
        row: usize,
        cells: &[Cell],
        window: &mut Window,
        cx: &mut App,
    ) {
        let grid = frame.grid;
        let mut col = 0;
        while col < cells.len() {
            let (_, bg) = self.cell_colors(cells[col]);
            let width = cells[col..]
                .iter()
                .take_while(|cell| self.cell_colors(**cell).1 == bg)
                .count();
            if bg != self.colors.background {
                window.paint_quad(fill(grid.region(row, col, width), bg));
            }
            col += width;
        }

        if let Some((anchor, head)) = self.selection.filter(|(a, b)| a != b) {
            let (start, end) = (anchor.min(head), anchor.max(head));
            let line = grid.first + row;
            if (start.0..=end.0).contains(&line) {
                let left = if line == start.0 { start.1 } else { 0 };
                let right = if line == end.0 { end.1 } else { cells.len() };
                if right > left {
                    window.paint_quad(quad(
                        grid.region(row, left, right - left),
                        px(2.),
                        self.colors.selection,
                        px(0.),
                        self.colors.selection,
                        BorderStyle::Solid,
                    ));
                }
            }
        }

        let caret = frame.cursor.filter(|(index, _, _)| *index == row);
        if let Some((_, col, shape)) = caret {
            let width = 1 + usize::from(cells.get(col).is_some_and(Cell::is_wide));
            let mut rect = grid.region(row, col, width);
            match shape {
                CursorShape::Block => {}
                CursorShape::Beam => rect.size.width = px(1.5),
                CursorShape::Underline => {
                    rect.origin.y += rect.size.height - px(2.);
                    rect.size.height = px(2.);
                }
            }
            window.paint_quad(fill(rect, self.colors.accent));
        }

        let block_cursor = caret
            .filter(|(_, _, shape)| *shape == CursorShape::Block)
            .map(|(_, column, _)| column);
        let mut cache = self.row_cache.borrow_mut();
        if cache.width != Some(grid.cell.width) {
            cache.width = Some(grid.cell.width);
            cache.clear();
        }
        if cache.rows.len() <= row {
            cache.rows.resize_with(row + 1, || None);
        }
        let entry = &mut cache.rows[row];
        if !entry
            .as_ref()
            .is_some_and(|cached| cached.cells == cells && cached.block_cursor == block_cursor)
        {
            *entry = Some(CachedRow {
                cells: cells.to_vec(),
                block_cursor,
                lines: self.shape_row(frame, cells, block_cursor, window),
            });
        }
        if let Some(cached) = entry {
            for (col, line) in &cached.lines {
                let origin = grid.region(row, *col, 1).origin;
                let _ = line.paint(origin, grid.cell.height, TextAlign::Left, None, window, cx);
            }
        }
    }

    fn shape_row(
        &self,
        frame: &Frame,
        cells: &[Cell],
        block_cursor: Option<usize>,
        window: &Window,
    ) -> Vec<(usize, ShapedLine)> {
        let mut lines = Vec::new();
        let mut col = 0;
        while col < cells.len() {
            if cells[col].is_wide_continuation() {
                col += 1;
                continue;
            }
            let wide = cells[col].is_wide();
            let start = col;
            let mut text = String::new();
            let mut runs: Vec<TextRun> = Vec::new();
            while col < cells.len()
                && (col == start
                    || !wide && !cells[col].is_wide() && !cells[col].is_wide_continuation())
            {
                let cell = cells[col];
                let (fg, _) = self.cell_colors(cell);
                let fg = if block_cursor == Some(col) {
                    self.colors.background
                } else {
                    fg
                };
                let mut font = frame.font.clone();
                if cell.attrs.has(Attrs::BOLD) {
                    font.weight = FontWeight::BOLD;
                }
                if cell.attrs.has(Attrs::ITALIC) {
                    font.style = FontStyle::Italic;
                }
                let mut run = TextRun {
                    len: cell.ch.len_utf8(),
                    font,
                    color: fg.into(),
                    ..Default::default()
                };
                if cell.attrs.has(Attrs::UNDERLINE) {
                    run.underline = Some(UnderlineStyle {
                        thickness: px(1.),
                        color: Some(fg.into()),
                        wavy: false,
                    });
                }
                text.push(cell.ch);
                if let Some(last) = runs.last_mut().filter(|last| {
                    last.color == run.color
                        && last.font == run.font
                        && last.underline == run.underline
                }) {
                    last.len += run.len;
                } else {
                    runs.push(run);
                }
                col += 1;
            }
            if !text.trim().is_empty() || runs.iter().any(|run| run.underline.is_some()) {
                let line = window.text_system().shape_line(
                    text.into(),
                    FONT_SIZE,
                    &runs,
                    (!wide).then_some(frame.grid.cell.width),
                );
                lines.push((start, line));
            }
        }
        lines
    }

    fn cell_colors(&self, cell: Cell) -> (Rgba, Rgba) {
        let fg = self.colors.resolve(cell.fg, self.colors.foreground);
        let bg = self.colors.resolve(cell.bg, self.colors.background);
        if cell.attrs.has(Attrs::HIDDEN) {
            (bg, bg)
        } else if cell.attrs.has(Attrs::REVERSE) {
            (bg, fg)
        } else {
            (fg, bg)
        }
    }
}

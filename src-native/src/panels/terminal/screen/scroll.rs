use super::*;
use gpui_kit::base::ScrollbarHandle;

#[derive(Clone)]
pub(super) struct TerminalScroll {
    layout: Rc<Slot<Option<paint::GridLayout>>>,
    rows: Rc<Slot<usize>>,
}

impl TerminalScroll {
    pub fn new(layout: Rc<Slot<Option<paint::GridLayout>>>) -> Self {
        Self {
            layout,
            rows: Rc::default(),
        }
    }

    pub fn rows(&self) -> usize {
        self.rows.get()
    }

    pub fn set_rows(&self, rows: usize) {
        self.rows.set(rows);
    }
}

impl ScrollbarHandle for TerminalScroll {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.layout
            .get()
            .map_or_else(Bounds::default, |grid| grid.bounds)
    }

    fn offset(&self) -> Point<Pixels> {
        self.layout.get().map_or_else(Point::default, |grid| {
            point(
                px(0.),
                -(grid.history.saturating_sub(self.rows()) * grid.cell.height),
            )
        })
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        if let Some(grid) = self.layout.get() {
            let from_top = (-offset.y / grid.cell.height).round() as usize;
            self.set_rows(grid.history.saturating_sub(from_top));
        }
    }

    fn content_size(&self) -> Size<Pixels> {
        self.layout.get().map_or_else(Size::default, |grid| {
            size(
                grid.bounds.size.width,
                grid.bounds.size.height + grid.history * grid.cell.height,
            )
        })
    }
}

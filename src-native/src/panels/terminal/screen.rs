use super::*;
use crate::terminal_pty::NativePtySession;
use std::{
    cell::{Cell as Slot, RefCell},
    rc::Rc,
    sync::Arc,
};

mod paint;

mod input;
mod scroll;
use scroll::TerminalScroll;

pub(crate) struct TerminalScreenView {
    focus: FocusHandle,
    pty: Option<Arc<NativePtySession>>,
    revision: u64,
    colors: paint::Colors,
    layout: Rc<Slot<Option<paint::GridLayout>>>,
    row_cache: Rc<RefCell<paint::RowCache>>,
    scroll: TerminalScroll,
    selection: Option<(paint::CellPoint, paint::CellPoint)>,
    dragging: bool,
    blink_visible: bool,
    active: bool,
    search: Option<input::TerminalSearch>,
}

impl TerminalScreenView {
    pub(crate) fn new(theme: &crate::theme::Theme, cx: &mut Context<Self>) -> Self {
        cx.spawn(async |view, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(500))
                .await;
            if view
                .update(cx, |view, cx| {
                    if view.active && view.scroll.rows() == 0 {
                        view.blink_visible = !view.blink_visible;
                        cx.notify();
                    }
                })
                .is_err()
            {
                break;
            }
        })
        .detach();
        let layout = Rc::default();
        let scroll = TerminalScroll::new(Rc::clone(&layout));
        Self {
            focus: cx.focus_handle(),
            pty: None,
            revision: 0,
            colors: paint::Colors::new(theme),
            layout,
            row_cache: Rc::default(),
            scroll,
            selection: None,
            dragging: false,
            blink_visible: true,
            active: false,
            search: None,
        }
    }

    pub(crate) fn synchronize(&mut self, state: &HadesNativeState, cx: &mut Context<Self>) {
        let pty = state.terminal.active_pty();
        let changed_session = match (&self.pty, &pty) {
            (Some(old), Some(new)) => !Arc::ptr_eq(old, new),
            (None, None) => false,
            _ => true,
        };
        if changed_session {
            self.scroll.set_rows(0);
            self.selection = None;
            self.dragging = false;
            self.search = None;
        }
        let revision = pty.as_ref().map_or(0, |pty| pty.revision());
        let colors = paint::Colors::new(&state.theme);
        let active = pty.is_some()
            && state.layout.bottom_open
            && !state.terminal.warp_mode
            && state.layout.focused == FocusedPanel::Terminal
            && state.layout.bottom_tab == crate::domain::layout::BottomPanelTab::Terminal;
        if changed_session
            || revision != self.revision
            || colors != self.colors
            || active != self.active
        {
            if revision != self.revision && self.scroll.rows() == 0 && !self.dragging {
                self.selection = None;
            }
            if revision != self.revision || active != self.active {
                self.blink_visible = true;
            }
            if changed_session || colors != self.colors {
                self.row_cache.borrow_mut().clear();
            }
            self.pty = pty;
            self.revision = revision;
            self.colors = colors;
            self.active = active;
            cx.notify();
        }
    }
}

impl Focusable for TerminalScreenView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TerminalScreenView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("terminal-screen")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .relative()
            .overflow_hidden()
            .cursor_text()
            .track_focus(&self.focus)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    window.focus(&view.focus, cx);
                    view.selection = view.layout.get().map(|grid| {
                        let point = grid.cell_at(event.position);
                        (point, point)
                    });
                    view.dragging = true;
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, _, cx| {
                if let (true, Some((anchor, _)), Some(grid)) =
                    (view.dragging, view.selection, view.layout.get())
                {
                    view.selection = Some((anchor, grid.cell_at(event.position)));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _, _, _| view.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|view, _, _, _| view.dragging = false),
            )
            .on_scroll_wheel(cx.listener(|view, event: &ScrollWheelEvent, _, cx| {
                if let Some(grid) = view.layout.get() {
                    let delta = event.delta.pixel_delta(grid.cell.height).y / grid.cell.height;
                    if delta != 0.0 && grid.history > 0 {
                        let rows = view
                            .scroll
                            .rows()
                            .saturating_add_signed(if delta > 0.0 {
                                delta.ceil() as isize
                            } else {
                                delta.floor() as isize
                            })
                            .min(grid.history);
                        view.scroll.set_rows(rows);
                        cx.stop_propagation();
                        cx.notify();
                    }
                }
            }))
            .children(self.search_row())
            .child(paint::TerminalScreenElement {
                pty: self.pty.clone(),
                colors: self.colors,
                layout: self.layout.clone(),
                row_cache: self.row_cache.clone(),
                scroll: self.scroll.clone(),
                selection: self.selection,
                cursor_visible: self.active && self.blink_visible,
            })
            .child(gpui_kit::base::Scrollbar::vertical(&self.scroll))
    }
}

pub(super) fn render(state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
    if state.terminal.active_pty().is_some() {
        return state
            .terminal
            .screen_view
            .clone()
            .map_or_else(|| div().into_any_element(), |view| view.into_any_element());
    }
    div()
        .flex_1()
        .bg(state.theme.bg_editor)
        .p_3()
        .child(
            div()
                .id("terminal-open-shell")
                .text_sm()
                .text_color(state.theme.accent)
                .cursor_pointer()
                .child("Open a shell")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.state.ensure_pty();
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

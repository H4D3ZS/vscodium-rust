//! Whiteboard — freehand drawing.
//!
//! Ported from upstream's `WhiteboardPane`. The model
//! (`domain::workspace::whiteboard`) owns strokes, undo and persistence in
//! normalised board coordinates; this binds the pointer to it and draws.
//!
//! ponytail: strokes are drawn as a run of small round divs, one per sampled
//! point, because this shell has no path primitive — every visual in it is
//! built from divs. The model's sampling threshold keeps consecutive dots
//! overlapping, so a stroke reads as continuous. Ceiling: a very long drawing
//! becomes a lot of elements; if that ever bites, group a stroke into one
//! painted path via gpui's `canvas` paint callback and keep the same model.

use crate::app_state::HadesNativeState;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;
use ::engine::domain::workspace::whiteboard as wb;

/// Palette offered in the toolbar.
const COLORS: [u32; 6] = [0xe6e7e9, 0x388bfd, 0x22c55e, 0xf59e0b, 0xef4444, 0xa371f7];

/// Bounds of the drawing surface, filled by a `canvas` child so pointer
/// positions can be mapped into board coordinates.
fn bounds_slot() -> &'static std::sync::RwLock<(f32, f32, f32, f32)> {
    static B: std::sync::OnceLock<std::sync::RwLock<(f32, f32, f32, f32)>> =
        std::sync::OnceLock::new();
    B.get_or_init(|| std::sync::RwLock::new((0.0, 0.0, 0.0, 0.0)))
}

/// Window position -> board coordinates, or None when the surface has no size
/// yet or the pointer is outside it.
fn to_board(pos: Point<Pixels>) -> Option<wb::Point> {
    let (ox, oy, w, h) = *bounds_slot().read().ok()?;
    if w <= 1.0 || h <= 1.0 {
        return None;
    }
    let x: f32 = pos.x.into();
    let y: f32 = pos.y.into();
    Some(wb::Point {
        x: ((x - ox) / w).clamp(0.0, 1.0),
        y: ((y - oy) / h).clamp(0.0, 1.0),
    })
}

pub fn render_whiteboard_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let board = &state.whiteboard.board;
    let color = state.whiteboard.color;
    let width = state.whiteboard.width;
    let (_, _, box_w, box_h) = *bounds_slot().read().map(|b| b).unwrap_or_else(|_| {
        panic!("bounds slot poisoned")
    });
    // Dot diameter in pixels, from the stroke width and the surface size.
    let scale = box_w.min(box_h).max(1.0);

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_2()
        .gap_1p5()
        .overflow_hidden()
        // ── Toolbar ──
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .children(COLORS.into_iter().map(|c| {
                    let active = c == color;
                    div()
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded_full()
                        .bg(rgb(c))
                        .border_2()
                        .border_color(if active { theme.text_primary } else { theme.border_subtle })
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| {
                                this.state.whiteboard.color = c;
                                cx.notify();
                            }),
                        )
                }))
                .children([0.004f32, 0.009, 0.02].into_iter().map(|wd| {
                    let active = (wd - width).abs() < 0.0005;
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(22.0))
                        .h(px(18.0))
                        .rounded(px(4.0))
                        .bg(if active { theme.bg_active } else { theme.bg_raised })
                        .border_1()
                        .border_color(theme.border_subtle)
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| {
                                this.state.whiteboard.width = wd;
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .w(px((wd * 220.0).max(2.0)))
                                .h(px((wd * 220.0).max(2.0)))
                                .rounded_full()
                                .bg(theme.text_primary),
                        )
                }))
                .child(
                    div()
                        .ml_auto()
                        .flex()
                        .flex_row()
                        .gap_1()
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.state.whiteboard_undo();
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::Undo, theme.text_subtle)),
                        )
                        .child(
                            div()
                                .p_1()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _e, _w, cx| {
                                        this.state.whiteboard_clear();
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::Trash, theme.text_subtle)),
                        ),
                ),
        )
        // ── Surface ──
        .child(
            div()
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .rounded(px(5.0))
                .bg(rgb(0x0b0e16))
                .border_1()
                .border_color(theme.border_subtle)
                .overflow_hidden()
                .cursor_pointer()
                .child(
                    canvas(
                        |bounds, _window, _cx| {
                            if let Ok(mut b) = bounds_slot().write() {
                                *b = (
                                    bounds.origin.x.into(),
                                    bounds.origin.y.into(),
                                    bounds.size.width.into(),
                                    bounds.size.height.into(),
                                );
                            }
                        },
                        |_b, _, _w, _cx| {},
                    )
                    .size_full()
                    .absolute()
                    .inset_0(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _w, cx| {
                        if let Some(p) = to_board(event.position) {
                            this.state.whiteboard_begin(p);
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _w, cx| {
                    // Only while the button is held: a hover must not draw.
                    if !event.dragging() || !this.state.whiteboard.drawing {
                        return;
                    }
                    if let Some(p) = to_board(event.position) {
                        this.state.whiteboard.board.extend(p);
                        cx.notify();
                    }
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _e: &MouseUpEvent, _w, cx| {
                        this.state.whiteboard_end();
                        cx.notify();
                    }),
                )
                // Every sampled point as a dot; overlapping, so a stroke reads
                // as a line. See the ponytail note at the top of this file.
                .children(board.strokes.iter().flat_map(|stroke| {
                    let d = (stroke.width * scale).max(2.0);
                    let c = stroke.color;
                    stroke.points.iter().map(move |pt| {
                        div()
                            .absolute()
                            .left(px(pt.x * box_w - d / 2.0))
                            .top(px(pt.y * box_h - d / 2.0))
                            .w(px(d))
                            .h(px(d))
                            .rounded_full()
                            .bg(rgb(c))
                    })
                }))
                .children(board.is_empty().then(|| {
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child("Drag to draw. Saved with the workspace.")
                })),
        )
}

pub struct WhiteboardPanel;

impl crate::panels::traits::WorkbenchPanel for WhiteboardPanel {
    fn id(&self) -> &'static str {
        "whiteboard"
    }

    fn title(&self) -> &'static str {
        "WHITEBOARD"
    }

    fn icon(&self) -> IconName {
        IconName::Palette
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_whiteboard_panel(state, cx).into_any_element()
    }
}

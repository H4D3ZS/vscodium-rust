//! Disk-usage treemap panel.
//!
//! Ported from upstream's `TreemappingPane`. The engine
//! (`domain::workspace::treemap`) does the walk and the squarified layout; this
//! draws the tiles, descends into a directory on click, and opens a file in the
//! editor on click.
//!
//! The walk is seconds on a large repo, so it runs on a worker thread and the
//! result lands in a shared slot the render tick picks up.

use crate::app_state::HadesNativeState;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;
use ::engine::domain::workspace::treemap as tm;

#[derive(Clone, Default)]
struct Scan {
    dir: std::path::PathBuf,
    entries: Vec<tm::Entry>,
    scanning: bool,
    /// Set when the directory could not be read.
    note: String,
}

fn slot() -> &'static std::sync::RwLock<Scan> {
    static SLOT: std::sync::OnceLock<std::sync::RwLock<Scan>> = std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::RwLock::new(Scan::default()))
}

/// Pixel bounds of the tile area, filled by a `canvas` child so the layout can
/// use the real size on the next frame.
fn bounds_slot() -> &'static std::sync::RwLock<(f32, f32)> {
    static B: std::sync::OnceLock<std::sync::RwLock<(f32, f32)>> = std::sync::OnceLock::new();
    B.get_or_init(|| std::sync::RwLock::new((0.0, 0.0)))
}

fn read() -> Scan {
    slot().read().map(|s| s.clone()).unwrap_or_default()
}

/// Walk `dir` off the UI thread and publish the result.
pub fn scan_dir(dir: std::path::PathBuf) {
    if let Ok(mut s) = slot().write() {
        s.dir = dir.clone();
        s.scanning = true;
        s.note.clear();
    }
    std::thread::spawn(move || {
        let entries = tm::scan(&dir);
        if let Ok(mut s) = slot().write() {
            // A later click may have moved on; only publish for the live dir.
            if s.dir == dir {
                s.note = if entries.is_empty() {
                    "Nothing readable here.".to_string()
                } else {
                    String::new()
                };
                s.entries = entries;
                s.scanning = false;
            }
        }
    });
}

/// Colour per tile, cycled so neighbours are distinguishable without a legend.
fn tile_color(index: usize, is_dir: bool) -> Rgba {
    const DIRS: [u32; 6] = [0x1f6feb, 0x8957e5, 0x0e7490, 0x9e6a03, 0x6e7781, 0x1a7f37];
    const FILES: [u32; 6] = [0x388bfd, 0xa371f7, 0x22a7c4, 0xd29922, 0x8b949e, 0x2ea043];
    let table = if is_dir { DIRS } else { FILES };
    rgb(table[index % table.len()])
}

pub fn render_treemap_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let scan = read();

    // First open: start on the workspace root.
    if scan.dir.as_os_str().is_empty() && state.workspace.is_open && state.workspace.root.is_dir() {
        scan_dir(state.workspace.root.clone());
    }

    let total: u64 = scan.entries.iter().map(|e| e.size).sum();
    let files: u64 = scan.entries.iter().map(|e| e.files).sum();
    // Tiny entries are unclickable and unreadable; summarise the tail instead.
    let shown: Vec<&tm::Entry> = scan
        .entries
        .iter()
        .filter(|e| total == 0 || e.size * 400 >= total)
        .take(60)
        .collect();
    let hidden = scan.entries.len() - shown.len();

    let (box_w, box_h) = bounds_slot().read().map(|b| *b).unwrap_or((0.0, 0.0));
    let sizes: Vec<u64> = shown.iter().map(|e| e.size.max(1)).collect();
    let tiles = if box_w > 1.0 && box_h > 1.0 {
        tm::squarify(&sizes, box_w, box_h)
    } else {
        Vec::new()
    };

    let at_root = state.workspace.is_open && scan.dir == state.workspace.root;
    let dir_label = scan
        .dir
        .strip_prefix(&state.workspace.root)
        .map(|p| {
            if p.as_os_str().is_empty() {
                ".".to_string()
            } else {
                p.to_string_lossy().to_string()
            }
        })
        .unwrap_or_else(|_| scan.dir.to_string_lossy().to_string());

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_2()
        .gap_2()
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(theme.bg_raised)
                        .border_1()
                        .border_color(theme.border_subtle)
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .text_xs()
                        .text_color(if at_root { theme.text_subtle } else { theme.text_primary })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _e, _w, cx| {
                                let current = read().dir;
                                if let Some(parent) = current.parent() {
                                    // Never climb above the workspace.
                                    if current != this.state.workspace.root {
                                        scan_dir(parent.to_path_buf());
                                    }
                                }
                                cx.notify();
                            }),
                        )
                        .child("↑ up"),
                )
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(dir_label),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_subtle)
                        .child(if scan.scanning {
                            "scanning…".to_string()
                        } else {
                            format!("{} · {files} files", tm::format_size(total))
                        }),
                )
                .child(
                    div()
                        .p_1()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_t, _e, _w, cx| {
                                scan_dir(read().dir);
                                cx.notify();
                            }),
                        )
                        .child(icon_12(IconName::RefreshCw, theme.text_subtle)),
                ),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .min_h(px(0.0))
                .rounded(px(5.0))
                .bg(theme.bg_editor)
                .border_1()
                .border_color(theme.border_subtle)
                .overflow_hidden()
                // Measures the box so the next frame lays tiles out at the
                // real size; gpui gives no size during element construction.
                .child(
                    canvas(
                        |bounds, _window, _cx| {
                            if let Ok(mut b) = bounds_slot().write() {
                                *b = (bounds.size.width.into(), bounds.size.height.into());
                            }
                        },
                        |_b, _, _w, _cx| {},
                    )
                    .size_full()
                    .absolute()
                    .inset_0(),
                )
                .children(tiles.into_iter().filter_map(|t| {
                    let entry = shown.get(t.index)?;
                    let name = entry.name.clone();
                    let size = tm::format_size(entry.size);
                    let path = entry.path.clone();
                    let is_dir = entry.is_dir;
                    // Only a tile with room for them gets labels.
                    let roomy = t.w > 56.0 && t.h > 28.0;
                    Some(
                        div()
                            .absolute()
                            .left(px(t.x))
                            .top(px(t.y))
                            .w(px(t.w.max(1.0)))
                            .h(px(t.h.max(1.0)))
                            .p_1()
                            .overflow_hidden()
                            .bg(tile_color(t.index, is_dir))
                            .border_1()
                            .border_color(rgba(0x00000055))
                            .cursor_pointer()
                            .hover(|s| s.border_color(rgb(0xffffff)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _e, _w, cx| {
                                    if is_dir {
                                        scan_dir(path.clone());
                                    } else {
                                        this.state.open_file(&path.to_string_lossy());
                                    }
                                    cx.notify();
                                }),
                            )
                            .children(roomy.then(|| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(0xffffff))
                                            .child(name),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(rgba(0xffffffcc))
                                            .child(size),
                                    )
                            })),
                    )
                })),
        )
        .children((hidden > 0).then(|| {
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child(format!("{hidden} smaller entries not shown"))
        }))
        .children((!scan.note.is_empty()).then(|| {
            div().text_xs().text_color(theme.text_subtle).child(scan.note.clone())
        }))
}

pub struct TreemapPanel;

impl crate::panels::traits::WorkbenchPanel for TreemapPanel {
    fn id(&self) -> &'static str {
        "treemap"
    }

    fn title(&self) -> &'static str {
        "DISK MAP"
    }

    fn icon(&self) -> IconName {
        IconName::LayoutDashboard
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_treemap_panel(state, cx).into_any_element()
    }
}

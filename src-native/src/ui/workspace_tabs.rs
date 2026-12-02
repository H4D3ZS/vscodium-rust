use crate::app_state::HadesNativeState;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

#[derive(Default)]
pub(crate) struct TabStrip {
    pub scroll: ScrollHandle,
    selected: Option<usize>,
    width: f32,
}

impl TabStrip {
    pub fn reveal_selection(&mut self, selected: Option<usize>, width: f32) {
        if let Some(index) = selected.filter(|_| self.selected != selected || width < self.width) {
            self.scroll.scroll_to_item(index);
        }
        self.selected = selected;
        self.width = width;
    }
}

#[derive(Default)]
pub(crate) struct WorkspaceTabStrips {
    pub editor: TabStrip,
    pub bottom: TabStrip,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MarkdownView {
    Source,
    Reader,
    Side,
}

pub(super) fn markdown_view_controls(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> Option<impl IntoElement> {
    let tab = state.active_tab()?;
    if tab.language() != "markdown" {
        return None;
    }
    let current = if tab.markdown_reader_mode {
        MarkdownView::Reader
    } else if state.markdown_preview.is_open {
        MarkdownView::Side
    } else {
        MarkdownView::Source
    };
    let theme = &state.theme;
    Some(
        div()
            .flex()
            .items_center()
            .h(px(26.0))
            .gap_0p5()
            .px_0p5()
            .rounded(px(4.0))
            .bg(theme.bg_raised)
            .children(
                [
                    (MarkdownView::Source, "Source", IconName::Code),
                    (MarkdownView::Reader, "Preview", IconName::FileText),
                    (MarkdownView::Side, "Side", IconName::Columns2),
                ]
                .into_iter()
                .map(|(mode, label, icon)| {
                    let selected = mode == current;
                    let fg = if selected {
                        theme.text_primary
                    } else {
                        theme.text_muted
                    };
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(if selected { theme.bg_active } else { rgba(0) })
                        .hover(|d| d.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, _, _, cx| {
                                if let Some(tab) = view.state.active_tab_mut() {
                                    tab.markdown_reader_mode = mode == MarkdownView::Reader;
                                }
                                view.state.markdown_preview.is_open = mode == MarkdownView::Side;
                                cx.notify();
                            }),
                        )
                        .child(icon_12(icon, fg))
                        .child(div().text_xs().text_color(fg).child(label))
                }),
            ),
    )
}

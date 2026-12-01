//! The RE tab: tab strip, filter box, table body and the decompile pane.

use super::session::{ReSession, Tab};
use super::tables::{rows, Row, Tone};
use super::PREFIX;
use crate::app_state::{HadesNativeState, TextFieldCapture};
use crate::theme::Theme;
use crate::HadesAppView;
use gpui_kit::gpui::*;

const MONO: &str = "Cascadia Code, Menlo, Consolas, monospace";
const MAX_CODE_LINES: usize = 600;

pub fn button(theme: &Theme, label: impl Into<SharedString>, active: bool) -> Div {
    div()
        .px_2()
        .py_0p5()
        .rounded(px(4.0))
        .text_xs()
        .cursor_pointer()
        .bg(if active {
            theme.bg_active
        } else {
            theme.bg_raised
        })
        .text_color(if active {
            theme.text_primary
        } else {
            theme.text_muted
        })
        .border_1()
        .border_color(theme.border_subtle)
        .hover(|s| s.bg(theme.bg_hover).text_color(theme.text_primary))
        .child(label.into())
}

/// Center-area view when the active tab is an RE tab.
pub fn render_active_tab(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> Option<AnyElement> {
    let key = state.active_tab()?.path.clone();
    key.starts_with(PREFIX).then(|| render(state, &key, cx))
}

fn render(state: &HadesNativeState, key: &str, cx: &mut Context<HadesAppView>) -> AnyElement {
    let theme = &state.theme;
    let Some(s) = state.re.sessions.get(key) else {
        return div()
            .p_4()
            .text_color(theme.text_muted)
            .child("Analysis closed.")
            .into_any_element();
    };
    let message = |text: String, color: Rgba| {
        div()
            .p_4()
            .text_xs()
            .text_color(color)
            .child(text)
            .into_any_element()
    };
    let Some(result) = s.report.get() else {
        s.poller.schedule(cx);
        return message(
            format!("Analyzing {} \u{2026}", s.path.display()),
            theme.text_subtle,
        );
    };
    let report = match &*result {
        Ok(r) => r.clone(),
        Err(e) => return message(format!("Cannot analyze: {e}"), theme.status_yellow),
    };
    let body = body(state, s, key, rows(&report, s.tab, &state.re.filter), cx);
    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_editor)
        .child(toolbar(state, s, key, cx))
        .child(body)
        .children(
            s.decompilation
                .as_ref()
                .map(|_| decompile_pane(state, s, key, cx)),
        )
        .into_any_element()
}

fn toolbar(
    state: &HadesNativeState,
    s: &ReSession,
    key: &str,
    cx: &mut Context<HadesAppView>,
) -> Div {
    let theme = &state.theme;
    let capturing = state.text_capture == TextFieldCapture::ReFilter;
    let mut bar = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_1()
        .px_2()
        .py_1()
        .bg(theme.bg_titlebar)
        .border_b_1()
        .border_color(theme.border_subtle);
    for tab in Tab::ALL {
        let k = key.to_string();
        bar = bar.child(button(theme, tab.label(), s.tab == tab).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                this.state.re_set_tab(&k, tab);
                cx.notify();
            }),
        ));
    }
    let q = &state.re.filter;
    bar.child(
        div()
            .w(px(180.0))
            .px_2()
            .py_0p5()
            .rounded(px(4.0))
            .bg(theme.bg_input)
            .border_1()
            .border_color(if capturing {
                theme.border_focus
            } else {
                theme.border_subtle
            })
            .text_xs()
            .cursor_pointer()
            .text_color(if q.is_empty() {
                theme.text_subtle
            } else {
                theme.text_primary
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _e: &MouseDownEvent, _w, cx| {
                    this.state.text_capture = TextFieldCapture::ReFilter;
                    cx.notify();
                }),
            )
            .child(if q.is_empty() {
                "filter".to_string()
            } else {
                q.clone()
            }),
    )
}

fn tone_color(theme: &Theme, tone: Tone) -> Rgba {
    match tone {
        Tone::Normal => theme.text_primary,
        Tone::Muted => theme.text_subtle,
        Tone::Warn => theme.status_yellow,
        Tone::Bad => rgb(0xf87171),
    }
}

fn body(
    state: &HadesNativeState,
    s: &ReSession,
    key: &str,
    data: Vec<Row>,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;
    let hint =
        (s.tab == Tab::Functions).then(|| "click a function to decompile (needs Ghidra or IDA)");
    let list: Vec<AnyElement> = data
        .into_iter()
        .map(|r| {
            let mut line = div()
                .px_3()
                .h(px(20.0))
                .flex()
                .items_center()
                .text_color(tone_color(theme, r.tone))
                .child(r.text);
            if let Some(name) = r.click {
                let k = key.to_string();
                let selected = s.selected.as_deref() == Some(name.as_str());
                let hover = theme.bg_hover;
                line = line
                    .cursor_pointer()
                    .hover(move |st| st.bg(hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                            this.state.re_decompile(&k, &name, false);
                            cx.notify();
                        }),
                    );
                if selected {
                    line = line.bg(theme.bg_active);
                }
            }
            line.into_any_element()
        })
        .collect();
    div()
        .id("re-body")
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .font_family(MONO)
        .text_xs()
        .children(hint.map(|h| div().px_3().py_1().text_color(theme.text_subtle).child(h)))
        .children(list)
        .into_any_element()
}

fn decompile_pane(
    state: &HadesNativeState,
    s: &ReSession,
    key: &str,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let theme = &state.theme;
    let d = s.decompilation.as_ref().expect("checked by caller");
    let text = match d.job.get() {
        None => {
            s.poller.schedule(cx);
            "Working (Ghidra analysis can take minutes) \u{2026}".to_string()
        }
        Some(r) => match &*r {
            Ok(code) => code
                .lines()
                .take(MAX_CODE_LINES)
                .collect::<Vec<_>>()
                .join("\n"),
            Err(e) => e.clone(),
        },
    };
    let (k1, k2, k3) = (key.to_string(), key.to_string(), key.to_string());
    let (name, asm) = (d.function.clone(), d.asm);
    let (n1, n2) = (name.clone(), name.clone());
    div()
        .flex()
        .flex_col()
        .h(px(280.0))
        .border_t_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .px_2()
                .py_1()
                .bg(theme.bg_titlebar)
                .child(div().text_xs().text_color(theme.text_muted).child(format!(
                    "{} {}",
                    if asm { "disassembly" } else { "pseudocode" },
                    name
                )))
                .child(button(theme, "Pseudocode", !asm).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                        this.state.re_decompile(&k1, &n1, false);
                        cx.notify();
                    }),
                ))
                .child(button(theme, "Assembly", asm).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                        this.state.re_decompile(&k2, &n2, true);
                        cx.notify();
                    }),
                ))
                .child(button(theme, "Close", false).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                        this.state.re_close_decompilation(&k3);
                        cx.notify();
                    }),
                )),
        )
        .child(
            div()
                .id("re-code")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .p_2()
                .font_family(MONO)
                .text_xs()
                .text_color(theme.text_primary)
                .child(text),
        )
        .into_any_element()
}

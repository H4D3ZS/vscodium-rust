// Markdown-to-GPUI Renderer for AI Chat Messages.
//
// Converts a subset of markdown text into GPUI element trees for rendering
// in the Agent Chat panel. Supports:
// - **bold** and *italic*
// - `inline code` and ```fenced code blocks```
// - # Headings (H1-H3)
// - - Bullet lists
// - 1. Numbered lists
// - > Blockquotes
// - Horizontal rules (---)
// - [links](url) (rendered as colored text)
//
// This is intentionally NOT a full markdown parser — it covers the output
// patterns of LLM chat responses. For full markdown, a crate like pulldown-cmark
// would be used, but we avoid the dependency to keep the binary lean.

use crate::editor::engine::tokenizer::TokenType;
use crate::theme::Theme;
use crate::ui::markdown_blocks::{parse, parse_cached, Block, CodeBlock, Inline};
use crate::HadesAppView;
use gpui_kit::gpui::*;

/// Render a finished message; its parse is cached across frames.
pub fn render_markdown(
    text: &str,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    render_blocks(&parse_cached(text), theme, cx)
}

/// Render text that is still streaming, which changes too often to cache.
pub fn render_markdown_live(
    text: &str,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    crate::panels::visual::while_live(|| render_blocks(&parse(text), theme, cx))
}

fn render_blocks(blocks: &[Block], theme: &Theme, cx: &mut Context<HadesAppView>) -> Div {
    let elements: Vec<AnyElement> = blocks
        .iter()
        .map(|block| render_block(block, theme, cx))
        .collect();
    div().flex().flex_col().gap_0p5().children(elements)
}

fn render_block(block: &Block, theme: &Theme, cx: &mut Context<HadesAppView>) -> AnyElement {
    match block {
        Block::Rule => div()
            .w_full()
            .h(px(1.0))
            .bg(theme.border_subtle)
            .my_1()
            .into_any_element(),
        // Empty line → spacing
        Block::Blank => div().h(px(4.0)).into_any_element(),
        Block::Heading(level, text) => {
            render_heading(*level, text.clone(), theme).into_any_element()
        }
        Block::Quote(text) => render_blockquote(text.clone(), theme).into_any_element(),
        Block::ListItem { number, spans } => {
            render_list_item(spans, *number, theme, cx).into_any_element()
        }
        Block::Paragraph(spans) => render_inline_text(spans, theme, cx),
        Block::Code(code) => crate::panels::visual::render_mermaid_block(code, theme, cx)
            .unwrap_or_else(|| render_code_block(code, theme, cx).into_any_element()),
    }
}

fn render_heading(level: usize, text: SharedString, theme: &Theme) -> impl IntoElement {
    let size_class = match level {
        1 => FontWeight::EXTRA_BOLD,
        2 => FontWeight::BOLD,
        _ => FontWeight::SEMIBOLD,
    };

    div()
        .text_color(theme.text_primary)
        .font_weight(size_class)
        .mt_1()
        .mb_0p5()
        .child(text)
}

fn render_blockquote(text: SharedString, theme: &Theme) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .child(
            div()
                .w(px(3.0))
                .h_full()
                .bg(theme.accent)
                .rounded_full()
                .mr_2(),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .italic()
                .child(text),
        )
}

fn render_list_item(
    spans: &[Inline],
    number: Option<usize>,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let bullet = match number {
        Some(num) => format!("{num}."),
        None => "•".to_string(),
    };

    div()
        .flex()
        .flex_row()
        .items_start()
        .pl_2()
        .child(
            div()
                .w(px(16.0))
                .text_xs()
                .text_color(theme.text_muted)
                .child(bullet),
        )
        .child(render_inline_text(spans, theme, cx))
}

fn render_code_block(
    code: &CodeBlock,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(6.0))
        .bg(theme.bg_app)
        .border_1()
        .border_color(theme.border_subtle)
        .my_1()
        .child(render_code_header(code, theme, cx))
        // Code content with syntax highlighted spans
        .child(
            div()
                .flex()
                .flex_col()
                .p_3()
                .text_xs()
                .font_family("Cascadia Code, Consolas, monospace")
                .text_color(theme.text_primary)
                .children(code.lines.iter().map(|spans| render_code_line(spans, theme))),
        )
}

/// Language label & Action Buttons header
fn render_code_header(
    code: &CodeBlock,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let source = code.source.clone();
    let label: SharedString = if code.lang.is_empty() {
        "code".into()
    } else {
        code.lang.clone()
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .h(px(26.0))
        .px_3()
        .border_b_1()
        .border_color(theme.border_subtle)
        .bg(theme.bg_card)
        .child(
            div().flex().items_center().gap_1p5().child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.accent)
                    .child(label),
            ),
        )
        .child(
            div().flex().flex_row().items_center().gap_2().child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_1p5()
                    .py_0p5()
                    .rounded(px(3.0))
                    .bg(theme.bg_raised)
                    .text_xs()
                    .text_color(theme.text_subtle)
                    .cursor_pointer()
                    .hover(|s| s.text_color(theme.text_primary).bg(theme.bg_hover))
                    .child("Copy")
                    .on_mouse_down(MouseButton::Left, cx.listener(move |_this, _e, _w, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(source.to_string()));
                        cx.notify();
                    })),
            ),
        )
}

fn render_code_line(spans: &[(TokenType, SharedString)], theme: &Theme) -> AnyElement {
    if spans.is_empty() {
        return div().h(px(14.0)).into_any_element();
    }
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .children(spans.iter().map(|(token_type, text)| {
            div()
                .text_color(token_color(token_type, theme))
                .child(text.clone())
        }))
        .into_any_element()
}

fn token_color(token_type: &TokenType, theme: &Theme) -> Rgba {
    match token_type {
        TokenType::Keyword => theme.syn_keyword,
        TokenType::Function | TokenType::Macro => theme.syn_function,
        TokenType::Type => theme.syn_type,
        TokenType::String => theme.syn_string,
        TokenType::Comment => theme.syn_comment,
        TokenType::Number => theme.syn_number,
        TokenType::Operator => theme.accent,
        TokenType::Punctuation => theme.text_muted,
        TokenType::Plain => theme.text_primary,
    }
}

/// Render parsed inline spans.
fn render_inline_text(
    parsed: &[Inline],
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    let mut spans: Vec<AnyElement> = parsed
        .iter()
        .map(|span| render_span(span, theme, cx))
        .collect();
    if spans.len() == 1 {
        spans.pop().unwrap()
    } else {
        div()
            .flex()
            .flex_row()
            .flex_wrap()
            .text_xs()
            .children(spans)
            .into_any_element()
    }
}

fn render_span(span: &Inline, theme: &Theme, cx: &mut Context<HadesAppView>) -> AnyElement {
    match span {
        Inline::Text(text) => div()
            .text_xs()
            .text_color(theme.text_primary)
            .child(text.clone())
            .into_any_element(),
        Inline::Code(code) => div()
            .px_1()
            .py_0p5()
            .rounded(px(3.0))
            .bg(theme.bg_app)
            .text_xs()
            .font_family("Cascadia Code, Consolas, monospace")
            .text_color(theme.accent)
            .child(code.clone())
            .into_any_element(),
        Inline::Bold(text) => div()
            .text_color(theme.text_primary)
            .font_weight(FontWeight::BOLD)
            .text_xs()
            .child(text.clone())
            .into_any_element(),
        Inline::Italic(text) => div()
            .text_color(theme.text_muted)
            .italic()
            .text_xs()
            .child(text.clone())
            .into_any_element(),
        Inline::Link { label, url } => render_link(label.clone(), url.clone(), theme, cx),
    }
}

fn render_link(
    label: SharedString,
    target: SharedString,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> AnyElement {
    div()
        .text_color(theme.accent)
        .text_xs()
        .cursor_pointer()
        .hover(|s| s.underline())
        .child(label)
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _e, _w, cx| {
            if target.is_empty() {
                return;
            }
            this.state.browser.url = target.to_string();
            this.state.browser.navigate(&target);
            this.state
                .set_activity(crate::app_state::ActivityTab::ExternalBrowser);
            this.state.left_sidebar_open = true;
            this.state
                .toast_manager
                .push_info(&format!("Opening in in-app browser: {target}"));
            cx.notify();
        }))
        .into_any_element()
}

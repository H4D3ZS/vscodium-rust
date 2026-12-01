//! Inline Mermaid preview for ```mermaid fences in agent chat.

use super::job::{Job, Poller};
use super::outcome::{self, Outcome};
use super::widgets::button;
use crate::panels::live_frame::painted;
use crate::theme::Theme;
use crate::ui::markdown_blocks::CodeBlock;
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use visual::mermaid::Diagram;

const CACHE_ENTRIES: usize = 12;
const PREVIEW_SCALE: f32 = 1.5;
const MAX_W: f32 = 520.0;
const MAX_H: f32 = 240.0;

#[derive(Default)]
struct PreviewCache {
    jobs: HashMap<u64, Job<Outcome>>,
    order: VecDeque<u64>,
}

impl PreviewCache {
    /// The render for `src`, started on first sight. `None` when throttled.
    fn get(&mut self, src: &str) -> Option<Job<Outcome>> {
        let mut h = DefaultHasher::new();
        src.hash(&mut h);
        let key = h.finish();
        if let Some(j) = self.jobs.get(&key) {
            return Some(j.clone());
        }
        let job = outcome::spawn(src.to_string(), PREVIEW_SCALE)?;
        self.jobs.insert(key, job.clone());
        self.order.push_back(key);
        while self.order.len() > CACHE_ENTRIES {
            if let Some(old) = self.order.pop_front() {
                self.jobs.remove(&old);
            }
        }
        Some(job)
    }
}

thread_local! {
    static CACHE: RefCell<PreviewCache> = RefCell::new(PreviewCache::default());
    static POLL: Poller = Poller::default();
    /// Set while a still-streaming message renders: its fences are incomplete,
    /// so previewing them would render a new partial diagram per token.
    static LIVE: Cell<bool> = const { Cell::new(false) };
}

/// Run `f` (a streaming-markdown render) with previews disabled.
pub fn while_live<R>(f: impl FnOnce() -> R) -> R {
    LIVE.with(|l| l.set(true));
    let r = f();
    LIVE.with(|l| l.set(false));
    r
}

/// A preview card for a mermaid fence, or `None` to use the plain code block.
pub fn render_mermaid_block(
    code: &CodeBlock,
    theme: &Theme,
    cx: &mut Context<HadesAppView>,
) -> Option<AnyElement> {
    if !code.lang.trim().eq_ignore_ascii_case("mermaid") || LIVE.with(Cell::get) {
        return None;
    }
    let job = CACHE.with(|c| c.borrow_mut().get(&code.source));
    let result = job.as_ref().and_then(Job::get);
    if result.is_none() {
        POLL.with(|p| p.schedule(cx));
    }
    let body: AnyElement = match result.as_deref() {
        Some(Outcome::Ready { image, natural, .. }) => {
            let s = (MAX_W / natural.0).min(MAX_H / natural.1).min(1.0);
            img(painted(image.clone()))
                .w(px(natural.0 * s))
                .h(px(natural.1 * s))
                .object_fit(ObjectFit::Fill)
                .into_any_element()
        }
        Some(Outcome::Failed(d)) => div()
            .text_xs()
            .text_color(theme.status_red)
            .child(format!(
                "Diagram has errors: {}",
                d.first().map(|d| d.to_string()).unwrap_or_default()
            ))
            .into_any_element(),
        None => div()
            .text_xs()
            .text_color(theme.text_subtle)
            .child("Rendering diagram…")
            .into_any_element(),
    };
    let (open_src, copy_src) = (code.source.clone(), code.source.clone());
    Some(
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap_1()
            .p_2()
            .my_1()
            .rounded(px(6.0))
            .bg(theme.bg_app)
            .border_1()
            .border_color(theme.border_subtle)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(theme.accent)
                            .child("mermaid"),
                    )
                    .child(button(theme, "Copy", false).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_this, _e: &MouseDownEvent, _w, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_src.to_string()));
                        }),
                    ))
                    .child(button(theme, "Open", false).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e: &MouseDownEvent, _w, cx| {
                            let d = Diagram {
                                title: "Chat diagram".into(),
                                code: open_src.to_string(),
                            };
                            this.state.open_mermaid_diagrams("Chat diagram", vec![d]);
                            cx.notify();
                        }),
                    )),
            )
            .child(body)
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::PreviewCache;

    #[test]
    fn same_source_is_rendered_once() {
        let mut c = PreviewCache::default();
        assert!(c.get("flowchart LR\nA-->B").is_some());
        assert!(c.get("flowchart LR\nA-->B").is_some());
        assert_eq!(c.order.len(), 1);
    }
}

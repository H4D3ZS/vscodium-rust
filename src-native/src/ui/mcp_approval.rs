//! Banner asking the user to approve MCP servers a workspace declares in
//! `.cursor/mcp.json` / `.kiro/settings/mcp.json`. Nothing starts until
//! "Approve" is clicked for that exact entry; any later edit asks again.

use crate::app_state::HadesNativeState;
use crate::HadesAppView;
use gpui_kit::gpui::*;

/// One row per pending server; empty when nothing waits for approval.
pub fn render_mcp_approval_banners(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> Vec<AnyElement> {
    let Some(services) = state.services.as_ref() else {
        return Vec::new();
    };
    let engine = services.state.ai.engine.clone();
    let theme = &state.theme;
    engine
        .pending_workspace_mcp()
        .into_iter()
        .map(|p| {
            let (name, hash, engine) = (p.name.clone(), p.hash.clone(), engine.clone());
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .w_full()
                .px_3()
                .py_1p5()
                .bg(rgba(0xeab30818))
                .border_b_1()
                .border_color(rgba(0xeab30840))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .child(format!(
                            "This folder wants to start MCP server \"{}\": {}",
                            p.name, p.summary
                        )),
                )
                .child(
                    div()
                        .px_2p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(theme.accent)
                        .text_xs()
                        .text_color(rgb(0xffffff))
                        .child("Approve")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _e, _w, cx| {
                                approve(engine.clone(), name.clone(), hash.clone());
                                this.state.status_message =
                                    format!("Approved MCP server \"{name}\".");
                                cx.notify();
                            }),
                        ),
                )
                .into_any_element()
        })
        .collect()
}

fn approve(engine: std::sync::Arc<::engine::ai_engine::Sentient>, name: String, hash: String) {
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        if let Err(e) = rt.block_on(engine.approve_workspace_mcp(&name, &hash)) {
            eprintln!("[mcp] approving '{name}' failed: {e:#}");
        }
    });
}

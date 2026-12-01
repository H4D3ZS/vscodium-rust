use super::*;

pub(super) fn render_overview_tab(
    state: &HadesNativeState,
    theme: &crate::theme::Theme,
) -> impl IntoElement {
    let workspace_open = state.workspace.is_open;
    let kortex_up = state.inference.server_running;
    let gate_summary = format!(
        "Terminal: {} · File write: {} · Plan approval: {}",
        if state.settings.auto_approve_terminal {
            "auto"
        } else {
            "ask"
        },
        if state.settings.auto_approve_file_write {
            "auto"
        } else {
            "ask"
        },
        if state.settings.require_plan_approval {
            "on"
        } else {
            "off"
        }
    );

    div()
        .flex()
        .flex_col()
        .gap_2p5()
        .child(render_audit_card(
            "Workspace",
            if workspace_open { "Open" } else { "No folder" },
            if workspace_open {
                theme.status_green
            } else {
                theme.text_muted
            },
            &if workspace_open {
                state.workspace.root.display().to_string()
            } else {
                "Open a folder to scan".to_string()
            },
            theme,
        ))
        .child(render_audit_card(
            "Kortex Inference Server",
            if kortex_up { "Listening" } else { "Stopped" },
            if kortex_up {
                theme.status_green
            } else {
                theme.text_muted
            },
            "127.0.0.1:8001 · no cloud relay",
            theme,
        ))
        .child(render_audit_card(
            "Agent Tool Permission Gate",
            &gate_summary,
            theme.accent,
            "Change these in Settings → Agent",
            theme,
        ))
        .child(render_audit_card(
            "Vector Indexing",
            "Not wired",
            theme.text_muted,
            "Workspace semantic search is not indexed; vector_search scores only in-memory chunks",
            theme,
        ))
}

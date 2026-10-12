//! Remote development over SSH.
//!
//! Ported from upstream's remote-connection wizard. The engine
//! (`domain::workspace::remote_ssh`) probes the host, mirrors the remote tree
//! locally, and runs commands over the same connection; this panel drives it
//! and opens the mirror as the workspace so the editor, indexer and LSPs all
//! work on real local files.
//!
//! Field editing uses the shell's `TextFieldCapture` mechanism: click a field
//! to take keystrokes, Esc or Tab to release.

use crate::app_state::HadesNativeState;
use crate::state::TextFieldCapture;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

// Logic lives in the engine crate so it is testable; this panel draws it.
pub use vscode_rust_app::domain::shell::remote::*;

/// Everything the panel shows. Background work writes it; render reads it.
fn bg<F>(fut: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    vscode_rust_app::event_sink::spawn_detached(fut);
}

fn slot() -> &'static std::sync::RwLock<RemoteState> {
    static SLOT: std::sync::OnceLock<std::sync::RwLock<RemoteState>> = std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::RwLock::new(RemoteState::default()))
}

/// Shared with the UI thread: `HadesNativeState` keeps the editable fields, and
/// this slot carries results produced by background work.
pub fn results() -> RemoteState {
    slot().read().map(|s| s.clone()).unwrap_or_default()
}

fn update_results(f: impl FnOnce(&mut RemoteState)) {
    if let Ok(mut s) = slot().write() {
        f(&mut s);
    }
}

pub fn probe(state: &RemoteState) {
    let (host, user, port) = (state.host.trim().to_string(), state.user.trim().to_string(), state.parsed_port());
    update_results(|r| {
        r.busy = true;
        r.status = format!("Probing {host}…");
    });
    bg(async move {
        let msg = match vscode_rust_app::domain::workspace::remote_ssh::probe(host, user, port).await {
            Ok(v) if v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) => {
                "Reachable — key auth accepted".to_string()
            }
            Ok(v) => format!(
                "Refused: {}",
                v.get("stderr").and_then(|x| x.as_str()).unwrap_or("unknown error")
            ),
            Err(e) => format!("Probe failed: {e}"),
        };
        update_results(|r| {
            r.busy = false;
            r.status = msg;
        });
    });
}

pub fn mount(state: &RemoteState, config_dir: std::path::PathBuf) {
    let (host, user, port, path) = (
        state.host.trim().to_string(),
        state.user.trim().to_string(),
        state.parsed_port(),
        state.path_or_home(),
    );
    let label = state.target();
    update_results(|r| {
        r.busy = true;
        r.status = "Mirroring remote tree (first sync can take a while)…".to_string();
    });
    bg(async move {
        match vscode_rust_app::domain::workspace::remote_ssh::mount(&config_dir, host, user, path, port).await {
            Ok(v) => {
                let local = v.get("local_path").and_then(|x| x.as_str()).unwrap_or_default().to_string();
                let remote = v.get("remote_path").and_then(|x| x.as_str()).unwrap_or_default().to_string();
                update_results(|r| {
                    r.busy = false;
                    r.status = format!("Mirrored to {local}");
                    r.mounted = Some(MountedRemote {
                        label,
                        local_mirror: local,
                        remote_path: remote,
                    });
                });
            }
            Err(e) => update_results(|r| {
                r.busy = false;
                r.status = format!("Mount failed: {e}");
            }),
        }
    });
}

pub fn sync(push: bool) {
    update_results(|r| {
        r.busy = true;
        r.status = if push { "Pushing local changes…" } else { "Pulling remote changes…" }.to_string();
    });
    bg(async move {
        use vscode_rust_app::domain::workspace::remote_ssh as rssh;
        let result = if push { rssh::push().await } else { rssh::pull().await };
        let msg = match result {
            Ok(_) => if push { "Pushed" } else { "Pulled" }.to_string(),
            Err(e) => format!("Sync failed: {e}"),
        };
        update_results(|r| {
            r.busy = false;
            r.status = msg;
        });
    });
}

pub fn disconnect() {
    bg(async {
        let _ = vscode_rust_app::domain::workspace::remote_ssh::disconnect().await;
        update_results(|r| {
            r.mounted = None;
            r.status = "Disconnected (local mirror kept)".to_string();
            r.output.clear();
        });
    });
}

pub fn exec(command: String) {
    if command.trim().is_empty() {
        return;
    }
    update_results(|r| {
        r.busy = true;
        r.status = format!("$ {command}");
    });
    bg(async move {
        let out = match vscode_rust_app::domain::workspace::remote_ssh::exec(command, None).await {
            Ok(v) => {
                let stdout = v.get("stdout").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let stderr = v.get("stderr").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let code = v.get("exit_code").and_then(|x| x.as_i64()).unwrap_or(-1);
                let mut text = stdout;
                if !stderr.trim().is_empty() {
                    text.push_str("\n");
                    text.push_str(&stderr);
                }
                if code != 0 {
                    text.push_str(&format!("\n[exit {code}]"));
                }
                text
            }
            Err(e) => e,
        };
        update_results(|r| {
            r.busy = false;
            r.status = "Command finished".to_string();
            // Keep the tail: a remote build log is longer than any panel.
            r.output = out.chars().rev().take(8000).collect::<String>().chars().rev().collect();
        });
    });
}

pub fn render_remote_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let fields = &state.remote;
    let res = results();
    let mounted = res.mounted.clone();

    // One editable field. `capture` is which capture slot it owns.
    let field = |label: &'static str,
                 value: String,
                 placeholder: &'static str,
                 capture: TextFieldCapture,
                 cx: &mut Context<HadesAppView>| {
        let active = state.text_capture == capture;
        div()
            .flex()
            .flex_col()
            .gap_0p5()
            .flex_1()
            .child(div().text_xs().text_color(theme.text_subtle).child(label))
            .child(
                div()
                    .px_2()
                    .py_1()
                    .rounded(px(4.0))
                    .bg(theme.bg_input)
                    .border_1()
                    .border_color(if active { theme.border_focus } else { theme.border_subtle })
                    .cursor_pointer()
                    .text_xs()
                    .text_color(if value.is_empty() { theme.text_subtle } else { theme.text_primary })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.state.text_capture = capture;
                            cx.notify();
                        }),
                    )
                    .child(if value.is_empty() { placeholder.to_string() } else { value }),
            )
    };

    let button = |label: &'static str, icon: IconName, enabled: bool, accent: Option<Rgba>| {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1p5()
            .px_2p5()
            .py_1()
            .rounded(px(5.0))
            .text_xs()
            .bg(match (enabled, accent) {
                (false, _) => theme.bg_raised,
                (true, Some(c)) => c,
                (true, None) => theme.bg_raised,
            })
            .border_1()
            .border_color(theme.border_subtle)
            .text_color(if enabled { theme.text_primary } else { theme.text_subtle })
            .cursor_pointer()
            .hover(|s| s.bg(if enabled { theme.bg_hover } else { theme.bg_raised }))
            .child(icon_12(icon, if enabled { theme.text_primary } else { theme.text_subtle }))
            .child(label)
    };

    let ready = fields.is_ready() && !res.busy;

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_3()
        .gap_2p5()
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("REMOTE (SSH)"),
                )
                .children(mounted.as_ref().map(|m| {
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .px_1p5()
                        .rounded(px(3.0))
                        .bg(rgba(0x22c55e22))
                        .text_xs()
                        .text_color(theme.status_green)
                        .child(icon_12(IconName::Server, theme.status_green))
                        .child(m.label.clone())
                })),
        )
        // ── Connection fields ──
        .child(
            div()
                .flex()
                .flex_row()
                .gap_1p5()
                .child(field("Host", fields.host.clone(), "10.0.0.5", TextFieldCapture::RemoteHost, cx))
                .child(field("User", fields.user.clone(), "root", TextFieldCapture::RemoteUser, cx))
                .child(field("Port", fields.port.clone(), "22", TextFieldCapture::RemotePort, cx)),
        )
        .child(field(
            "Remote path",
            fields.remote_path.clone(),
            "~/project",
            TextFieldCapture::RemotePath,
            cx,
        ))
        // ── Actions ──
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_1p5()
                .child(button("Probe", IconName::Radio, ready, None).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _e, _w, cx| {
                        if this.state.remote.is_ready() {
                            probe(&this.state.remote);
                        } else {
                            this.state.toast_manager.push_warning("Host and user are required");
                        }
                        cx.notify();
                    }),
                ))
                .child(
                    button("Mount", IconName::Download, ready, Some(theme.accent)).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            if !this.state.remote.is_ready() {
                                this.state.toast_manager.push_warning("Host and user are required");
                                return;
                            }
                            let config_dir = dirs::config_dir()
                                .unwrap_or_else(|| std::path::PathBuf::from("."))
                                .join("vscodium-rust");
                            mount(&this.state.remote, config_dir);
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    button("Pull", IconName::ArrowRight, mounted.is_some() && !res.busy, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            sync(false);
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    button("Push", IconName::Send, mounted.is_some() && !res.busy, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            sync(true);
                            cx.notify();
                        }),
                    ),
                )
                // Opening the mirror is the step that makes the whole IDE —
                // editor, indexer, LSP, git — work against the remote tree.
                .child(
                    button("Open mirror", IconName::FolderOpen, mounted.is_some(), None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            if let Some(m) = results().mounted {
                                this.state.open_workspace(std::path::PathBuf::from(&m.local_mirror));
                                this.state
                                    .toast_manager
                                    .push_success(&format!("Opened mirror of {}", m.remote_path));
                            }
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    button("Disconnect", IconName::X, mounted.is_some(), None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_t, _e, _w, cx| {
                            disconnect();
                            cx.notify();
                        }),
                    ),
                ),
        )
        .child(div().text_xs().text_color(theme.text_muted).child(res.status.clone()))
        // ── Remote command ──
        .child(
            div()
                .flex()
                .flex_row()
                .items_end()
                .gap_1p5()
                .child(field(
                    "Run on remote",
                    fields.command.clone(),
                    "uname -a",
                    TextFieldCapture::RemoteCommand,
                    cx,
                ))
                .child(
                    button("Run", IconName::Play, mounted.is_some() && !res.busy, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            let cmd = this.state.remote.command.clone();
                            exec(cmd);
                            cx.notify();
                        }),
                    ),
                ),
        )
        .children((!res.output.is_empty()).then(|| {
            div()
                .id("remote_output_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .p_2()
                .rounded(px(5.0))
                .bg(theme.bg_editor)
                .border_1()
                .border_color(theme.border_subtle)
                .overflow_y_scroll()
                .text_xs()
                .text_color(theme.text_muted)
                .child(res.output.clone())
        }))
        .children((mounted.is_none()).then(|| {
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child(
                    "Key-based auth only (BatchMode): add your key to the host's authorized_keys \
                     first. Mount mirrors the remote tree locally and keeps it in sync with rsync.",
                )
        }))
}

pub struct RemotePanel;

impl crate::panels::traits::WorkbenchPanel for RemotePanel {
    fn id(&self) -> &'static str {
        "remote"
    }

    fn title(&self) -> &'static str {
        "REMOTE"
    }

    fn icon(&self) -> IconName {
        IconName::Server
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_remote_panel(state, cx).into_any_element()
    }
}

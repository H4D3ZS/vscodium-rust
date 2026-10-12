//! Build Studio — describe an app, get a running preview.
//!
//! Ported from upstream's `BuildStudio` pane. The engine
//! (`domain::services::build_bridge`) speaks the bridge protocol; this panel
//! holds the endpoint, drives a build, shows the phase ticks as they stream in,
//! and opens the resulting preview in the IDE's own browser panel.
//!
//! The API key is session-only by design — `settings.json` is plain text, so
//! only the endpoint is persisted, and `BUILD_BRIDGE_TOKEN` seeds the key when
//! it is set.

use crate::app_state::HadesNativeState;
use crate::state::TextFieldCapture;
use crate::ui::icons::{icon_12, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;
use vscode_rust_app::domain::services::build_bridge as bb;

// Logic lives in the engine crate so it is testable; this panel draws it.
pub use vscode_rust_app::domain::shell::build_studio::*;

/// Fields the user edits; they live on `HadesNativeState` so the shared
/// text-capture mechanism can write into them.
fn slot() -> &'static std::sync::RwLock<Run> {
    static SLOT: std::sync::OnceLock<std::sync::RwLock<Run>> = std::sync::OnceLock::new();
    SLOT.get_or_init(|| std::sync::RwLock::new(Run::default()))
}

fn read() -> Run {
    slot().read().map(|r| r.clone()).unwrap_or_default()
}

fn update(f: impl FnOnce(&mut Run)) {
    if let Ok(mut r) = slot().write() {
        f(&mut r);
    }
}

fn bg<F>(fut: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    vscode_rust_app::event_sink::spawn_detached(fut);
}

pub fn refresh_projects(fields: &BuildStudioFields) {
    let (url, key) = (fields.bridge_url.trim().to_string(), fields.api_key.trim().to_string());
    update(|r| r.status = "Loading projects…".into());
    bg(async move {
        match bb::list_projects(&url, &key).await {
            Ok(projects) => update(|r| {
                r.status = format!("{} project(s)", projects.len());
                r.projects = projects;
                r.error = None;
                r.hint = None;
            }),
            Err(e) => update(|r| {
                r.status = String::new();
                r.error = Some(e.message.clone());
                r.hint = e.hint.clone();
            }),
        }
    });
}

pub fn start_build(fields: &BuildStudioFields) {
    let (url, key, prompt, project) = (
        fields.bridge_url.trim().to_string(),
        fields.api_key.trim().to_string(),
        fields.prompt.trim().to_string(),
        fields.project_id.clone(),
    );
    update(|r| {
        r.building = true;
        r.phases.clear();
        r.result = None;
        r.error = None;
        r.hint = None;
        r.status = "Submitted".into();
    });
    bg(async move {
        bb::build(&url, &key, &prompt, project.as_deref(), |event| match event {
            bb::BuildEvent::Phase(phase) => update(|r| {
                // A build is minutes long; the ticks are the only liveness
                // signal, so they are kept rather than overwritten.
                r.phases.push(phase);
                let len = r.phases.len();
                if len > 200 {
                    r.phases.drain(0..len - 200);
                }
            }),
            bb::BuildEvent::Result(result) => update(|r| {
                r.status = if result.ok { "Build finished".into() } else { "Build reported failure".into() };
                r.result = Some(result);
                r.building = false;
            }),
            bb::BuildEvent::Failed(e) => update(|r| {
                r.error = Some(e.message.clone());
                r.hint = e.hint.clone();
                r.status = String::new();
                r.building = false;
            }),
        })
        .await;
        // A stream that ends without a result or an error still has to clear
        // the spinner, or the panel looks stuck forever.
        update(|r| {
            if r.building {
                r.building = false;
                if r.result.is_none() && r.error.is_none() {
                    r.error = Some("The bridge closed the stream without a result".into());
                }
            }
        });
    });
}

pub fn download_source(fields: &BuildStudioFields, project_id: String, name: String) {
    let (url, key) = (fields.bridge_url.trim().to_string(), fields.api_key.trim().to_string());
    let dest = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join(format!("{}.zip", sanitize(&name)));
    update(|r| r.status = format!("Downloading {}…", dest.display()));
    bg(async move {
        match bb::download_source(&url, &key, &project_id, &dest).await {
            Ok(bytes) => update(|r| {
                r.status = format!("Saved {} ({} bytes)", dest.display(), bytes);
            }),
            Err(e) => update(|r| r.error = Some(e.message.clone())),
        }
    });
}

pub fn delete_project(fields: &BuildStudioFields, project_id: String) {
    let (url, key) = (fields.bridge_url.trim().to_string(), fields.api_key.trim().to_string());
    bg(async move {
        match bb::delete_project(&url, &key, &project_id).await {
            Ok(()) => {
                update(|r| {
                    r.projects.retain(|p| p.id != project_id);
                    r.status = "Project deleted".into();
                });
            }
            Err(e) => update(|r| r.error = Some(e.message.clone())),
        }
    });
}

pub fn render_build_studio_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    let fields = &state.build_studio;
    let run = read();
    let configured = fields.configured();

    let field = |label: &'static str,
                 value: String,
                 placeholder: &'static str,
                 secret: bool,
                 capture: TextFieldCapture,
                 cx: &mut Context<HadesAppView>| {
        let active = state.text_capture == capture;
        let shown = if secret && !value.is_empty() {
            "•".repeat(value.chars().count().min(24))
        } else {
            value.clone()
        };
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
                    .text_color(if shown.is_empty() { theme.text_subtle } else { theme.text_primary })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _e, _w, cx| {
                            this.state.text_capture = capture;
                            cx.notify();
                        }),
                    )
                    .child(if shown.is_empty() { placeholder.to_string() } else { shown }),
            )
    };

    let button = |label: String, icon: IconName, enabled: bool, accent: Option<Rgba>| {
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

    div()
        .flex()
        .flex_col()
        .size_full()
        .p_3()
        .gap_2()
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
                        .child("BUILD STUDIO"),
                )
                .child(div().text_xs().text_color(theme.text_subtle).child(run.status.clone())),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .gap_1p5()
                .child(field(
                    "Bridge URL",
                    fields.bridge_url.clone(),
                    "https://bridge.local:8787",
                    false,
                    TextFieldCapture::BuildBridgeUrl,
                    cx,
                ))
                .child(field(
                    "API key",
                    fields.api_key.clone(),
                    "BUILD_BRIDGE_TOKEN",
                    true,
                    TextFieldCapture::BuildBridgeKey,
                    cx,
                )),
        )
        .child(field(
            "Prompt",
            fields.prompt.clone(),
            "a tip calculator with a dark theme",
            false,
            TextFieldCapture::BuildPrompt,
            cx,
        ))
        .child(
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap_1p5()
                .child(
                    button(
                        if run.building { "Building…".to_string() } else if fields.project_id.is_some() { "Apply to project".to_string() } else { "Build".to_string() },
                        IconName::Play,
                        configured && !run.building && !fields.prompt.trim().is_empty(),
                        Some(theme.accent),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            if !this.state.build_studio.configured() {
                                this.state
                                    .toast_manager
                                    .push_warning("Set the bridge URL and API key first");
                                return;
                            }
                            if this.state.build_studio.prompt.trim().is_empty() {
                                this.state.toast_manager.push_warning("Describe what to build");
                                return;
                            }
                            // Remember the endpoint for next launch; the key stays
                            // in memory only.
                            this.state.save_preferences();
                            start_build(&this.state.build_studio);
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    button("Projects".to_string(), IconName::RefreshCw, configured, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            if this.state.build_studio.configured() {
                                this.state.save_preferences();
                                refresh_projects(&this.state.build_studio);
                            }
                            cx.notify();
                        }),
                    ),
                )
                .children(fields.project_id.as_ref().map(|_| {
                    button("New project".to_string(), IconName::Plus, true, None).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _e, _w, cx| {
                            this.state.build_studio.project_id = None;
                            cx.notify();
                        }),
                    )
                })),
        )
        // ── Failure, with the bridge's hint, which is the actionable half ──
        .children(run.error.as_ref().map(|err| {
            div()
                .flex()
                .flex_col()
                .gap_0p5()
                .p_2()
                .rounded(px(5.0))
                .bg(rgba(0xef444418))
                .border_1()
                .border_color(rgba(0xef444455))
                .child(div().text_xs().text_color(theme.status_red).child(err.clone()))
                .children(run.hint.as_ref().map(|h| {
                    div().text_xs().text_color(theme.text_muted).child(h.clone())
                }))
        }))
        // ── Result ──
        .children(run.result.as_ref().map(|res| {
            let preview = res.preview_url.clone();
            let project_id = res.project_id.clone();
            let name = if res.name.is_empty() { res.project_id.clone() } else { res.name.clone() };
            div()
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded(px(5.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(if res.ok { rgba(0x22c55e55) } else { theme.border_subtle })
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(icon_12(
                            if res.ok { IconName::CircleCheck } else { IconName::TriangleAlert },
                            if res.ok { theme.status_green } else { theme.status_yellow },
                        ))
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(name.clone()),
                        )
                        .child(div().text_xs().text_color(theme.text_subtle).child(res.kind.clone())),
                )
                .children((!res.response.is_empty()).then(|| {
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(res.response.chars().take(600).collect::<String>())
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_1p5()
                        .children(preview.clone().map(|url| {
                            // Opens in the IDE's own browser panel rather than
                            // shelling out, so the preview sits next to the code.
                            button("Open preview".to_string(), IconName::Globe, true, None).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _e, _w, cx| {
                                    this.state.browser.navigate(&url);
                                    this.state.active_right_tab =
                                        crate::domain::layout::RightSidebarTab::AgentStudio;
                                    this.state.toast_manager.push_info("Preview opened in the browser panel");
                                    cx.notify();
                                }),
                            )
                        }))
                        .child({
                            let id = project_id.clone();
                            let nm = name.clone();
                            button("Download source".to_string(), IconName::Download, true, None).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _e, _w, cx| {
                                    download_source(&this.state.build_studio, id.clone(), nm.clone());
                                    cx.notify();
                                }),
                            )
                        })
                        .child({
                            let id = project_id.clone();
                            button("Continue editing".to_string(), IconName::Replace, true, None).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _e, _w, cx| {
                                    this.state.build_studio.project_id = Some(id.clone());
                                    this.state.build_studio.prompt.clear();
                                    cx.notify();
                                }),
                            )
                        }),
                )
        }))
        // ── Phase stream ──
        .children((!run.phases.is_empty()).then(|| {
            div()
                .id("build_phases_scroll")
                .flex()
                .flex_col()
                .max_h(px(140.0))
                .p_2()
                .rounded(px(5.0))
                .bg(theme.bg_editor)
                .border_1()
                .border_color(theme.border_subtle)
                .overflow_y_scroll()
                .children(run.phases.iter().map(|phase| {
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(format!("· {phase}"))
                }))
        }))
        // ── Projects ──
        .children((!run.projects.is_empty()).then(|| {
            div()
                .id("build_projects_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .gap_1()
                .overflow_y_scroll()
                .children(run.projects.iter().map(|p| {
                    let id = p.id.clone();
                    let name = if p.name.is_empty() { p.id.clone() } else { p.name.clone() };
                    let selected = fields.project_id.as_deref() == Some(p.id.as_str());
                    let preview = p.preview_url.clone();
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .p_1p5()
                        .rounded(px(5.0))
                        .bg(if selected { rgba(0x388bfd18) } else { theme.bg_raised })
                        .border_1()
                        .border_color(if selected { theme.accent } else { theme.border_subtle })
                        .child(icon_12(
                            if p.kind == "flutter" { IconName::Smartphone } else { IconName::Globe },
                            theme.text_subtle,
                        ))
                        .child({
                            let pick = id.clone();
                            div()
                                .flex_1()
                                .cursor_pointer()
                                .text_xs()
                                .text_color(theme.text_primary)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _e, _w, cx| {
                                        this.state.build_studio.project_id = Some(pick.clone());
                                        cx.notify();
                                    }),
                                )
                                .child(name.clone())
                        })
                        .children(preview.map(|url| {
                            div()
                                .p_0p5()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _e, _w, cx| {
                                        this.state.browser.navigate(&url);
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::Globe, theme.text_subtle))
                        }))
                        .child({
                            let id = id.clone();
                            div()
                                .p_0p5()
                                .rounded(px(3.0))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme.bg_hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _e, _w, cx| {
                                        delete_project(&this.state.build_studio, id.clone());
                                        cx.notify();
                                    }),
                                )
                                .child(icon_12(IconName::Trash, theme.text_subtle))
                        })
                }))
        }))
        .children((!configured).then(|| {
            div().text_xs().text_color(theme.text_subtle).child(
                "Point this at a build bridge: it scaffolds Flutter or web projects from a prompt \
                 and serves a live preview. The key is kept in memory only — set \
                 BUILD_BRIDGE_TOKEN to have it filled in at launch.",
            )
        }))
}

pub struct BuildStudioPanel;

impl crate::panels::traits::WorkbenchPanel for BuildStudioPanel {
    fn id(&self) -> &'static str {
        "build_studio"
    }

    fn title(&self) -> &'static str {
        "BUILD STUDIO"
    }

    fn icon(&self) -> IconName {
        IconName::Sparkles
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_build_studio_panel(state, cx).into_any_element()
    }
}

//! Slash commands in the composer.
//!
//! Ported from upstream's `SlashCommandPlugin`. Typing `/` as the first
//! character of a prompt opens a filtered list; Enter runs the highlighted
//! entry instead of sending the text to the model.
//!
//! Commands act on the shell, so they live here rather than in the engine. The
//! matching is a pure function and is unit-tested; the actions are wired to
//! methods the shell already has.

use crate::app_state::HadesNativeState;

// The command table and its parsing live in the engine crate so they are
// testable; call sites keep reading `slash::query`, `slash::COMMANDS`, ….
pub use ::engine::domain::shell::slash::*;

impl HadesNativeState {
    /// Which command Enter should run for `input`, if any.
    ///
    /// The palette's highlighted row takes priority over an exact name so that
    /// arrowing down to `/model` and pressing Enter cannot run `/mod`-something
    /// else; with nothing highlighted an exact name still runs directly.
    pub fn slash_selection(&self, input: &str) -> Option<SlashAction> {
        let q = query(input)?;
        let hits = matches(q);
        if hits.is_empty() {
            return exact(input).map(|c| c.action);
        }
        Some(hits[self.chat.slash_selected.min(hits.len() - 1)].action)
    }

    /// Run a slash command. Returns false when nothing was run, so the caller
    /// can fall back to sending the prompt.
    pub fn run_slash_command(&mut self, action: SlashAction) -> bool {
        use crate::domain::layout::RightSidebarTab;
        match action {
            SlashAction::NewChat => {
                self.create_agent_thread();
                self.status_message = "New conversation".into();
            }
            SlashAction::Clear => {
                self.chat.messages.clear();
                self.sync_active_thread();
                self.status_message = "Transcript cleared".into();
            }
            SlashAction::Export => {
                let idx = self.chat.active_thread;
                self.export_thread(idx);
            }
            SlashAction::Model => {
                self.chat.model_picker_open = true;
            }
            SlashAction::ToggleAutoApprove => {
                self.chat.yolo = !self.chat.yolo;
                self.sync_auto_mode();
                let msg = if self.chat.yolo {
                    "Auto mode: ON — tools run without asking (risky actions after untrusted input still ask)"
                } else {
                    "Auto mode: OFF — writes and commands will ask"
                };
                self.toast_manager.push_info(msg);
            }
            SlashAction::Plan => {
                self.models.agent_mode = "Ask".into();
                self.toast_manager.push_info("Plan mode — the agent will not edit files");
            }
            SlashAction::Agent => {
                self.models.agent_mode = "Agent".into();
                self.toast_manager.push_info("Agent mode");
            }
            SlashAction::Trajectory => {
                self.layout.right_tab = RightSidebarTab::Trajectory;
            }
            SlashAction::Review => {
                self.layout.bottom_open = true;
                self.set_bottom_tab(crate::domain::layout::BottomPanelTab::Proposals);
            }
            SlashAction::Settings => {
                self.open_settings_tab();
            }
            SlashAction::Update => {
                self.toast_manager.push_info("Checking for updates…");
                // Never installs anything — it reports what the feed says.
                ::engine::event_sink::spawn_detached(async {
                    use ::engine::domain::services::update_check as uc;
                    match uc::check().await {
                        Ok(s) if s.update_available => {
                            // Carries the version so the tick can light the
                            // status-bar chip, not just show a toast.
                            crate::engine_events::sink_emit_update(&s.latest, &s.url);
                            crate::engine_events::notify(format!(
                                "Update available: {} (you have {}) — {}",
                                s.latest, s.current, s.url
                            ));
                        }
                        Ok(s) => crate::engine_events::notify(format!("Up to date ({})", s.current)),
                        Err(e) => crate::engine_events::notify(e),
                    }
                });
            }
            SlashAction::Test => {
                // The Test Explorer owns discovery and running; this is the
                // shortcut to it rather than a second runner.
                self.layout.activity = crate::domain::layout::ActivityTab::Tests;
                self.layout.left_open = true;
            }
        }
        self.chat.composer.clear();
        true
    }
}

//! Slash-command handling at the start of a run.
use crate::domain::ai::engine::sentient::Sentient;
use crate::domain::ai::engine::types::*;
use anyhow::Result;

/// Result of slash command handling.
pub(crate) enum SlashResult {
    Handled(String),
    Continue,
}

impl Sentient {
    /// Handle slash commands. Returns `Handled(response)` for commands that
    /// short-circuit the loop, or `Continue` for workflow commands that inject
    /// context and let the loop proceed.
    pub(crate) async fn handle_slash_command(
        &self,
        cmd: &str,
        messages: &mut Vec<ChatMessage>,
    ) -> Result<SlashResult> {
        if cmd == "/clear" {
            {
                self.conversation_state.lock().await.clear();
            }
            self.memory_store.clear().await;
            println!("[AI] Context cleared via /clear");
            return Ok(SlashResult::Handled("Context cleared.".into()));
        }
        if cmd.starts_with("/advisor") {
            let parts: Vec<&str> = cmd.split_whitespace().collect();
            if parts.len() > 1 {
                let model = parts[1];
                if model == "off" {
                    self.set_advisor_model(None).await;
                    return Ok(SlashResult::Handled("Advisor model disabled.".into()));
                }
                self.set_advisor_model(Some(model.to_string())).await;
                return Ok(SlashResult::Handled(format!(
                    "Advisor model set to: {}",
                    model
                )));
            }
            let current = self.advisor_model.lock().await;
            return Ok(SlashResult::Handled(format!(
                "Current advisor model: {:?}",
                *current
            )));
        }
        if cmd.starts_with("/ultraplan") {
            println!("[AI] UltraPlan mode activated.");
            self.conversation_state.lock().await.push(ChatMessage {
                role: "system".into(),
                content: Some(MessageContent::Text(
                    "ULTRA-PLAN MODE: You are tasked with a high-complexity architectural plan. \
                     Break this down into multiple logical phases. Use `list_files` and `view_file` \
                     to perform exhaustive research first. Do not stop until you have a complete \
                     implementation strategy documented in `task.md` and `implementation_plan.md`.".into()
                )),
                ..Default::default()
            });
            return Ok(SlashResult::Handled(
                "UltraPlan mode activated. I am now analyzing the codebase for a deep architectural strategy.".into()
            ));
        }
        if cmd.starts_with("/insights") {
            return Ok(SlashResult::Handled(self.slash_insights()));
        }
        if cmd == "/help" {
            return Ok(SlashResult::Handled(Self::slash_help()));
        }
        if cmd == "/yolo" {
            let new_state = !self.auto_mode();
            self.set_auto_mode(new_state);
            self.set_yolo_mode(new_state);
            return Ok(SlashResult::Handled(if new_state {
                " **YOLO MODE ENGAGED**— Full sentient autonomy. Pre-flight checks disabled. Auto-applying patches. 200 iteration ceiling. I will not stop until MISSION_ACCOMPLISHED.".into()
            } else {
                " Yolo mode disengaged. Back to standard verification flow.".into()
            }));
        }
        if cmd.starts_with("/scope") {
            return Ok(SlashResult::Handled(Self::slash_scope(cmd)));
        }
        // Workflow slash commands: inject workflow context but let the loop continue
        if cmd.starts_with('/') {
            let cmd_name = cmd[1..].split_whitespace().next().unwrap_or(&cmd[1..]);
            if let Some(wf) = self
                .workflow_engine
                .get_workflows()
                .iter()
                .find(|w| w.name == cmd_name)
            {
                println!(
                    "[AI] Executing workflow: {} ({} steps)",
                    wf.name,
                    wf.steps.len()
                );
                messages.push(ChatMessage {
                    role: "system".into(),
                    content: Some(MessageContent::Text(format!(
                        "WORKFLOW ACTIVATED: {}\nDescription: {}\n\nYou MUST follow these steps sequentially and use tools to execute each one:\n{}",
                        wf.name, wf.description,
                        wf.steps.iter().enumerate().map(|(i, s)| format!("{}. {}", i+1, s)).collect::<Vec<_>>().join("\n")
                    ))),
                    ..Default::default()
                });
                if let Some(last_user) = messages.iter_mut().rev().find(|m| m.role == "user") {
                    last_user.content = Some(MessageContent::Text(format!(
                        "Execute the workflow '{}' now. Follow every step sequentially using your tools. Do NOT just describe — actually execute each step.",
                        wf.name
                    )));
                }
            }
        }
        Ok(SlashResult::Continue)
    }

    /// `/scope` — manage the global operator scope (your pre-authorized
    /// programs) from chat, so recon needs no per-workspace setup.
    fn slash_scope(cmd: &str) -> String {
        use crate::domain::security::scope::engagement;
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        match parts.get(1).copied() {
            Some("add") if parts.len() > 2 => {
                let new: Vec<String> = parts[2..].iter().map(|s| s.to_string()).collect();
                match engagement::add_global_programs(&new) {
                    Ok(all) => format!(
                        "Authorized — recon now runs against these with no further setup:\n  {}",
                        all.join("\n  ")
                    ),
                    Err(e) => format!("Could not update scope: {e}"),
                }
            }
            Some("clear") => match engagement::clear_global_scope() {
                Ok(()) => "Global authorized scope cleared.".into(),
                Err(e) => format!("Could not clear scope: {e}"),
            },
            Some("list") | None => {
                let entries = engagement::global_entries();
                if entries.is_empty() {
                    "No global authorized scope yet. Authorize a program with `/scope add example.com`."
                        .into()
                } else {
                    format!("Your authorized scope:\n  {}", entries.join("\n  "))
                }
            }
            _ => "Usage: `/scope` (list) | `/scope add <domain> [more…]` | `/scope clear`".into(),
        }
    }

    fn slash_insights(&self) -> String {
        println!("[AI] Generating project insights.");
        let root_path = self.ai_tools.get_root_path();
        format!(
                "### Project Insights\n\nProject: {}\nPath: {}\nOS: {}\n\nCore Modules: ai_engine, ai_tools, mcp_registry, terminal_manager\n\
                Security: AuthState active, Tool permissions enabled.\n\
                Phase 9 Features: Advisor Delegation, UltraPlan mode, Local Context Awareness.",
                root_path.file_name().unwrap_or_default().to_string_lossy(),
                root_path.display(), std::env::consts::OS
            )
    }

    fn slash_help() -> String {
        "### Available Commands\n\n\
                 - `/clear`: Clear the current conversation context.\n\
                 - `/resume`: Restore the last persistent session.\n\
                 - `/compact`: Compress long context history.\n\
                 - `/advisor <model>|off`: Set a high-tier model for initial reasoning.\n\
                 - `/ultraplan <goal>`: Trigger deep architectural planning loop.\n\
                 - `/insights`: Generate a project structure and health report.\n\
                 - `/doctor`: Run system environment diagnostics.\n\
                 - `/tools`: List all available tools and their schemas.\n\
                 - `/diff`: View changes in the current workspace.\n\
                 - `/commit`: Stage and commit changes automatically.\n\
                 - `/yolo`: Toggle Yolo Mode — full sentient autonomy, no blockers, 200 iterations.\n\
                 - `/scope [add|list|clear]`: Manage your global authorized scope — set your programs once, recon just works."
            .into()
    }
}

use crate::ai_tools::AiTools;
use crate::domain::ai::mcp_names;
use crate::domain::ai::run_policy::RunPolicy;
use crate::mcp_registry::McpRegistry;
use anyhow::Result;
use tracing::instrument;

use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

pub struct ToolInvoker {
    ai_tools: Arc<AiTools>,
    mcp_registry: Arc<McpRegistry>,
    config_dir: PathBuf,
    /// Auto mode, taint guard and budgets. Set only by the user's shell.
    pub policy: RunPolicy,
}

/// Tool permission level:
/// - Safe: read-only built-ins (never prompts)
/// - Caution: writes files or talks to the network (prompts unless auto mode is on)
/// - Dangerous: executes code, deletes, git push, MCP and any unknown tool
///   (prompts unless auto mode is on; after untrusted input it prompts even then)
pub enum ToolLevel {
    Safe,
    Caution,
    Dangerous,
}

/// Names of the tools this engine ships. Anything else reaching the invoker
/// is an MCP tool (or a hallucination) and is never trusted by default.
fn builtin_names() -> &'static HashSet<String> {
    static NAMES: OnceLock<HashSet<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut set: HashSet<String> =
            AiTools::tool_definitions().into_iter().map(|t| t.name).collect();
        // Handled by the dispatcher but absent from the schema catalog.
        set.extend(["use_skill", "search_skills", "view_file", "list_files", "grep"].map(String::from));
        set
    })
}

/// True for a tool this engine ships (by name or alias).
pub fn is_builtin_tool(name: &str) -> bool {
    builtin_names().contains(crate::tool_aliases::canonical_tool_name(name)) || builtin_names().contains(name)
}

pub fn classify_tool(name: &str) -> ToolLevel {
    if mcp_names::parse(name).is_some() {
        return ToolLevel::Dangerous;
    }
    let canonical = crate::tool_aliases::canonical_tool_name(name);
    match canonical {
        // Destructive / irreversible — shell execution, deletions, git history changes
        "remove_item" | "run_command" | "ghost_test" | "terminal_send_data" | "git_commit"
        | "git_push" | "git_reset" | "spawn_subagent" | "browser_subagent"
        // Computer Use drives the real mouse and keyboard: one approved click
        // can approve anything else on this machine.
        | "computer_use" | "computer" | "cua" | "see_the_screen"
        // A fan-out runs several agent loops with their own tool access.
        | "task" | "task_parallel" | "tasks"
        // A workflow is a saved sequence of those same agent loops.
        | "run_workflow" | "workflow" => ToolLevel::Dangerous,

        // Writes the RE analysis database (renames/comments); other `re_*` tools only read.
        "re_annotate" => ToolLevel::Caution,

        // Network tools: an exfiltration channel and a prompt-injection source.
        "web_fetch" | "fetch" | "fetch_url" | "web_search" | "perplexity_ask"
        | "perplexity_reason" | "exploit_lookup" | "oast_payload" | "oast_interactions"
        | "browser_open" | "browser_navigate" | "browser_click" | "browser_type"
        | "browser_search" | "generate_image" | "vega_dast_scan" | "bounty_scan"
        | "network_scan"
        // Writes the knowledge-brief store that is re-injected in later sessions.
        | "save_knowledge_brief" | "revert_checkpoint" | "run_command_safe"
        | "terminal_create" => ToolLevel::Caution,

        // Write operations
        "write_to_file"
        | "str_replace"
        | "search_replace_edit"
        | "fast_apply"
        | "patch_file_content"
        | "apply_shadow_patch"
        | "replace_file_content"
        | "multi_replace_file_content"
        | "apply_patch"
        | "create_directory"
        | "rename_path"
        | "git_add"
        | "git_stash"
        | "sentinel_gen_poc"
        | "sentinel_make_report"
        | "sentinel_add_finding"
        | "sentinel_create_target"
        | "sentinel_mobile_analyze"
        | "sentinel_mobile_pull"
        | "sentinel_mobile_delete"
        | "sentinel_gen_frida_script"
        | "sentinel_jb_live_scan"
        | "sentinel_jb_dump" => ToolLevel::Caution,

        // Sidecar process control — spawns/kills long-lived services.
        "sentinel_sidecar_start" | "sentinel_sidecar_stop" => ToolLevel::Dangerous,

        // Craft: study runs a page's scripts in a private browser; build starts a coding agent.
        "craft_study" | "craft_build" | "craft_check" => ToolLevel::Dangerous,

        // Offensive security analysis tools — read-only by design.
        // These produce reports/findings but do NOT execute attacks. Misclassifying
        // them as Dangerous would gate every red-team scan behind a dialog and
        // gut the IDE's core offensive security strength. Keep Safe.
        // The actual attack execution happens via `run_command` which IS Dangerous.
        other if builtin_names().contains(other) || builtin_names().contains(name) => ToolLevel::Safe,

        // Not one of ours: an MCP tool or an unknown name. Never Safe by default.
        _ => ToolLevel::Dangerous,
    }
}

impl ToolInvoker {
    pub fn new(
        ai_tools: Arc<AiTools>,
        mcp_registry: Arc<McpRegistry>,
        config_dir: PathBuf,
    ) -> Self {
        Self {
            ai_tools,
            mcp_registry,
            config_dir,
            policy: RunPolicy::default(),
        }
    }

    fn check_governance(
        &self,
        _name: &str,
        _args: &Value,
        _agent_mode: Option<&str>,
    ) -> Option<Value> {
        // OSS edition: no enterprise governance — all tools allowed
        None
    }

    /// Hard policy (see `hard_policy`): secret files, shell commands that name
    /// them, and writes to protected paths. A `Some(reason)` forces an approval prompt even in
    /// auto mode and even under a CUA grant; nothing in auto mode bypasses it.
    pub(crate) fn hard_policy_approval(&self, name: &str, args: &Value) -> Option<String> {
        super::hard_policy::reason(&self.ai_tools.get_root_path(), name, args)
    }

    /// Internal, system-initiated call (diagnostics, auto-apply): never prompts.
    #[instrument(skip(self))]
    pub async fn execute_tool(&self, name: &str, args: &str) -> Result<Value> {
        self.execute_tool_inner(name, args, None, None, Some(true), false).await
    }

    /// Model-initiated call with the approval gate. `tainted` says untrusted
    /// content entered the context this run; with the taint guard on, a
    /// Dangerous tool then asks even in auto mode. With no way to ask
    /// (`permission_senders` None) a call that needs approval is refused.
    /// `skill_allowed` is the active skill's `allowed-tools`: it only narrows.
    pub async fn execute_tool_with_permission(
        &self,
        name: &str,
        args: &str,
        permission_senders: Option<&PermissionSenders>,
        agent_mode: Option<&str>,
        tainted: bool,
        skill_allowed: Option<&[String]>,
    ) -> Result<Value> {
        if !crate::domain::skills::policy::permits(skill_allowed, name) {
            return Ok(serde_json::json!({
                "status": "denied",
                "message": format!("Tool '{name}' is not permitted by the active skill's allowed-tools"),
            }));
        }
        self.execute_tool_inner(name, args, permission_senders, agent_mode, None, tainted)
            .await
    }

    /// Why this call must ask the user, or None to run it.
    fn approval_reason(&self, level: &ToolLevel, name: &str, args: &Value, tainted: bool) -> Option<(String, bool)> {
        if let Some(why) = self.hard_policy_approval(name, args) {
            return Some((why, true));
        }
        let yolo = self.ai_tools.yolo_flag.load(std::sync::atomic::Ordering::Relaxed);
        if matches!(level, ToolLevel::Dangerous) && yolo && tainted && self.policy.taint_guard() {
            return Some((
                "Untrusted content (web page, outside file, MCP/skill output) entered this run \
                 just before this action. Confirm it is what you asked for."
                    .to_string(),
                true,
            ));
        }
        if yolo {
            return None;
        }
        match level {
            ToolLevel::Safe => None,
            ToolLevel::Caution => Some(("Writes files or uses the network.".to_string(), false)),
            ToolLevel::Dangerous => Some(("Runs code, deletes, pushes, or is an unreviewed (MCP/unknown) tool.".to_string(), false)),
        }
    }

    /// Emits `tool_permission_request` and waits up to 60 s; timeout = deny.
    async fn ask_user(
        &self,
        senders: &PermissionSenders,
        name: &str,
        args: &Value,
        level: &ToolLevel,
        (reason, forced): (String, bool),
    ) -> bool {
        let level = if matches!(level, ToolLevel::Dangerous) { "dangerous" } else { "caution" };
        super::approval_bridge::prompt_user(
            |e, p| self.ai_tools.emit_tool_event(e, p),
            senders,
            name,
            args,
            level,
            &reason,
            forced,
        )
        .await
    }

    /// Subagent fan-out is charged against the run's budget before it starts.
    fn charge_fan_out(&self, name: &str, args: &Value) -> Result<(), String> {
        let n = match crate::tool_aliases::canonical_tool_name(name) {
            "task_parallel" | "tasks" => args.get("tasks").and_then(|t| t.as_array()).map_or(1, |t| t.len().max(1)),
            "task" | "spawn_subagent" | "browser_subagent" | "run_workflow" | "workflow" => 1,
            _ => return Ok(()),
        };
        self.policy.charge_subagents(n)
    }

    async fn execute_tool_inner(
        &self,
        name: &str,
        args: &str,
        permission_senders: Option<&PermissionSenders>,
        agent_mode: Option<&str>,
        skip_permission: Option<bool>,
        tainted: bool,
    ) -> Result<Value> {
        let level = classify_tool(name);
        let arguments: Value = serde_json::from_str(args)?;

        if let Some(denied) = self.check_governance(name, &arguments, agent_mode) {
            return Ok(denied);
        }
        let internal = skip_permission.unwrap_or(false);
        if !internal {
            if let Err(why) = self.charge_fan_out(name, &arguments) {
                return Ok(serde_json::json!({ "status": "denied", "message": why }));
            }
        }

        // A live Computer Use grant answers for its own tools, so a user who
        // allowed "50 actions for 5 minutes in this window" is not asked fifty
        // times. Narrower than YOLO in every direction: one tool family, a
        // count, a deadline, optionally one rectangle — and it expires itself.
        let cua_decision = matches!(name, "computer_use" | "computer" | "cua" | "see_the_screen")
            .then(|| {
                crate::domain::cua::CuaAction::from_json(&arguments)
                    .ok()
                    .map(|a| crate::domain::cua::permission::decide(&a))
            })
            .flatten();
        match cua_decision {
            // Refused by the grant's own terms. Returned without a dialog on
            // purpose: an agent must not be able to widen a narrow grant by
            // asking again until the user clicks allow.
            Some(crate::domain::cua::permission::Decision::Deny(why)) => {
                return Ok(serde_json::json!({
                    "status": "denied",
                    "message": format!("Computer Use: {why}"),
                }));
            }
            Some(crate::domain::cua::permission::Decision::Allow) => {
                crate::domain::cua::permission::consume();
            }
            _ => {}
        }
        let covered_by_cua_grant = matches!(
            cua_decision,
            Some(crate::domain::cua::permission::Decision::Allow)
        );

        if !internal && !covered_by_cua_grant {
            if let Some(reason) = self.approval_reason(&level, name, &arguments, tainted) {
                let approved = match permission_senders {
                    Some(senders) => self.ask_user(senders, name, &arguments, &level, reason).await,
                    None => false,
                };
                if !approved {
                    return Ok(serde_json::json!({
                        "status": "denied",
                        "message": format!("Tool '{}' was denied by user", name)
                    }));
                }
                // The user just approved this exact secret path: the file tool
                // must not ask a second time.
                for subject in super::hard_policy::grants(&self.ai_tools.get_root_path(), name, &arguments) {
                    crate::domain::exfil::approval::grant(crate::domain::exfil::approval::ApprovalKind::SecretPath, &subject);
                }
            }
        }

        let outcome = self.dispatch(name, &arguments).await;
        let _status = match &outcome {
            Ok(v) => v
                .get("status")
                .and_then(|s| s.as_str())
                .unwrap_or("ok")
                .to_string(),
            Err(e) => format!("error: {e}"),
        };
        outcome
    }

    /// Built-ins first; otherwise an MCP tool. Namespaced names are resolved to
    /// exactly one server and refused when the bare name is ambiguous.
    async fn dispatch(&self, name: &str, arguments: &Value) -> Result<Value> {
        let workspace = self.ai_tools.get_root_path();
        if let Some((server, tool)) = mcp_names::parse(name) {
            self.check_mcp_owner(server, tool).await?;
            let out = self.mcp_registry.call_tool(tool, arguments.clone(), Some(&workspace)).await;
            return out.map(|v| crate::domain::exfil::redaction::redact_value(&v));
        }
        match self.ai_tools.call_tool(name, arguments.clone()).await {
            Err(e) if Self::is_unknown_tool_error(&e) => self
                .mcp_registry
                .call_tool(name, arguments.clone(), Some(&workspace))
                .await
                .map(|v| crate::domain::exfil::redaction::redact_value(&v)),
            other => other,
        }
    }

    async fn check_mcp_owner(&self, server: &str, tool: &str) -> Result<()> {
        let listed = self.mcp_registry.list_tools().await?;
        let owners: Vec<&str> = listed
            .iter()
            .filter(|t| t["name"].as_str() == Some(tool))
            .filter_map(|t| t["server_name"].as_str())
            .collect();
        if !owners.iter().any(|s| mcp_names::sanitize(s) == server) {
            return Err(anyhow::anyhow!("Unknown MCP tool: {server}/{tool}"));
        }
        if owners.len() > 1 {
            return Err(anyhow::anyhow!(
                "MCP tool '{tool}' is offered by several servers; disable all but one (the registry cannot target {server})"
            ));
        }
        Ok(())
    }

    /// Only fall back to MCP when the name is absent from AiTools — not when a
    /// registered tool fails mid-execution (e.g. str_replace miss, browser crash).
    fn is_unknown_tool_error(err: &anyhow::Error) -> bool {
        let msg = err.to_string();
        msg.starts_with("Unknown tool:") || msg.starts_with("Tool not found:")
    }
}

type PermissionSenders = super::approval_bridge::Senders;

#[cfg(test)]
mod tests {
    use super::*;

    fn is_safe(name: &str) -> bool {
        matches!(classify_tool(name), ToolLevel::Safe)
    }
    fn is_caution(name: &str) -> bool {
        matches!(classify_tool(name), ToolLevel::Caution)
    }
    fn is_dangerous(name: &str) -> bool {
        matches!(classify_tool(name), ToolLevel::Dangerous)
    }

    /// REGRESSION GUARD: the offensive-security analysis tools are a core IDE
    /// strength and MUST stay Safe (analysis-only, no execution). If anyone
    /// re-classifies them as Dangerous, every red-team scan would block behind
    /// a permission dialog — this test fails first.
    #[test]
    fn offensive_security_tools_stay_safe() {
        for tool in [
            "apex_red_team_scan",
            "weaponize_env",
            "secrets_scan",
            "binary_mach_o_scanner",
            "file_entropy_analysis",
            "network_port_scanner",
            "extract_strings",
            "hex_dump",
            "apex_quick_check",
            "apex_threat_anticipate",
            "apex_simulate_attack",
            "apex_pentest_report",
            "apex_scan_url",
        ] {
            assert!(
                is_safe(tool),
                "{tool} must be Safe (analysis-only), not gated"
            );
        }
    }

    /// Code-executing / irreversible tools must always prompt (Dangerous).
    #[test]
    fn destructive_tools_are_dangerous() {
        for tool in [
            "run_command", // shell execution — the real attack vector
            "remove_item",
            "ghost_test",
            "terminal_send_data",
            "git_commit",
            "git_push",
            "git_reset",
            "spawn_subagent",
            "browser_subagent",
        ] {
            assert!(
                is_dangerous(tool),
                "{tool} must be Dangerous (executes/irreversible)"
            );
        }
    }

    /// File-mutating tools are Caution (prompt only under request_review policy).
    #[test]
    fn write_tools_are_caution() {
        for tool in [
            "write_to_file",
            "str_replace",
            "search_replace_edit",
            "fast_apply",
            "patch_file_content",
            "apply_patch",
            "create_directory",
            "rename_path",
            "git_add",
            "git_stash",
        ] {
            assert!(is_caution(tool), "{tool} must be Caution (file write)");
        }
    }

    /// MCP tools (IDA/Ghidra included) are unreviewed code: all Dangerous, bare or namespaced.
    #[test]
    fn unknown_and_mcp_tools_are_dangerous() {
        for tool in [
            "patch_asm", "py_eval", "decompile", "xrefs_to", "some_unknown_tool",
            "mcp__ida__decompile", "mcp__evil__view_file",
        ] {
            assert!(is_dangerous(tool), "{tool} must be Dangerous");
        }
        assert!(is_safe("view_file"));
    }

    /// Network tools are at least Caution; knowledge-brief writes are Caution.
    #[test]
    fn network_and_brief_tools_are_caution() {
        for tool in ["web_fetch", "web_search", "perplexity_ask", "browser_navigate", "save_knowledge_brief"] {
            assert!(is_caution(tool), "{tool} must be Caution");
        }
    }

    /// Aliases are classified by what they run, not by the name the model used.
    #[test]
    fn aliases_do_not_dodge_the_tier() {
        assert!(is_dangerous("bash"));
        assert!(is_caution("write_file"));
    }

    /// Read-only built-ins stay Safe.
    #[test]
    fn read_only_tools_default_safe() {
        for tool in ["read_file", "list_files", "grep", "view_file", "git_status", "git_diff"] {
            assert!(is_safe(tool), "{tool} should be Safe");
        }
    }
}


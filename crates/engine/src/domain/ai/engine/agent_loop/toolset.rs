use super::{sub, Flow, LoopState, PromptParts, ToolRun};
use crate::domain::ai::engine::autonomous::*;
use crate::domain::ai::engine::sentient::{Sentient, LOCAL_ESSENTIAL_TOOLS};
use crate::domain::ai::engine::streaming::push_chat_stream;
use crate::domain::ai::engine::types::*;
use crate::domain::safe_io::drain_front_to_cap;
use anyhow::{anyhow, Result};
use futures::StreamExt;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl Sentient {

    pub(crate) async fn trim_tools(&self, st: &mut LoopState) {
        // For local backends: trim tools to a focused essential set.
        // Local models have limited context — 60+ tools wastes 8-12k tokens on schemas alone.
        st.is_small_model = st.is_local_provider || Self::is_small_model_name(&st.req.model);

        if st.is_social_turn {
            // For social greetings: zero tool schemas to prevent context overflow
            st.tools.clear();
        } else if st.is_ultra_small {
            // Dedicated minimal toolset for sub-1B models: 8 essential tools max
            const ULTRA_ESSENTIAL_TOOLS: &[&str] = &[
                "run_command", "view_file", "write_to_file", "replace_file_content",
                "search_replace_edit", "apply_shadow_patch", "grep", "list_files",
            ];
            st.tools.retain(|t| {
                let name = t["function"]["name"].as_str()
                    .or_else(|| t["name"].as_str())
                    .unwrap_or("");
                ULTRA_ESSENTIAL_TOOLS.contains(&name)
            });
            st.tools.truncate(8);
        } else if st.is_local_provider {
                st.tools.retain(|t| {
                    let name = t["function"]["name"].as_str()
                        .or_else(|| t["name"].as_str())
                        .unwrap_or("");
                    LOCAL_ESSENTIAL_TOOLS.contains(&name)
                });

            if let Some(domain) = resolve_domain_tools(&st.task_desc) {
                st.tools.retain(|t| {
                    let name = t["function"]["name"].as_str()
                        .or_else(|| t["name"].as_str())
                        .unwrap_or("");
                    domain.contains(&name)
                });
            }
        }

        // Local-model trimming above must not hide the (guarded) OpenCyber entry points.
        if !st.is_social_turn && !st.is_ultra_small {
            crate::domain::security::opencyber::preset::promote_core_tools(&mut st.tools, &st.mcp_tools);
        }

    }

    pub(crate) async fn load_tools(&self, st: &mut LoopState) {
        // 3. Tool Loading Logic
        let explicitly_empty_tools = st.req.tools.as_ref().map(|t| t.is_empty()).unwrap_or(false);
        st.tools = if let Some(req_tools) = st.req.tools.clone() {
            req_tools
        } else {
            self.get_available_tools().await
        };

        // Don't inject external MCP tools if the caller explicitly stripped all native tools
        st.mcp_tools = Vec::new();
        if !explicitly_empty_tools {
            st.mcp_tools = self.mcp_registry.list_tools().await.unwrap_or_default();
            crate::domain::security::opencyber::preset::merge_mcp_tools(&mut st.tools, &st.mcp_tools);
        }

        // SECURITY TOOL AUGMENT. The frontend `req.tools` (Cursor-style schema list
        // in src/tool_registry.ts) ships NONE of the native offensive-security tools
        // — no web_security_audit, deep_security_audit, apex_*, secrets_scan,
        // weaponize_env, network_port_scanner. Because `req.tools`, when present,
        // SHADOWS the full backend catalog, a BugBounty / "audit this url" turn was
        // offered only browser+file tools and never the audit arsenal — so the model
        // fell back to telling the user to "use OWASP ZAP / Burp" instead of acting.
        // Merge the native security tools in (OpenAI shape, matching get_available_tools)
        // whenever the turn is a security task, deduped by name.
        if !explicitly_empty_tools {
            let mode_l = st.req.mode.as_deref().unwrap_or("").to_lowercase();
            let task_l = st.messages.iter().rev()
                .find(|m| m.role == "user")
                .and_then(|m| m.content.as_ref().map(|c| c.as_str().to_lowercase()))
                .unwrap_or_default();
            let is_sec_turn = mode_l.contains("security")
                || mode_l.contains("bugbounty") || mode_l.contains("bug bounty")
                || mode_l.contains("redteam") || mode_l.contains("red team")
                || mode_l.contains("blueteam") || mode_l.contains("blue team")
                || task_l.contains("[intent:")
                || task_l.contains("security") || task_l.contains("pentest")
                || task_l.contains("pen test") || task_l.contains("vuln")
                || task_l.contains("exploit") || task_l.contains("bug bounty")
                || task_l.contains("recon") || task_l.contains("red team")
                || task_l.contains("attack surface") || task_l.contains("weaponize")
                || task_l.contains("mobile") || task_l.contains("ios")
                || task_l.contains("android") || task_l.contains("wda")
                || task_l.contains("frida") || task_l.contains("cairn")
                || (task_l.contains("audit") && task_l.contains("http"));
            if is_sec_turn {
                const SEC_TOOLS: &[&str] = &[
                    "ai_vuln_hunt", "web_security_audit", "deep_security_audit", "sec_distro_inventory", "apex_red_team_scan",
                    "apex_quick_check", "apex_threat_anticipate", "apex_simulate_attack",
                    "apex_pentest_report", "apex_scan_url", "secrets_scan", "weaponize_env",
                    "network_port_scanner", "binary_mach_o_scanner", "file_entropy_analysis",
                    "extract_strings", "hex_dump", "browser_read_dom",
                ];
                let tool_name = |t: &Value| -> String {
                    t["function"]["name"].as_str()
                        .or_else(|| t["name"].as_str())
                        .unwrap_or("").to_string()
                };
                for native in self.get_available_tools().await {
                    let name = tool_name(&native);
                    if SEC_TOOLS.contains(&name.as_str())
                        && !st.tools.iter().any(|t| tool_name(t) == name)
                    {
                        st.tools.push(native);
                    }
                }
            }
        }

    }
}

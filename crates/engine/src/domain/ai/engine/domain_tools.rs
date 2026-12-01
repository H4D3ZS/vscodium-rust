//! Domain-specific tool allowlists keyed on task keywords.
/// Domain-specific tool allowlists. Keywords → tool names.
/// Replaces the if/else-if chain that was copy-pasted per domain.
pub(crate) static DOMAIN_TOOL_MAP: &[(&[&str], &[&str])] = &[
    (&["rust", "cargo"], &[
        "view_file","list_files","write_to_file","str_replace","search_replace_edit",
        "apply_shadow_patch","fast_apply","patch_file_content","search_codebase",
        "find_symbols","grep","run_command","dev_cargo_diagnostics","verify_implementation",
        "git_status","git_diff","git_add","git_commit","save_knowledge_brief",
    ]),
    (&["pentest","exploit","vuln","security","red team","attack","weaponize","payload","bug bounty","malware","reverse","ctf"], &[
        "view_file","list_files","grep","search_codebase","find_symbols",
        "find_by_name","get_directory_structure","read_file_lines",
        "run_command","write_to_file","str_replace","search_replace_edit",
        "apply_shadow_patch","create_directory",
        "secrets_scan","weaponize_env","sec_distro_inventory","apex_red_team_scan","apex_quick_check",
        "generate_exploit_artifact",
        "apex_threat_anticipate","apex_simulate_attack","apex_pentest_report",
        "apex_scan_url","binary_mach_o_scanner","file_entropy_analysis",
        "network_port_scanner","extract_strings","hex_dump",
        "exploit_lookup","network_scan","reverse_shell_generate",
        "payload_encode","shellcode_recipe_generate","security_listener_generate",
        "csp_bypass_analyze","security_scan","audit_dependencies",
        "web_security_audit","deep_security_audit","ai_vuln_hunt",
        "web_fetch","web_search","perplexity_ask","browser_open","browser_navigate",
        "browser_screenshot","browser_read_dom",
        "project_rules","save_knowledge_brief","verify_implementation",
    ]),
    (&["react","typescript","frontend","javascript"], &[
        "view_file","list_files","write_to_file","str_replace","search_replace_edit",
        "apply_shadow_patch","fast_apply","search_codebase","find_symbols",
        "grep","run_command","verify_implementation","save_knowledge_brief",
    ]),
    (&["android","adb","apk"], &[
        "view_file","list_files","write_to_file","str_replace","run_command",
        "grep","search_codebase","save_knowledge_brief",
    ]),
];

/// Resolve domain-specific tool allowlist from task description keywords.
pub(crate) fn resolve_domain_tools(task_desc: &str) -> Option<&'static [&'static str]> {
    for (keywords, tools) in DOMAIN_TOOL_MAP {
        if keywords.iter().any(|kw| task_desc.contains(kw)) {
            return Some(tools);
        }
    }
    None
}

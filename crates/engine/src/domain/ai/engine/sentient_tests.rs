use super::LOCAL_ESSENTIAL_TOOLS;

/// REGRESSION GUARD: offensive-security tools must remain available to
/// local local models. They are a core IDE strength; dropping them from
/// the essential set would hide them from small models and break the
/// red-team / pentest / bug-bounty workflows.
#[test]
pub(crate) fn local_essentials_keep_offensive_tools() {
    for tool in [
        "weaponize_env",
        "apex_red_team_scan",
        "apex_quick_check",
        "apex_threat_anticipate",
        "apex_simulate_attack",
        "apex_pentest_report",
        "apex_scan_url",
        "binary_mach_o_scanner",
        "file_entropy_analysis",
        "network_port_scanner",
        "extract_strings",
        "hex_dump",
        "secrets_scan",
        "reverse_shell_generate",
        "exploit_lookup",
        "network_scan",
        "web_security_audit",
        "ai_vuln_hunt",
        "deep_security_audit",
    ] {
        assert!(
            LOCAL_ESSENTIAL_TOOLS.contains(&tool),
            "{tool} must stay in LOCAL_ESSENTIAL_TOOLS (offensive-security strength)"
        );
    }
}

/// The AIM zero-grep tools must also stay available to local models.
#[test]
pub(crate) fn local_essentials_keep_aim_tools() {
    assert!(LOCAL_ESSENTIAL_TOOLS.contains(&"aim_pack_context"));
    assert!(LOCAL_ESSENTIAL_TOOLS.contains(&"aim_query_spans"));
}

use super::model_in_catalog;

#[test]
fn catalog_match_exact_and_case_insensitive() {
    let cat = vec!["Qwen2.5-Coder:7b".to_string(), "gemma-4-12b".to_string()];
    assert!(model_in_catalog("qwen2.5-coder:7b", &cat));
    assert!(model_in_catalog("GEMMA-4-12B", &cat));
}

#[test]
fn catalog_match_tolerates_tag_suffix_either_side() {
    // Requested bare stem, catalog has a :tag — and vice versa.
    let cat = vec!["llama3.1:8b-instruct-q4_0".to_string()];
    assert!(model_in_catalog("llama3.1", &cat));
    let cat2 = vec!["llama3.1".to_string()];
    assert!(model_in_catalog("llama3.1:8b", &cat2));
}

#[test]
fn catalog_match_rejects_absent_model() {
    let cat = vec!["qwen2.5-coder:7b".to_string(), "gemma-4-12b".to_string()];
    assert!(!model_in_catalog("deepseek-r1:32b", &cat));
    assert!(!model_in_catalog("mistral", &cat));
}

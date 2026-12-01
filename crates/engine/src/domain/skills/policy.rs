//! `allowed-tools` frontmatter: a skill may only narrow the tool set.
//!
//! The invoker keeps applying its normal tier rules; [`permits`] is an extra
//! gate it ANDs on while a skill is active. A skill without the field gets
//! `None` (no extra restriction), and nothing here can grant a tool the base
//! rules deny.

/// Tool names from `allowed-tools:` (comma list, `[a, b]` or YAML `- a` items).
/// `Some(vec![])` (an empty list) means "no tools at all".
pub fn parse_allowed_tools(skill_md: &str) -> Option<Vec<String>> {
    let fm = super::frontmatter_block(skill_md)?;
    let mut lines = fm.lines().peekable();
    while let Some(line) = lines.next() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        if !matches!(
            key.trim().to_ascii_lowercase().replace('_', "-").as_str(),
            "allowed-tools"
        ) {
            continue;
        }
        let mut items: Vec<String> = Vec::new();
        let val = val.trim().trim_start_matches('[').trim_end_matches(']');
        items.extend(val.split(',').map(clean));
        while let Some(next) = lines.peek() {
            let Some(item) = next.trim().strip_prefix("- ") else {
                break;
            };
            items.push(clean(item));
            lines.next();
        }
        items.retain(|s| !s.is_empty());
        return Some(items);
    }
    None
}

fn clean(s: &str) -> String {
    s.trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .trim()
        .to_string()
}

/// Canonical form for comparison: `Bash(git:*)` -> `run_command`, case and
/// alias differences folded via the shared tool alias table.
pub fn normalize(tool: &str) -> String {
    let base = tool.split('(').next().unwrap_or(tool).trim();
    crate::domain::ai::tool_aliases::canonical_tool_name(base).to_ascii_lowercase()
}

/// Is `tool` allowed while a skill with `allowed` is active?
pub fn permits(allowed: Option<&[String]>, tool: &str) -> bool {
    match allowed {
        None => true,
        Some(list) => {
            let want = normalize(tool);
            list.iter().any(|a| normalize(a) == want)
        }
    }
}

/// `base` filtered by the skill's list. Never returns a tool that is not in `base`.
pub fn narrow(base: &[String], allowed: Option<&[String]>) -> Vec<String> {
    base.iter()
        .filter(|t| permits(allowed, t))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_comma_bracket_and_yaml_list_forms() {
        let a = parse_allowed_tools("---\nname: x\nallowed-tools: Read, Grep\n---\nbody").unwrap();
        assert_eq!(a, tools(&["Read", "Grep"]));
        let b =
            parse_allowed_tools("---\nallowed-tools: [\"Read\", 'Bash(git:*)']\n---\n").unwrap();
        assert_eq!(b, tools(&["Read", "Bash(git:*)"]));
        let c =
            parse_allowed_tools("---\nallowed-tools:\n  - Read\n  - Glob\nname: x\n---\n").unwrap();
        assert_eq!(c, tools(&["Read", "Glob"]));
        assert_eq!(
            parse_allowed_tools("---\nallowed-tools: []\n---\n").unwrap(),
            Vec::<String>::new()
        );
        assert!(parse_allowed_tools("---\nname: x\n---\nbody").is_none());
    }

    #[test]
    fn allowed_tools_narrows_and_never_widens() {
        let base = tools(&["view_file", "run_command", "web_fetch"]);
        // No field: default tier rules, nothing removed.
        assert_eq!(narrow(&base, None), base);
        // Field narrows (aliases resolve: Read -> view_file).
        let skill = tools(&["Read", "Bash(git:*)", "write_to_file"]);
        assert_eq!(
            narrow(&base, Some(&skill)),
            tools(&["view_file", "run_command"])
        );
        // A tool the base set lacks is not added by listing it.
        assert!(!narrow(&base, Some(&skill)).contains(&"write_to_file".to_string()));
        // Empty list means no tools.
        assert!(narrow(&base, Some(&[])).is_empty());
        assert!(!permits(Some(&skill), "web_fetch"));
        assert!(permits(Some(&skill), "read_file"));
    }
}

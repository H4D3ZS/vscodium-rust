//! Strict argv checking for executable tools.
//!
//! Finding "the targets" in arbitrary argv is not reliable (target files,
//! proxies, config files, random-target flags). So only listed executables may
//! run, only with listed flags, and every target-bearing value is checked.

use super::argv_table::{ToolPolicy, POLICIES};
use super::scope::Scope;
use super::target::{Host, Target};

const REPORT_EXTENSIONS: &[&str] = &[
    ".txt", ".json", ".jsonl", ".xml", ".csv", ".nmap", ".gnmap", ".log",
];

/// What a flag's value is allowed to be. The non-target kinds use narrow
/// character sets so a host name cannot be smuggled through them.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// Host, CIDR or URL that must be in scope.
    Target,
    /// Domain for passive enumeration.
    Domain,
    /// Ports, counts, rates, durations: no dots, so never an address.
    Number,
    /// Comma-separated identifiers: no dots, slashes or colons.
    Words,
    /// File extensions such as `.php,.bak`.
    Extensions,
    /// Wordlist or template path. No URLs, no `list:KEYWORD`.
    InputPath,
    /// Relative report file, or `-` for stdout.
    OutputPath,
    /// HTTP header, except `Host`.
    Header,
    /// Request body.
    Text,
}

pub fn policy_for(tool: &str) -> Option<&'static ToolPolicy> {
    POLICIES.iter().find(|p| p.tool == tool)
}

pub fn supported_tools() -> String {
    POLICIES
        .iter()
        .map(|p| p.tool)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Returns the argv to send, with the policy's forced safety flags appended.
pub fn check(policy: &ToolPolicy, scope: &Scope, argv: &[String]) -> Result<Vec<String>, String> {
    let mut targets = 0usize;
    let mut tokens = argv.iter();
    while let Some(token) = tokens.next() {
        if !token.starts_with('-') {
            if !policy.positional_targets {
                return Err(format!("{}: unexpected argument '{token}'", policy.tool));
            }
            check_target(policy, scope, token)?;
            targets += 1;
            continue;
        }
        if policy.switches.contains(&token.as_str()) {
            continue;
        }
        let (kind, value) = match split_flag(policy, token) {
            Some((kind, Some(inline))) => (kind, inline),
            Some((kind, None)) => {
                let next = tokens
                    .next()
                    .ok_or_else(|| format!("'{token}' needs a value"))?;
                (kind, next.as_str())
            }
            None => {
                return Err(format!(
                    "{}: flag '{token}' is not allowed by the scope guard",
                    policy.tool
                ))
            }
        };
        targets += check_value(policy, scope, kind, value)?;
    }
    if targets == 0 {
        return Err(format!(
            "{}: no explicit in-scope target in the arguments",
            policy.tool
        ));
    }
    Ok(argv
        .iter()
        .cloned()
        .chain(policy.forced.iter().map(|s| s.to_string()))
        .collect())
}

/// Resolves `-flag`, `-flag=value` and attached forms such as nmap's `-p80`.
fn split_flag<'a>(policy: &ToolPolicy, token: &'a str) -> Option<(Kind, Option<&'a str>)> {
    let lookup = |name: &str| {
        policy
            .flags
            .iter()
            .find(|(f, _)| *f == name)
            .map(|(_, k)| *k)
    };
    if let Some(kind) = lookup(token) {
        return Some((kind, None));
    }
    if let Some((name, value)) = token.split_once('=') {
        return lookup(name).map(|kind| (kind, Some(value)));
    }
    policy.attached.iter().find_map(|prefix| {
        let value = token.strip_prefix(prefix).filter(|v| !v.is_empty())?;
        lookup(prefix).map(|kind| (kind, Some(value)))
    })
}

fn check_target(policy: &ToolPolicy, scope: &Scope, raw: &str) -> Result<(), String> {
    // A fuzz keyword in the host would let the wordlist choose the target.
    let rest = raw.split_once("://").map_or(raw, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.to_ascii_uppercase().contains("FUZZ") {
        return Err(format!("'{raw}': fuzzing the host name is not allowed"));
    }
    let target = scope.check(raw)?;
    if policy.probes_paths && has_excluded_paths(scope, &target) {
        return Err(format!(
            "'{raw}': this host has out-of-scope paths and {} chooses its own paths",
            policy.tool
        ));
    }
    Ok(())
}

fn has_excluded_paths(scope: &Scope, target: &Target) -> bool {
    match target.host() {
        Some(host @ (Host::Name(_) | Host::Ip(_))) => scope.has_path_exclusions(host),
        None => false,
    }
}

/// Returns how many targets the value contributed.
fn check_value(
    policy: &ToolPolicy,
    scope: &Scope,
    kind: Kind,
    value: &str,
) -> Result<usize, String> {
    let all = |ok: fn(char) -> bool| !value.is_empty() && value.chars().all(ok);
    let ok = match kind {
        Kind::Target | Kind::Domain => {
            let items: Vec<&str> = if policy.comma_lists {
                value.split(',').collect()
            } else {
                vec![value]
            };
            for item in &items {
                match kind {
                    Kind::Domain => scope.check_enumeration(item)?,
                    _ => check_target(policy, scope, item)?,
                }
            }
            return Ok(items.len());
        }
        Kind::Number => all(|c| c.is_ascii_digit() || ",:-UTSsmh".contains(c)),
        Kind::Words => all(|c| c.is_ascii_alphanumeric() || ",_-".contains(c)),
        Kind::Extensions => value.split(',').all(|e| {
            e.strip_prefix('.')
                .is_some_and(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric()))
        }),
        Kind::InputPath => is_plain_path(value) && !value.contains(':'),
        Kind::OutputPath => value == "-" || is_report_path(value),
        Kind::Header => is_safe_header_line(value),
        Kind::Text => !value.starts_with('@'),
    };
    ok.then_some(0)
        .ok_or_else(|| format!("value '{value}' is not allowed here ({kind:?})"))
}

fn is_plain_path(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with(['-', '@'])
        && !value.contains("://")
        && !value.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Only report extensions, so output cannot become a template, a config or a
/// file named like a target.
fn is_report_path(value: &str) -> bool {
    is_plain_path(value)
        && !value.starts_with('/')
        && !value.split('/').any(|part| part == "..")
        && REPORT_EXTENSIONS.iter().any(|ext| value.ends_with(ext))
}

/// `Host` would redirect the request to a virtual host that was never checked.
pub fn is_safe_header_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !name.eq_ignore_ascii_case("host")
}

fn is_safe_header_line(line: &str) -> bool {
    !line.contains(['\r', '\n'])
        && line
            .split_once(':')
            .is_some_and(|(name, _)| is_safe_header_name(name))
}

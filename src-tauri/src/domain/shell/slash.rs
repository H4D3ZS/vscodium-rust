//! Slash-command table and query parsing.
//!
//! Moved out of `panels/slash.rs` so its tests run: see this module's parent
//! for why anything testable lives in the engine crate rather than the shell.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlashAction {
    /// Start a new conversation.
    NewChat,
    /// Clear the current transcript.
    Clear,
    /// Export the current conversation to Markdown.
    Export,
    /// Open the model picker.
    Model,
    /// Toggle auto-approve (yolo) mode.
    ToggleAutoApprove,
    /// Switch the agent into plan/ask mode.
    Plan,
    /// Switch the agent back to agent mode.
    Agent,
    /// Show the execution timeline for this turn.
    Trajectory,
    /// Review pending model edits.
    Review,
    /// Open settings.
    Settings,
    /// Open the Test Explorer.
    Test,
    /// Ask the release feed whether a newer build exists.
    Update,
}

#[derive(Clone, Copy, Debug)]
pub struct SlashCommand {
    pub name: &'static str,
    pub summary: &'static str,
    pub action: SlashAction,
}

/// The command table. Order is the order shown when nothing is typed yet.
pub const COMMANDS: &[SlashCommand] = &[
    SlashCommand { name: "new", summary: "Start a new conversation", action: SlashAction::NewChat },
    SlashCommand { name: "clear", summary: "Clear this transcript", action: SlashAction::Clear },
    SlashCommand { name: "model", summary: "Pick the model", action: SlashAction::Model },
    SlashCommand { name: "plan", summary: "Switch to plan mode (no edits)", action: SlashAction::Plan },
    SlashCommand { name: "agent", summary: "Switch back to agent mode", action: SlashAction::Agent },
    SlashCommand { name: "review", summary: "Review pending edits", action: SlashAction::Review },
    SlashCommand { name: "trajectory", summary: "Show what the model did", action: SlashAction::Trajectory },
    SlashCommand { name: "auto", summary: "Toggle auto-approve for tools", action: SlashAction::ToggleAutoApprove },
    SlashCommand { name: "export", summary: "Export this conversation to Markdown", action: SlashAction::Export },
    SlashCommand { name: "test", summary: "Open the Test Explorer", action: SlashAction::Test },
    SlashCommand { name: "settings", summary: "Open settings", action: SlashAction::Settings },
    SlashCommand { name: "update", summary: "Check for a newer release", action: SlashAction::Update },
];

/// The query a composer value represents, or `None` when this is not a slash
/// command at all.
///
/// Only a leading `/` counts, and only while the text is still one word: a
/// prompt that merely mentions `/usr/bin` or "and/or" must keep going to the
/// model.
pub fn query(input: &str) -> Option<&str> {
    let rest = input.strip_prefix('/')?;
    if rest.contains(char::is_whitespace) {
        return None;
    }
    Some(rest)
}

/// Commands matching `q`, prefix matches first, then substring matches.
pub fn matches(q: &str) -> Vec<&'static SlashCommand> {
    let needle = q.trim().to_lowercase();
    if needle.is_empty() {
        return COMMANDS.iter().collect();
    }
    let mut prefix: Vec<&SlashCommand> = Vec::new();
    let mut contains: Vec<&SlashCommand> = Vec::new();
    for c in COMMANDS {
        if c.name.starts_with(&needle) {
            prefix.push(c);
        } else if c.name.contains(&needle) || c.summary.to_lowercase().contains(&needle) {
            contains.push(c);
        }
    }
    prefix.extend(contains);
    prefix
}

/// Exact command for a typed value, for running `/clear` without opening the
/// list first.
pub fn exact(input: &str) -> Option<&'static SlashCommand> {
    let q = query(input)?.to_lowercase();
    COMMANDS.iter().find(|c| c.name == q)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_leading_single_word_slash_is_a_command() {
        assert_eq!(query("/clear"), Some("clear"));
        assert_eq!(query("/"), Some(""));
        // A path or a sentence that happens to contain a slash is a prompt.
        assert_eq!(query("look at /usr/bin/env"), None);
        assert_eq!(query("/clear the buffer"), None);
        assert_eq!(query("and/or"), None);
        assert_eq!(query(""), None);
    }

    #[test]
    fn prefix_matches_rank_above_substring_matches() {
        let hits = matches("a");
        // "agent" and "auto" start with the query, so they come first.
        assert!(hits[0].name.starts_with('a'));
        assert!(hits.iter().any(|c| c.name == "agent"));
        assert!(hits.iter().any(|c| c.name == "auto"));

        // A summary word finds a command whose name does not contain it.
        assert!(matches("markdown").iter().any(|c| c.name == "export"));
        // Empty query lists everything, in table order.
        assert_eq!(matches("").len(), COMMANDS.len());
        assert_eq!(matches("   ")[0].name, COMMANDS[0].name);
        // A miss is empty rather than everything.
        assert!(matches("zzzz").is_empty());
    }

    #[test]
    fn exact_matches_are_case_insensitive_and_whole() {
        assert_eq!(exact("/clear").map(|c| c.action), Some(SlashAction::Clear));
        assert_eq!(exact("/CLEAR").map(|c| c.action), Some(SlashAction::Clear));
        // A prefix is not an exact match — "/mod" should keep the list open.
        assert!(exact("/mod").is_none());
        assert!(exact("not a command").is_none());
    }

    #[test]
    fn every_command_is_reachable_by_its_own_name() {
        for c in COMMANDS {
            let typed = format!("/{}", c.name);
            assert_eq!(
                exact(&typed).map(|hit| hit.action),
                Some(c.action),
                "/{} did not resolve to itself",
                c.name
            );
        }
    }
}

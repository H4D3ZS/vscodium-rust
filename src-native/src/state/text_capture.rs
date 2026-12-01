//! Keyboard capture for single-line panel text fields (see `TextFieldCapture`).

use super::*;

/// Punctuation keys the platform reports by name.
fn punctuation(key: &str) -> Option<&'static str> {
    Some(match key {
        "comma" => ",",
        "period" | "dot" => ".",
        "slash" => "/",
        "backslash" => "\\",
        "minus" | "hyphen" => "-",
        "equal" | "equals" => "=",
        "semicolon" => ";",
        "quote" => "'",
        _ => return None,
    })
}

fn push_char(text: &mut String, key: &str, shift: bool) {
    if let Some(ch) = key.chars().next() {
        text.push(if shift { ch.to_ascii_uppercase() } else { ch });
    }
}

/// Filter fields take plain text; a named punctuation key becomes its character.
fn edit_plain(text: &mut String, key: &str, is_named: bool, mods: (bool, bool, bool)) {
    let (ctrl, shift, alt) = mods;
    if ctrl || alt {
        return;
    }
    if is_named {
        if let Some(token) = punctuation(key) {
            text.push_str(token);
        }
    } else {
        push_char(text, key, shift);
    }
}

/// Shortcut-style fields (keybindings, remote, ...): named keys are joined
/// with `+`, e.g. `ctrl+shift+p`.
fn edit_chord(text: &mut String, key: &str, is_named: bool, mods: (bool, bool, bool)) {
    let (ctrl, shift, alt) = mods;
    if is_named {
        if ctrl || alt {
            text.push('+');
        } else {
            let token = punctuation(key).unwrap_or(key);
            if !text.is_empty() && !text.ends_with(' ') && !text.ends_with('+') {
                text.push('+');
            }
            text.push_str(token);
        }
    } else if !ctrl && !alt {
        push_char(text, key, shift);
    }
}

/// Apply one non-navigation key to the captured field's text.
fn edit_text(text: &mut String, target: TextFieldCapture, key: &str, mods: (bool, bool, bool)) {
    match key {
        "backspace" | "Backspace" => {
            text.pop();
        }
        "space" | "Space" => text.push(' '),
        _ => {
            let is_named = key.len() > 1
                && key
                    .chars()
                    .all(|c| c.is_ascii_alphabetic() || c == '-' || c == '+' || c == '.');
            match target {
                TextFieldCapture::BrowserUrl
                | TextFieldCapture::TerminalFilter
                | TextFieldCapture::CraftUrl
                | TextFieldCapture::CraftGoal => edit_plain(text, key, is_named, mods),
                _ => edit_chord(text, key, is_named, mods),
            }
        }
    }
}

impl HadesNativeState {
    /// The string a capture target edits, or `None` for `TextFieldCapture::None`.
    fn captured_field(&mut self, target: TextFieldCapture) -> Option<&mut String> {
        Some(match target {
            TextFieldCapture::None => return None,
            TextFieldCapture::BrowserUrl => &mut self.browser.url,
            TextFieldCapture::OutlineFilter => &mut self.outline.filter_query,
            TextFieldCapture::ProblemsFilter => &mut self.problems.search_query,
            TextFieldCapture::KeybindingsFilter => &mut self.keybindings.filter_query,
            TextFieldCapture::TerminalFilter => &mut self.terminal.filter_query,
            TextFieldCapture::TrajectoryFilter => &mut self.trajectory.filter,
            TextFieldCapture::CraftUrl => &mut self.craft.url,
            TextFieldCapture::CraftGoal => &mut self.craft.goal,
            TextFieldCapture::RemoteHost => &mut self.remote.host,
            TextFieldCapture::RemoteUser => &mut self.remote.user,
            TextFieldCapture::RemotePort => &mut self.remote.port,
            TextFieldCapture::RemotePath => &mut self.remote.remote_path,
            TextFieldCapture::RemoteCommand => &mut self.remote.command,
            TextFieldCapture::BuildBridgeUrl => &mut self.build_studio.bridge_url,
            TextFieldCapture::BuildBridgeKey => &mut self.build_studio.api_key,
            TextFieldCapture::BuildPrompt => &mut self.build_studio.prompt,
            TextFieldCapture::HistorySearch => &mut self.chat.history_query,
            TextFieldCapture::AutomationName => &mut self.automation.draft_name,
            TextFieldCapture::AutomationPrompt => &mut self.automation.draft_prompt,
            TextFieldCapture::AutomationSchedule => &mut self.automation.draft_schedule,
            TextFieldCapture::VisualSearch => &mut self.visual.search,
            TextFieldCapture::ReFilter => &mut self.re.filter,
            TextFieldCapture::VphoneLabel => &mut self.devices.vphone_label,
            TextFieldCapture::VphonePairing => &mut self.devices.vphone_pairing_draft,
            TextFieldCapture::DebugWatch => &mut self.debug.new_watch_input,
            TextFieldCapture::DebugConsole => &mut self.debug_console.input,
            TextFieldCapture::DebugCondition => &mut self.debug.cond_input,
        })
    }

    /// Route a keystroke into whichever panel text field currently has keyboard
    /// capture. Returns true when the key was consumed.
    pub fn handle_text_capture(&mut self, key: &str, ctrl: bool, shift: bool, alt: bool) -> bool {
        let target = self.text_capture;
        if matches!(target, TextFieldCapture::None) {
            return false;
        }
        match key {
            "escape" | "Escape" | "tab" | "Tab" => self.text_capture = TextFieldCapture::None,
            "enter" | "Enter" | "return" => {
                self.text_capture = TextFieldCapture::None;
                if matches!(target, TextFieldCapture::BrowserUrl) {
                    let url = self.browser.url.trim().to_string();
                    if url.is_empty() {
                        self.toast_manager.push_warning("Enter a URL first");
                    } else {
                        self.browser.navigate(&url);
                    }
                }
            }
            _ => {
                if let Some(text) = self.captured_field(target) {
                    edit_text(text, target, key, (ctrl, shift, alt));
                }
            }
        }
        true
    }
}

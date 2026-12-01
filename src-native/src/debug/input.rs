//! Keyboard capture for the debugger's text fields (watch, console, breakpoint
//! condition). Uses the keystroke's produced character, so `(`, `>`, `*` etc.
//! can be typed in expressions.

use super::state::DebugState;
use crate::app_state::{HadesNativeState, TextFieldCapture};
use gpui_kit::gpui::KeyDownEvent;

fn is_debug_field(t: TextFieldCapture) -> bool {
    matches!(
        t,
        TextFieldCapture::DebugWatch
            | TextFieldCapture::DebugConsole
            | TextFieldCapture::DebugCondition
    )
}

/// Returns true when the key was consumed by a debugger field.
pub fn handle_key(state: &mut HadesNativeState, event: &KeyDownEvent) -> bool {
    let target = state.text_capture;
    if !is_debug_field(target) {
        return false;
    }
    let ks = &event.keystroke;
    let command = ks.modifiers.control || ks.modifiers.platform || ks.modifiers.alt;
    match ks.key.as_str() {
        "escape" => cancel(state, target),
        "enter" => submit(state, target),
        "backspace" => {
            field(state, target).pop();
        }
        _ if !command => {
            if let Some(ch) = ks.key_char.as_deref() {
                field(state, target).push_str(ch);
            }
        }
        _ => {}
    }
    true
}

fn field(state: &mut HadesNativeState, target: TextFieldCapture) -> &mut String {
    match target {
        TextFieldCapture::DebugWatch => &mut state.debug.new_watch_input,
        TextFieldCapture::DebugCondition => &mut state.debug.cond_input,
        _ => &mut state.debug_console.input,
    }
}

fn cancel(state: &mut HadesNativeState, target: TextFieldCapture) {
    state.text_capture = TextFieldCapture::None;
    if target == TextFieldCapture::DebugCondition {
        state.debug.cond_edit = None;
    }
}

fn submit(state: &mut HadesNativeState, target: TextFieldCapture) {
    match target {
        TextFieldCapture::DebugConsole => state.debug_console_submit(),
        TextFieldCapture::DebugWatch => {
            let expr = std::mem::take(&mut state.debug.new_watch_input);
            state.debug.add_watch(&expr);
            state.text_capture = TextFieldCapture::None;
        }
        _ => {
            state.debug.apply_condition_input();
            state.text_capture = TextFieldCapture::None;
        }
    }
}

/// `log: msg` makes a logpoint, `hit: 3` a hit count, anything else a condition.
pub fn parse_condition(text: &str) -> (Option<String>, Option<String>, Option<String>) {
    let t = text.trim();
    let part = |p: &str| {
        t.strip_prefix(p)
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty())
    };
    if t.is_empty() {
        (None, None, None)
    } else if t.starts_with("log:") {
        (None, None, part("log:"))
    } else if t.starts_with("hit:") {
        (None, part("hit:"), None)
    } else {
        (Some(t.to_string()), None, None)
    }
}

impl DebugState {
    /// Start editing breakpoint `id`'s condition, prefilled with what it has.
    pub fn begin_condition_edit(&mut self, id: usize) {
        let Some(bp) = self.breakpoints.iter().find(|b| b.id == id) else {
            return;
        };
        self.cond_input = match (&bp.log_message, &bp.hit_condition, &bp.condition) {
            (Some(l), _, _) => format!("log: {l}"),
            (_, Some(h), _) => format!("hit: {h}"),
            (_, _, Some(c)) => c.clone(),
            _ => String::new(),
        };
        self.cond_edit = Some(id);
    }

    pub fn apply_condition_input(&mut self) {
        let Some(id) = self.cond_edit.take() else {
            return;
        };
        let (cond, hit, log) = parse_condition(&self.cond_input);
        self.cond_input.clear();
        let Some(bp) = self.breakpoints.iter_mut().find(|b| b.id == id) else {
            return;
        };
        (bp.condition, bp.hit_condition, bp.log_message) = (cond, hit, log);
        let file = bp.file.clone();
        self.breakpoints_changed(&file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condition_syntax() {
        assert_eq!(parse_condition("x > 3"), (Some("x > 3".into()), None, None));
        assert_eq!(parse_condition("hit: 5"), (None, Some("5".into()), None));
        assert_eq!(
            parse_condition(" log: x={x} "),
            (None, None, Some("x={x}".into()))
        );
        assert_eq!(parse_condition("  "), (None, None, None));
    }

    #[test]
    fn editing_a_condition_updates_the_breakpoint() {
        let mut d = DebugState::default();
        d.toggle_breakpoint("/w/a.rs", 4);
        let id = d.breakpoints[0].id;
        d.begin_condition_edit(id);
        d.cond_input = "n == 2".into();
        d.apply_condition_input();
        assert_eq!(d.breakpoints[0].condition.as_deref(), Some("n == 2"));
        assert_eq!(
            d.dap_breakpoints("/w/a.rs")[0].condition.as_deref(),
            Some("n == 2")
        );
    }
}

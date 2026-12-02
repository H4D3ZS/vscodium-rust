use super::*;
use gpui_kit::{
    gpui::{KeyDownEvent, Keystroke},
    Context,
};
use std::borrow::Cow;

impl HadesNativeState {
    pub(crate) fn handle_terminal_key(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<crate::HadesAppView>,
    ) -> bool {
        if self.layout.focused != FocusedPanel::Terminal
            || !self.layout.bottom_open
            || self.layout.bottom_tab != BottomPanelTab::Terminal
            || self.text_capture != TextFieldCapture::None
        {
            return false;
        }

        if self.terminal.warp_mode {
            return self.handle_blocks_key(event, cx);
        }

        let stroke = &event.keystroke;
        let key = stroke.key.as_str();
        let modifiers = stroke.modifiers;
        if (modifiers.control || modifiers.platform) && modifiers.shift && !modifiers.alt {
            match key.to_ascii_lowercase().as_str() {
                "t" => self.spawn_terminal(None),
                "w" => self.terminal.kill_active(),
                _ => return self.handle_terminal_screen_key(event, cx),
            }
            cx.notify();
            return true;
        }
        if self.handle_terminal_screen_key(event, cx) {
            return true;
        }
        let Some(input) = terminal_bytes(stroke) else {
            return false;
        };
        if let Some(pty) = self.ensure_pty() {
            if let Err(error) = pty.write_raw(&input) {
                self.toast_manager
                    .push_error(&format!("Terminal input failed: {error}"));
            }
        }
        if let Some(screen) = self.terminal.screen_view.clone() {
            screen.update(cx, |view, cx| view.follow_live_input(cx));
        }
        cx.notify();
        true
    }

    fn handle_terminal_screen_key(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<crate::HadesAppView>,
    ) -> bool {
        let Some(screen) = self.terminal.screen_view.clone() else {
            return false;
        };
        match screen.update(cx, |view, cx| view.handle_key(event, cx)) {
            Ok(handled) => handled,
            Err(error) => {
                self.toast_manager
                    .push_error(&format!("Terminal input failed: {error}"));
                cx.notify();
                true
            }
        }
    }

    fn handle_blocks_key(
        &mut self,
        event: &KeyDownEvent,
        cx: &mut Context<crate::HadesAppView>,
    ) -> bool {
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let ctrl = modifiers.control && !modifiers.platform && !modifiers.alt && !modifiers.shift;
        let paste = !modifiers.alt && (modifiers.platform || modifiers.control);
        if (modifiers.platform || modifiers.control || modifiers.alt)
            && !ctrl
            && !(key.eq_ignore_ascii_case("v") && paste)
            && terminal_text(event).is_none()
        {
            return false;
        }
        match key {
            "enter" => {
                // A running block consumes Enter as stdin (answering
                // a prompt); otherwise Enter runs the typed command.
                if self.terminal.active_running_block_id().is_some() {
                    self.terminal.send_input_to_running_block();
                } else {
                    let cmd = self.terminal.input.clone();
                    self.execute_terminal_command(&cmd);
                }
                cx.notify();
            }
            "up" => {
                self.terminal.history_prev();
                cx.notify();
            }
            "down" => {
                self.terminal.history_next();
                cx.notify();
            }
            "left" => {
                self.terminal.caret_left();
                cx.notify();
            }
            "right" => {
                self.terminal.caret_right();
                cx.notify();
            }
            "home" => {
                self.terminal.caret_home();
                cx.notify();
            }
            "end" => {
                self.terminal.caret_end();
                cx.notify();
            }
            "delete" => {
                self.terminal.delete();
                cx.notify();
            }
            "backspace" => {
                self.terminal.backspace();
                cx.notify();
            }
            "a" if ctrl => {
                self.terminal.caret_home();
                cx.notify();
            }
            "e" if ctrl => {
                self.terminal.caret_end();
                cx.notify();
            }
            "w" if ctrl => {
                self.terminal.delete_word_back();
                cx.notify();
            }
            "u" if ctrl => {
                self.terminal.kill_to_start();
                cx.notify();
            }
            "k" if ctrl => {
                self.terminal.kill_to_end();
                cx.notify();
            }
            "c" if ctrl => {
                // Interrupt the running block if any; else clear the line.
                if !self.terminal.interrupt_running_block() {
                    self.terminal.set_input(String::new());
                }
                cx.notify();
            }
            "l" if ctrl => {
                self.terminal.clear();
                self.terminal.clear_blocks();
                cx.notify();
            }
            "v" | "V" if paste => {
                if let Some(item) = cx.read_from_clipboard() {
                    if let Some(text) = item.text() {
                        self.terminal.insert(&text);
                        cx.notify();
                    }
                }
            }
            _ => {
                let Some(text) = terminal_text(event) else {
                    return false;
                };
                self.terminal.insert(text);
                cx.notify();
            }
        }
        true
    }
}

fn terminal_text(event: &KeyDownEvent) -> Option<&str> {
    printable(&event.keystroke)
}

fn printable(stroke: &Keystroke) -> Option<&str> {
    if stroke.modifiers.control || stroke.modifiers.platform {
        return None;
    }
    let key = stroke.key.as_str();
    stroke
        .key_char
        .as_deref()
        .filter(|text| !text.is_empty() && text.chars().all(|ch| !ch.is_control()))
        .or_else(|| (!stroke.modifiers.alt && key == "space").then_some(" "))
        .or_else(|| (!stroke.modifiers.alt && key.chars().count() == 1).then_some(key))
}

fn terminal_bytes(stroke: &Keystroke) -> Option<Cow<'_, [u8]>> {
    let modifiers = stroke.modifiers;
    let key = stroke.key.as_str();
    if modifiers.platform {
        return None;
    }
    if modifiers.control {
        if modifiers.alt || modifiers.shift || matches!(key, "j" | "J") {
            return None;
        }
        let code = match key.as_bytes() {
            [letter @ (b'a'..=b'z' | b'A'..=b'Z')] => letter & 0x1f,
            [b'[' | b'\\' | b']' | b'^' | b'_'] => key.as_bytes()[0] & 0x1f,
            _ => return None,
        };
        return Some(Cow::Owned(vec![code]));
    }
    let special: &[u8] = match key {
        "enter" | "return" => b"\r",
        "backspace" => b"\x7f",
        "tab" if modifiers.shift => b"\x1b[Z",
        "tab" => b"\t",
        "up" => b"\x1b[A",
        "down" => b"\x1b[B",
        "right" => b"\x1b[C",
        "left" => b"\x1b[D",
        "home" => b"\x1b[H",
        "end" => b"\x1b[F",
        "insert" => b"\x1b[2~",
        "delete" => b"\x1b[3~",
        "pageup" => b"\x1b[5~",
        "pagedown" => b"\x1b[6~",
        "escape" => b"\x1b",
        _ => return printable(stroke).map(|text| Cow::Borrowed(text.as_bytes())),
    };
    Some(Cow::Borrowed(special))
}

#[cfg(test)]
mod tests {
    use super::terminal_bytes;
    use gpui_kit::gpui::{Keystroke, Modifiers};

    fn key(name: &str, text: Option<&str>, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            key: name.into(),
            key_char: text.map(str::to_owned),
            modifiers,
        }
    }

    #[test]
    fn sends_layout_text_and_terminal_control_bytes() {
        let plain = Modifiers::default();
        let ctrl = Modifiers {
            control: true,
            ..plain
        };
        let cmd = Modifiers {
            platform: true,
            ..plain
        };
        for (stroke, expected) in [
            (key("space", None, plain), &b" "[..]),
            (key("9", Some("("), plain), &b"("[..]),
            (key("e", Some("é"), plain), "é".as_bytes()),
            (key("enter", None, plain), &b"\r"[..]),
            (key("backspace", None, plain), &b"\x7f"[..]),
            (key("c", None, ctrl), &b"\x03"[..]),
            (key("d", None, ctrl), &b"\x04"[..]),
        ] {
            assert_eq!(terminal_bytes(&stroke).as_deref(), Some(expected));
        }
        assert!(terminal_bytes(&key("c", None, cmd)).is_none());
        assert!(terminal_bytes(&key("`", None, ctrl)).is_none());
    }
}

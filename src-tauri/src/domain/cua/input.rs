//! Synthetic mouse and keyboard input for Computer Use, via `enigo`.
//!
//! One cross-platform API instead of three shell-outs, which matters most for
//! keyboard input: `osascript` key codes, Windows `SendKeys` escapes and
//! `xdotool` key names disagree about almost every non-alphanumeric key, and
//! that disagreement lands as the wrong character in the user's editor.
//!
//! What platforms still demand of the user:
//! - **macOS** — Accessibility permission. Without it the calls succeed and
//!   nothing moves, so [`act`] verifies a pointer move actually took effect and
//!   says so.
//! - **Linux/X11** — works directly. **Wayland** — only through the portal, so
//!   input may be refused even when capture works.
//!
//! The key-name mapping is pure and tested; everything else needs a desktop.

use anyhow::{anyhow, Result};
use enigo::{
    Axis, Button as EButton, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings,
};
use serde_json::{json, Value};

use super::{clamp_to_screen, Button, CuaAction};

fn connect() -> Result<Enigo> {
    Enigo::new(&Settings::default()).map_err(|e| {
        anyhow!(
            "cannot drive input: {e}. On macOS grant Accessibility to this app in \
             System Settings → Privacy & Security; on Wayland input goes through \
             the portal and may be refused."
        )
    })
}

/// Primary display size in pixels.
pub fn screen_size() -> Result<(i32, i32)> {
    connect()?
        .main_display()
        .map_err(|e| anyhow!("cannot read the display size: {e}"))
}

/// Current pointer position.
pub fn cursor_position() -> Result<(i32, i32)> {
    connect()?
        .location()
        .map_err(|e| anyhow!("cannot read the cursor position: {e}"))
}

/// Translate a key name into an `enigo` key.
///
/// Accepts the spellings models actually emit — `Return`, `enter`, `esc`,
/// `ctrl`, `cmd`, `pagedown`, `f5` — plus any single character. Returns `None`
/// for anything unrecognised, because pressing an arbitrary fallback key is
/// worse than refusing.
pub fn key_from_name(name: &str) -> Option<Key> {
    let n = name.trim();
    // A single character is itself, including "+" and uppercase letters.
    let mut chars = n.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(Key::Unicode(c));
    }
    let lower = n.to_ascii_lowercase();

    // Function keys, F1..F24. enigo names each one individually, so this is a
    // table rather than `Key::F(n)`.
    if let Some(num) = lower.strip_prefix('f') {
        if let Ok(i) = num.parse::<u8>() {
            return function_key(i);
        }
    }

    Some(match lower.as_str() {
        "return" | "enter" | "cr" => Key::Return,
        "tab" => Key::Tab,
        "space" | "spacebar" => Key::Space,
        "backspace" | "back" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "escape" | "esc" => Key::Escape,
        "up" | "uparrow" | "arrowup" => Key::UpArrow,
        "down" | "downarrow" | "arrowdown" => Key::DownArrow,
        "left" | "leftarrow" | "arrowleft" => Key::LeftArrow,
        "right" | "rightarrow" | "arrowright" => Key::RightArrow,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "pgup" => Key::PageUp,
        "pagedown" | "pgdn" | "pgdown" => Key::PageDown,
        "shift" => Key::Shift,
        "control" | "ctrl" => Key::Control,
        "alt" | "option" | "opt" => Key::Alt,
        // One name for the platform's own command modifier: Cmd on macOS, Super
        // elsewhere. A model that asks for "cmd+s" on Linux means Super+S.
        "meta" | "cmd" | "command" | "super" | "win" => Key::Meta,
        "capslock" => Key::CapsLock,
        _ => return None,
    })
}

/// F1..F24. Anything outside that is not a function key, so it is refused
/// rather than clamped onto F24.
fn function_key(i: u8) -> Option<Key> {
    Some(match i {
        1 => Key::F1, 2 => Key::F2, 3 => Key::F3, 4 => Key::F4,
        5 => Key::F5, 6 => Key::F6, 7 => Key::F7, 8 => Key::F8,
        9 => Key::F9, 10 => Key::F10, 11 => Key::F11, 12 => Key::F12,
        13 => Key::F13, 14 => Key::F14, 15 => Key::F15, 16 => Key::F16,
        17 => Key::F17, 18 => Key::F18, 19 => Key::F19, 20 => Key::F20,
        // macOS stops at F20; enigo only defines these elsewhere.
        #[cfg(not(target_os = "macos"))]
        21 => Key::F21,
        #[cfg(not(target_os = "macos"))]
        22 => Key::F22,
        #[cfg(not(target_os = "macos"))]
        23 => Key::F23,
        #[cfg(not(target_os = "macos"))]
        24 => Key::F24,
        _ => return None,
    })
}

fn to_enigo_button(b: Button) -> EButton {
    match b {
        Button::Left => EButton::Left,
        Button::Middle => EButton::Middle,
        Button::Right => EButton::Right,
    }
}

/// Move the pointer, clamped into the display.
fn warp(e: &mut Enigo, at: (i32, i32)) -> Result<(i32, i32)> {
    let size = e.main_display().unwrap_or((0, 0));
    let (x, y) = clamp_to_screen(at, size);
    e.move_mouse(x, y, Coordinate::Abs)
        .map_err(|err| anyhow!("cannot move the pointer: {err}"))?;
    Ok((x, y))
}

/// Perform one input action.
pub fn act(action: &CuaAction) -> Result<Value> {
    let mut e = connect()?;

    match action {
        CuaAction::Screenshot | CuaAction::ScreenSize | CuaAction::CursorPosition => {
            Err(anyhow!("not an input action"))
        }

        CuaAction::MouseMove { x, y } => {
            let before = e.location().ok();
            let (cx, cy) = warp(&mut e, (*x, *y))?;
            // On macOS a missing Accessibility grant makes this a no-op that
            // still returns Ok. Catch it here rather than letting the agent
            // click blind at the old position.
            if let (Some(b), Ok(after)) = (before, e.location()) {
                if b == after && (b.0 != cx || b.1 != cy) {
                    return Err(anyhow!(
                        "the pointer did not move — input appears blocked. On macOS grant \
                         Accessibility to this app in System Settings → Privacy & Security."
                    ));
                }
            }
            Ok(json!({ "x": cx, "y": cy }))
        }

        CuaAction::Click { button, count, at } => {
            let moved = match at {
                Some(p) => Some(warp(&mut e, *p)?),
                None => None,
            };
            let b = to_enigo_button(*button);
            for _ in 0..*count {
                e.button(b, Direction::Click)
                    .map_err(|err| anyhow!("cannot click: {err}"))?;
            }
            Ok(json!({
                "clicked": count,
                "x": moved.map(|m| m.0),
                "y": moved.map(|m| m.1),
            }))
        }

        CuaAction::Drag { button, from, to } => {
            if let Some(p) = from {
                warp(&mut e, *p)?;
            }
            let b = to_enigo_button(*button);
            e.button(b, Direction::Press)
                .map_err(|err| anyhow!("cannot press the button: {err}"))?;
            // Release even if the move fails, or the desktop is left with a
            // button held down and every later click goes somewhere strange.
            let moved = warp(&mut e, *to);
            let released = e
                .button(b, Direction::Release)
                .map_err(|err| anyhow!("cannot release the button: {err}"));
            let (x, y) = moved?;
            released?;
            Ok(json!({ "dragged_to_x": x, "dragged_to_y": y }))
        }

        CuaAction::Scroll {
            amount,
            horizontal,
            at,
        } => {
            if let Some(p) = at {
                warp(&mut e, *p)?;
            }
            let axis = if *horizontal {
                Axis::Horizontal
            } else {
                Axis::Vertical
            };
            e.scroll(*amount, axis)
                .map_err(|err| anyhow!("cannot scroll: {err}"))?;
            Ok(json!({ "scrolled": amount }))
        }

        CuaAction::TypeText { text } => {
            e.text(text)
                .map_err(|err| anyhow!("cannot type: {err}"))?;
            Ok(json!({ "typed": text.chars().count() }))
        }

        CuaAction::Key { key, modifiers } => {
            let main = key_from_name(key)
                .ok_or_else(|| anyhow!("unknown key {key:?} — try \"Return\", \"Escape\", \"a\""))?;
            let mods: Vec<Key> = modifiers
                .iter()
                .map(|m| {
                    key_from_name(m).ok_or_else(|| anyhow!("unknown modifier {m:?}"))
                })
                .collect::<Result<_>>()?;

            for m in &mods {
                e.key(*m, Direction::Press)
                    .map_err(|err| anyhow!("cannot hold a modifier: {err}"))?;
            }
            let pressed = e
                .key(main, Direction::Click)
                .map_err(|err| anyhow!("cannot press the key: {err}"));
            // Release modifiers in reverse, unconditionally: a stuck Ctrl turns
            // every later keystroke into a shortcut.
            for m in mods.iter().rev() {
                let _ = e.key(*m, Direction::Release);
            }
            pressed?;
            Ok(json!({ "pressed": key, "modifiers": modifiers }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_the_key_names_models_actually_emit() {
        assert_eq!(key_from_name("Return"), Some(Key::Return));
        assert_eq!(key_from_name("enter"), Some(Key::Return));
        assert_eq!(key_from_name("  ESC  "), Some(Key::Escape));
        assert_eq!(key_from_name("pagedown"), Some(Key::PageDown));
        assert_eq!(key_from_name("pgdn"), Some(Key::PageDown));
        assert_eq!(key_from_name("ArrowUp"), Some(Key::UpArrow));
    }

    #[test]
    fn single_characters_are_themselves() {
        assert_eq!(key_from_name("a"), Some(Key::Unicode('a')));
        // Case is preserved for characters, unlike the named keys.
        assert_eq!(key_from_name("S"), Some(Key::Unicode('S')));
        assert_eq!(key_from_name("+"), Some(Key::Unicode('+')));
        assert_eq!(key_from_name("é"), Some(Key::Unicode('é')));
    }

    #[test]
    fn function_keys_are_bounded() {
        assert_eq!(key_from_name("F1"), Some(Key::F1));
        assert_eq!(key_from_name("f12"), Some(Key::F12));
        assert_eq!(key_from_name("F20"), Some(Key::F20));
        // macOS has no F21+, so the highest valid key differs per platform.
        #[cfg(not(target_os = "macos"))]
        assert_eq!(key_from_name("F24"), Some(Key::F24));
        #[cfg(target_os = "macos")]
        assert_eq!(key_from_name("F21"), None);
        // Past the real range on every platform, and not a key at all.
        assert_eq!(key_from_name("F25"), None);
        assert_eq!(key_from_name("F0"), None);
        assert_eq!(key_from_name("fnord"), None);
    }

    #[test]
    fn the_command_modifier_has_one_name_per_platform() {
        // A model says cmd on macOS and super on Linux for the same intent.
        for n in ["meta", "cmd", "Command", "super", "win"] {
            assert_eq!(key_from_name(n), Some(Key::Meta), "{n}");
        }
        for n in ["ctrl", "Control"] {
            assert_eq!(key_from_name(n), Some(Key::Control), "{n}");
        }
        for n in ["alt", "option", "opt"] {
            assert_eq!(key_from_name(n), Some(Key::Alt), "{n}");
        }
    }

    #[test]
    fn an_unknown_key_is_refused_rather_than_defaulted() {
        // Pressing some fallback key because the name was unrecognised is how
        // an agent types into the wrong place.
        assert_eq!(key_from_name("launchpad"), None);
        assert_eq!(key_from_name(""), None);
        assert_eq!(key_from_name("ctrl-alt-del"), None);
    }

    #[test]
    fn buttons_translate_one_for_one() {
        assert_eq!(to_enigo_button(Button::Left), EButton::Left);
        assert_eq!(to_enigo_button(Button::Middle), EButton::Middle);
        assert_eq!(to_enigo_button(Button::Right), EButton::Right);
    }
}

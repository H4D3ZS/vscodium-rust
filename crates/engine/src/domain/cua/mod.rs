//! Computer Use (CUA): let the agent see the screen and drive the mouse and
//! keyboard.
//!
//! Upstream `packages/zcode-cua` is a fail-closed stub — its README says the
//! build ships without Computer Use and every surface returns unavailable. So
//! this is not a port; it is a new feature, and it carries the largest security
//! surface in the codebase: an agent that can click anything can click
//! "Confirm" on anything.
//!
//! Three rules follow from that, and they are enforced here rather than in the
//! caller:
//!
//! 1. **Off by default.** [`is_enabled`] is false until something turns it on,
//!    so a fresh install cannot be driven. `KORTEX_CUA=1` opts in at startup
//!    for headless use; the UI toggle calls [`set_enabled`].
//! 2. **One kill switch that wins.** [`disarm`] turns it off and is what the
//!    UI's stop control calls. Every action re-checks the gate immediately
//!    before acting, so a disarm lands even mid-run.
//! 3. **Every action is a dangerous tool.** `classify_tool` marks
//!    `computer_use` Dangerous, so each call goes through the same permission
//!    dialog as `run_command` unless the user is in YOLO mode.
//!
//! The parsing, clamping and key mapping in here are pure and tested. The
//! parts that actually touch the machine live in [`capture`] and [`input`].

pub mod capture;
pub mod input;
pub mod permission;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde_json::{json, Value};

/// Armed state. Off until something arms it — see the module docs.
static ENABLED: AtomicBool = AtomicBool::new(false);
/// Actions performed since startup, for the UI to show that something is
/// driving the machine.
static ACTIONS: AtomicU64 = AtomicU64::new(0);

/// Whether Computer Use may act. Reads the `KORTEX_CUA` opt-in once, so a
/// headless run can arm it without a UI, but an explicit [`set_enabled`] or
/// [`disarm`] always wins afterwards.
pub fn is_enabled() -> bool {
    static INIT: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    INIT.get_or_init(|| {
        if matches!(
            std::env::var("KORTEX_CUA").ok().as_deref(),
            Some("1") | Some("true")
        ) {
            ENABLED.store(true, Ordering::SeqCst);
        }
    });
    ENABLED.load(Ordering::SeqCst)
}

pub fn set_enabled(on: bool) {
    let _ = is_enabled(); // settle the env opt-in first, so it cannot overwrite this
    ENABLED.store(on, Ordering::SeqCst);
}

/// The kill switch. Nothing re-arms on its own.
pub fn disarm() {
    set_enabled(false);
}

/// How many actions have been performed since startup.
pub fn action_count() -> u64 {
    ACTIONS.load(Ordering::Relaxed)
}

/// A single Computer Use action, as the model asks for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CuaAction {
    Screenshot,
    ScreenSize,
    CursorPosition,
    MouseMove {
        x: i32,
        y: i32,
    },
    Click {
        button: Button,
        count: u32,
        at: Option<(i32, i32)>,
    },
    Drag {
        button: Button,
        from: Option<(i32, i32)>,
        to: (i32, i32),
    },
    Scroll {
        amount: i32,
        horizontal: bool,
        at: Option<(i32, i32)>,
    },
    TypeText {
        text: String,
    },
    Key {
        key: String,
        modifiers: Vec<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Button {
    #[default]
    Left,
    Middle,
    Right,
}

impl Button {
    fn parse(name: Option<&str>) -> Result<Self, String> {
        match name.unwrap_or("left").trim().to_ascii_lowercase().as_str() {
            "left" | "l" | "" => Ok(Button::Left),
            "middle" | "m" => Ok(Button::Middle),
            "right" | "r" => Ok(Button::Right),
            other => Err(format!(
                "button: expected left, middle or right, got {other:?}"
            )),
        }
    }
}

/// Upper bound on a single `type` action. A model that pastes a megabyte into
/// the focused window is a hang, not a feature.
pub const MAX_TYPE_LEN: usize = 4096;

/// Upper bound on one scroll, in lines. Stops a runaway `amount` from scrolling
/// for minutes.
pub const MAX_SCROLL: i32 = 100;

fn coord(args: &Value, kx: &str, ky: &str) -> Result<Option<(i32, i32)>, String> {
    let x = args.get(kx).and_then(Value::as_i64);
    let y = args.get(ky).and_then(Value::as_i64);
    match (x, y) {
        (Some(x), Some(y)) => Ok(Some((x as i32, y as i32))),
        (None, None) => Ok(None),
        _ => Err(format!("{kx}/{ky}: give both or neither")),
    }
}

impl CuaAction {
    /// Parse one action out of the tool arguments.
    ///
    /// Errors are returned rather than defaulted: guessing a coordinate or a
    /// button for a malformed call means clicking somewhere nobody asked for.
    pub fn from_json(args: &Value) -> Result<Self, String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .ok_or_else(|| "action: missing (e.g. \"screenshot\", \"click\")".to_string())?;

        let at = coord(args, "x", "y")?;

        match action.as_str() {
            "screenshot" | "screen" | "capture" => Ok(CuaAction::Screenshot),
            "screen_size" | "size" | "display" => Ok(CuaAction::ScreenSize),
            "cursor" | "cursor_position" | "position" => Ok(CuaAction::CursorPosition),

            "move" | "mouse_move" => {
                let (x, y) = at.ok_or_else(|| "move: needs x and y".to_string())?;
                Ok(CuaAction::MouseMove { x, y })
            }

            "click" | "left_click" | "right_click" | "middle_click" | "double_click"
            | "triple_click" => {
                // The action name carries the button and count for the
                // shorthand spellings a model reaches for first.
                let (button, count) = match action.as_str() {
                    "right_click" => (Button::Right, 1),
                    "middle_click" => (Button::Middle, 1),
                    "double_click" => (Button::parse(args.get("button").and_then(Value::as_str))?, 2),
                    "triple_click" => (Button::parse(args.get("button").and_then(Value::as_str))?, 3),
                    _ => (
                        Button::parse(args.get("button").and_then(Value::as_str))?,
                        args.get("count").and_then(Value::as_u64).unwrap_or(1) as u32,
                    ),
                };
                if count == 0 || count > 3 {
                    return Err(format!("count: expected 1..=3, got {count}"));
                }
                Ok(CuaAction::Click { button, count, at })
            }

            "drag" | "mouse_drag" => {
                let to = coord(args, "to_x", "to_y")?
                    .ok_or_else(|| "drag: needs to_x and to_y".to_string())?;
                Ok(CuaAction::Drag {
                    button: Button::parse(args.get("button").and_then(Value::as_str))?,
                    from: at,
                    to,
                })
            }

            "scroll" => {
                let amount = args
                    .get("amount")
                    .or_else(|| args.get("clicks"))
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "scroll: needs amount (negative scrolls up/left)".to_string())?
                    as i32;
                if amount == 0 {
                    return Err("scroll: amount must not be 0".to_string());
                }
                if amount.abs() > MAX_SCROLL {
                    return Err(format!(
                        "scroll: amount {amount} exceeds the {MAX_SCROLL}-line cap"
                    ));
                }
                let horizontal = args
                    .get("axis")
                    .and_then(Value::as_str)
                    .map(|a| a.trim().to_ascii_lowercase().starts_with('h'))
                    .unwrap_or(false);
                Ok(CuaAction::Scroll {
                    amount,
                    horizontal,
                    at,
                })
            }

            "type" | "type_text" | "text" => {
                let text = args
                    .get("text")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "type: needs text".to_string())?;
                if text.is_empty() {
                    return Err("type: text must not be empty".to_string());
                }
                if text.len() > MAX_TYPE_LEN {
                    return Err(format!(
                        "type: {} bytes exceeds the {MAX_TYPE_LEN}-byte cap",
                        text.len()
                    ));
                }
                Ok(CuaAction::TypeText {
                    text: text.to_string(),
                })
            }

            "key" | "keypress" | "hotkey" => {
                let key = args
                    .get("key")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "key: needs key (e.g. \"Return\", \"a\")".to_string())?
                    .to_string();
                // Accept both `modifiers: ["ctrl"]` and `key: "ctrl+s"`.
                let mut modifiers: Vec<String> = args
                    .get("modifiers")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(|s| s.trim().to_ascii_lowercase())
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default();
                let key = if key.contains('+') && key.len() > 1 {
                    let mut parts: Vec<&str> = key.split('+').map(str::trim).collect();
                    let last = parts.pop().unwrap_or_default().to_string();
                    modifiers.extend(parts.into_iter().map(|p| p.to_ascii_lowercase()));
                    last
                } else {
                    key
                };
                if key.is_empty() {
                    return Err("key: no key left after parsing modifiers".to_string());
                }
                Ok(CuaAction::Key { key, modifiers })
            }

            other => Err(format!(
                "action: unknown action {other:?} — expected screenshot, screen_size, cursor, \
                 move, click, double_click, right_click, drag, scroll, type or key"
            )),
        }
    }

    /// Whether this action changes anything on the machine. Reads are still
    /// permission-gated, but the distinction is worth surfacing to the user.
    pub fn is_write(&self) -> bool {
        !matches!(
            self,
            CuaAction::Screenshot | CuaAction::ScreenSize | CuaAction::CursorPosition
        )
    }

    /// Short description for the permission dialog and the activity log.
    pub fn summary(&self) -> String {
        match self {
            CuaAction::Screenshot => "capture the screen".to_string(),
            CuaAction::ScreenSize => "read the screen size".to_string(),
            CuaAction::CursorPosition => "read the cursor position".to_string(),
            CuaAction::MouseMove { x, y } => format!("move the pointer to {x},{y}"),
            CuaAction::Click { button, count, at } => {
                let where_ = at
                    .map(|(x, y)| format!(" at {x},{y}"))
                    .unwrap_or_else(|| " at the current position".to_string());
                format!("{count}× {button:?} click{where_}")
            }
            CuaAction::Drag { button, from, to } => {
                let f = from
                    .map(|(x, y)| format!("{x},{y}"))
                    .unwrap_or_else(|| "the current position".to_string());
                format!("drag with {button:?} from {f} to {},{}", to.0, to.1)
            }
            CuaAction::Scroll {
                amount, horizontal, ..
            } => format!(
                "scroll {amount} {}",
                if *horizontal { "horizontally" } else { "vertically" }
            ),
            CuaAction::TypeText { text } => {
                format!("type {} characters", text.chars().count())
            }
            CuaAction::Key { key, modifiers } => {
                if modifiers.is_empty() {
                    format!("press {key}")
                } else {
                    format!("press {}+{key}", modifiers.join("+"))
                }
            }
        }
    }
}

/// Hold a coordinate inside the display.
///
/// A model that reasons about a scaled screenshot routinely lands a few pixels
/// outside, and on macOS an off-screen warp silently does nothing — so clamp
/// rather than reject. A zero-sized display (no screen, headless CI) clamps to
/// the origin instead of panicking on the modulo.
pub fn clamp_to_screen((x, y): (i32, i32), (w, h): (i32, i32)) -> (i32, i32) {
    let cx = if w <= 0 { 0 } else { x.clamp(0, w - 1) };
    let cy = if h <= 0 { 0 } else { y.clamp(0, h - 1) };
    (cx, cy)
}

/// What a disabled Computer Use returns. A refusal the model can read and stop
/// retrying, rather than an error it treats as transient.
fn disabled() -> Value {
    json!({
        "status": "rejected",
        "error": "Computer Use is disabled. Turn it on in the Computer Use panel \
                  (or start with KORTEX_CUA=1). It is off by default because it \
                  can click and type anywhere on this machine."
    })
}

/// Parse and perform one action.
///
/// The gate is re-read here, immediately before acting, so the kill switch
/// lands even on a queued call.
pub fn execute(args: &Value) -> Value {
    if !is_enabled() {
        return disabled();
    }
    let action = match CuaAction::from_json(args) {
        Ok(a) => a,
        Err(why) => return json!({ "status": "error", "error": why }),
    };
    perform(&action)
}

/// Perform an already-parsed action. Split out so the tool layer can show the
/// summary in its permission prompt before anything happens.
pub fn perform(action: &CuaAction) -> Value {
    if !is_enabled() {
        return disabled();
    }
    ACTIONS.fetch_add(1, Ordering::Relaxed);

    let result = match action {
        CuaAction::Screenshot => capture::screenshot(),
        CuaAction::ScreenSize => input::screen_size().map(|(w, h)| json!({ "width": w, "height": h })),
        CuaAction::CursorPosition => input::cursor_position().map(|(x, y)| json!({ "x": x, "y": y })),
        other => input::act(other),
    };

    match result {
        Ok(mut v) => {
            if let Some(obj) = v.as_object_mut() {
                obj.entry("status").or_insert_with(|| json!("success"));
                obj.insert("action".into(), json!(action.summary()));
            }
            v
        }
        Err(why) => json!({
            "status": "error",
            "action": action.summary(),
            "error": why.to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_the_shorthand_spellings_a_model_reaches_for() {
        let p = |v: Value| CuaAction::from_json(&v);

        assert_eq!(p(json!({"action": "screenshot"})).unwrap(), CuaAction::Screenshot);
        assert_eq!(p(json!({"action": "SCREEN"})).unwrap(), CuaAction::Screenshot);
        assert_eq!(p(json!({"action": "cursor"})).unwrap(), CuaAction::CursorPosition);

        assert_eq!(
            p(json!({"action": "move", "x": 10, "y": 20})).unwrap(),
            CuaAction::MouseMove { x: 10, y: 20 }
        );

        // The button and the count can come from the action name alone.
        assert_eq!(
            p(json!({"action": "right_click"})).unwrap(),
            CuaAction::Click { button: Button::Right, count: 1, at: None }
        );
        assert_eq!(
            p(json!({"action": "double_click", "x": 1, "y": 2})).unwrap(),
            CuaAction::Click { button: Button::Left, count: 2, at: Some((1, 2)) }
        );
        assert_eq!(
            p(json!({"action": "click", "button": "MIDDLE"})).unwrap(),
            CuaAction::Click { button: Button::Middle, count: 1, at: None }
        );
    }

    #[test]
    fn a_half_given_coordinate_is_an_error_not_a_guess() {
        // Clicking at (x, 0) because y was missing is how an agent closes a
        // window it never meant to touch.
        let err = CuaAction::from_json(&json!({"action": "click", "x": 5})).unwrap_err();
        assert!(err.contains("both or neither"), "{err}");
        assert!(CuaAction::from_json(&json!({"action": "move", "y": 5})).is_err());
        // Neither is fine: click wherever the pointer already is.
        assert!(CuaAction::from_json(&json!({"action": "click"})).is_ok());
    }

    #[test]
    fn rejects_malformed_and_unbounded_requests() {
        let e = |v: Value| CuaAction::from_json(&v).unwrap_err();

        assert!(e(json!({})).contains("action: missing"));
        assert!(e(json!({"action": "fly"})).contains("unknown action"));
        assert!(e(json!({"action": "click", "button": "foot"})).contains("left, middle or right"));
        assert!(e(json!({"action": "click", "count": 9})).contains("1..=3"));
        assert!(e(json!({"action": "move"})).contains("needs x and y"));
        assert!(e(json!({"action": "drag", "x": 1, "y": 1})).contains("to_x"));

        // Caps, so one call cannot hang the machine.
        assert!(e(json!({"action": "scroll", "amount": 0})).contains("must not be 0"));
        assert!(e(json!({"action": "scroll", "amount": 10_000})).contains("cap"));
        assert!(e(json!({"action": "type", "text": ""})).contains("must not be empty"));
        let long = "x".repeat(MAX_TYPE_LEN + 1);
        assert!(e(json!({"action": "type", "text": long})).contains("cap"));
        assert!(e(json!({"action": "key", "key": "  "})).contains("needs key"));
    }

    #[test]
    fn scroll_direction_and_axis() {
        let a = CuaAction::from_json(&json!({"action": "scroll", "amount": -3})).unwrap();
        assert_eq!(a, CuaAction::Scroll { amount: -3, horizontal: false, at: None });
        let h = CuaAction::from_json(&json!({"action": "scroll", "clicks": 2, "axis": "Horizontal"}))
            .unwrap();
        assert_eq!(h, CuaAction::Scroll { amount: 2, horizontal: true, at: None });
    }

    #[test]
    fn hotkeys_parse_from_either_spelling() {
        let combined = CuaAction::from_json(&json!({"action": "key", "key": "Ctrl+Shift+S"})).unwrap();
        assert_eq!(
            combined,
            CuaAction::Key { key: "S".into(), modifiers: vec!["ctrl".into(), "shift".into()] }
        );

        let listed = CuaAction::from_json(
            &json!({"action": "key", "key": "Return", "modifiers": ["Meta"]}),
        )
        .unwrap();
        assert_eq!(
            listed,
            CuaAction::Key { key: "Return".into(), modifiers: vec!["meta".into()] }
        );

        // A bare "+" is a key in its own right, not an empty combo.
        let plus = CuaAction::from_json(&json!({"action": "key", "key": "+"})).unwrap();
        assert_eq!(plus, CuaAction::Key { key: "+".into(), modifiers: vec![] });
    }

    #[test]
    fn reads_and_writes_are_distinguished_and_summarised() {
        assert!(!CuaAction::Screenshot.is_write());
        assert!(!CuaAction::ScreenSize.is_write());
        assert!(CuaAction::MouseMove { x: 1, y: 1 }.is_write());
        assert!(CuaAction::TypeText { text: "hi".into() }.is_write());

        // The summary is what the permission dialog shows, so it has to name
        // the actual effect.
        assert_eq!(
            CuaAction::Click { button: Button::Right, count: 2, at: Some((4, 5)) }.summary(),
            "2× Right click at 4,5"
        );
        assert_eq!(
            CuaAction::Key { key: "S".into(), modifiers: vec!["ctrl".into()] }.summary(),
            "press ctrl+S"
        );
        assert_eq!(
            CuaAction::TypeText { text: "héllo".into() }.summary(),
            "type 5 characters"
        );
        assert!(CuaAction::Scroll { amount: -3, horizontal: false, at: None }
            .summary()
            .contains("vertically"));
    }

    #[test]
    fn coordinates_are_clamped_into_the_display() {
        assert_eq!(clamp_to_screen((10, 20), (100, 100)), (10, 20));
        // A model reasoning about a scaled screenshot lands just outside.
        assert_eq!(clamp_to_screen((-5, 200), (100, 100)), (0, 99));
        assert_eq!(clamp_to_screen((100, 100), (100, 100)), (99, 99));
        // No display at all must not panic.
        assert_eq!(clamp_to_screen((5, 5), (0, 0)), (0, 0));
        assert_eq!(clamp_to_screen((5, 5), (-1, -1)), (0, 0));
    }

    #[test]
    fn disabled_by_default_and_the_kill_switch_wins() {
        // Whatever this process's env says, an explicit disarm holds.
        disarm();
        assert!(!is_enabled());

        let refused = execute(&json!({"action": "screenshot"}));
        assert_eq!(refused["status"], "rejected");
        assert!(refused["error"].as_str().unwrap().contains("disabled"));

        // A malformed call is still refused before it is even parsed, so a
        // disabled CUA never reports argument errors.
        let refused = execute(&json!({"action": "nonsense"}));
        assert_eq!(refused["status"], "rejected");

        set_enabled(true);
        assert!(is_enabled());
        // Now parsing happens, and a bad action is an error rather than a refusal.
        assert_eq!(execute(&json!({"action": "nonsense"}))["status"], "error");

        disarm();
        assert!(!is_enabled());
        assert_eq!(execute(&json!({"action": "screenshot"}))["status"], "rejected");
    }
}

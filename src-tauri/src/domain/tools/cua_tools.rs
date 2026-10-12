//! The `computer_use` tool: the agent's door to the screen, mouse and keyboard.
//!
//! The capability itself lives in [`crate::domain::cua`], including the
//! off-by-default gate and the kill switch. This file is only the tool surface:
//! argument handling, the activity line the UI shows, and the screenshot path
//! that the long-stubbed `see_the_screen` tool now actually uses.
//!
//! `classify_tool` marks `computer_use` Dangerous, so every call goes through
//! the same permission dialog as `run_command` unless YOLO mode is on. That is
//! deliberate and should stay: one approved click can approve anything else on
//! the machine.

use anyhow::Result;
use serde_json::{json, Value};

use crate::domain::cua;

use super::registry::{push_activity, AiTools};

impl AiTools {
    /// Perform one Computer Use action.
    ///
    /// Parsing happens before acting so the activity log names the real effect
    /// ("2× Left click at 400,300") rather than echoing raw arguments.
    pub(crate) async fn handle_computer_use(&self, args: Value) -> Result<Value> {
        if !cua::is_enabled() {
            // Mirrors `cua::execute`, but says it without parsing: a disabled
            // capability should not lecture the model about its arguments.
            return Ok(json!({
                "status": "rejected",
                "error": "Computer Use is disabled. Turn it on in the Computer Use panel \
                          (or start with KORTEX_CUA=1). It is off by default because it can \
                          click and type anywhere on this machine."
            }));
        }

        let action = match cua::CuaAction::from_json(&args) {
            Ok(a) => a,
            Err(why) => return Ok(json!({ "status": "error", "error": why })),
        };

        push_activity(
            &self.activity_log,
            "computer-use",
            json!({ "action": action.summary(), "writes": action.is_write() }),
        );

        // Blocking input/capture on a worker thread: enigo and the capture
        // tools are synchronous, and holding the async executor through a
        // screenshot stalls every other tool in flight.
        let result = tokio::task::spawn_blocking(move || cua::perform(&action))
            .await
            .unwrap_or_else(|e| {
                json!({ "status": "error", "error": format!("computer_use panicked: {e}") })
            });

        Ok(result)
    }

    /// `see_the_screen` — kept as its own tool name because models reach for it,
    /// and because it is the one Computer Use action that only reads. It still
    /// goes through the same gate.
    pub(crate) async fn handle_see_the_screen_cua(&self, _args: Value) -> Result<Value> {
        self.handle_computer_use(json!({ "action": "screenshot" }))
            .await
    }
}

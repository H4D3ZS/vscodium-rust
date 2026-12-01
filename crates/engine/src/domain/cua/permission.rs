//! Time- and count-bounded consent for Computer Use.
//!
//! Every Computer Use action is a Dangerous tool, so each one raises the
//! permission dialog. That is right for one click and useless for real work: an
//! agent filling a form does forty actions, and forty dialogs is not consent,
//! it is a reflex to click "allow". The only escape was global YOLO mode, which
//! switches off the gate for `run_command` and `git_push` too — far more
//! dangerous than what the user was trying to permit.
//!
//! So Computer Use gets its own grant: *this many actions, for this long,
//! optionally only inside this rectangle*. It is narrower than YOLO in every
//! dimension, and it expires on its own.
//!
//! Not a port. Upstream's `cua-permission-broker` is mostly a Windows
//! helper-process host and a picture-in-picture session; this IDE drives input
//! directly, so none of that applies. The need does.

use std::sync::Mutex;

use serde_json::{json, Value};

use super::CuaAction;

/// A screen rectangle an agent may act inside.
///
/// The point is to hand over one window rather than the whole desktop: a grant
/// to drive a browser should not also reach the terminal behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Region {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x
            && y >= self.y
            && x < self.x.saturating_add(self.width)
            && y < self.y.saturating_add(self.height)
    }
}

/// Live consent.
#[derive(Clone, Debug, PartialEq)]
pub struct Grant {
    /// Actions still covered. Counts down; a grant that runs out stops covering
    /// rather than renewing.
    pub actions_left: u32,
    /// Unix seconds after which this no longer applies.
    pub expires_at: i64,
    /// `false` covers only the read-only actions — screenshot, screen size,
    /// cursor position. Useful on its own: a lot of agent work is looking.
    pub allow_writes: bool,
    /// Confine pointer actions to this rectangle.
    pub region: Option<Region>,
}

/// What the gate decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Covered by a live grant — no dialog.
    Allow,
    /// No grant covers this; ask the user, as before.
    Ask,
    /// A grant exists but explicitly forbids this. Refused without a dialog, so
    /// a grant narrowed to one window cannot be widened by the agent simply
    /// asking again and the user clicking through.
    Deny(String),
}

static GRANT: Mutex<Option<Grant>> = Mutex::new(None);

/// Upper bounds on what a single grant can cover.
///
/// Consent given once should not last all day: both are small enough that a
/// forgotten grant lapses on its own.
pub const MAX_ACTIONS: u32 = 500;
pub const MAX_SECONDS: i64 = 30 * 60;

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Grant consent. Both bounds are clamped, so a UI bug cannot mint an
/// unlimited grant.
pub fn grant(actions: u32, seconds: i64, allow_writes: bool, region: Option<Region>) -> Grant {
    let g = Grant {
        actions_left: actions.clamp(1, MAX_ACTIONS),
        expires_at: now_secs() + seconds.clamp(1, MAX_SECONDS),
        allow_writes,
        region,
    };
    if let Ok(mut slot) = GRANT.lock() {
        *slot = Some(g.clone());
    }
    g
}

/// Withdraw consent immediately.
pub fn revoke() {
    if let Ok(mut slot) = GRANT.lock() {
        *slot = None;
    }
}

/// The live grant, or `None`. Clears an expired one on the way past so the UI
/// never shows a grant that no longer applies.
pub fn current() -> Option<Grant> {
    let mut slot = GRANT.lock().ok()?;
    match slot.as_ref() {
        Some(g) if g.expires_at > now_secs() && g.actions_left > 0 => Some(g.clone()),
        Some(_) => {
            *slot = None;
            None
        }
        None => None,
    }
}

/// Coordinates an action would touch, for the region check.
fn touched_points(action: &CuaAction) -> Vec<(i32, i32)> {
    match action {
        CuaAction::MouseMove { x, y } => vec![(*x, *y)],
        CuaAction::Click { at, .. } | CuaAction::Scroll { at, .. } => at.map_or(vec![], |p| vec![p]),
        CuaAction::Drag { from, to, .. } => {
            // Both ends: a drag starting inside the region and ending outside
            // is still a drag out of the region.
            let mut v = vec![*to];
            if let Some(f) = from {
                v.push(*f);
            }
            v
        }
        _ => vec![],
    }
}

/// Decide whether `action` needs the dialog.
///
/// Does **not** consume the grant — call [`consume`] once the action has
/// actually been approved and is about to run, so a denied or failed action
/// does not burn the user's budget.
pub fn decide(action: &CuaAction) -> Decision {
    let Some(g) = current() else {
        return Decision::Ask;
    };

    if action.is_write() && !g.allow_writes {
        // A look-only grant is a common, useful choice; widening it has to go
        // through the user, not through the agent retrying.
        return Decision::Deny(
            "the active Computer Use grant is read-only (screenshots and cursor position only)"
                .to_string(),
        );
    }

    if let Some(region) = g.region {
        for (x, y) in touched_points(action) {
            if !region.contains(x, y) {
                return Decision::Deny(format!(
                    "{x},{y} is outside the granted region ({},{} {}×{})",
                    region.x, region.y, region.width, region.height
                ));
            }
        }
        // Typing and key presses go wherever focus is, which the region cannot
        // constrain — so a region grant does not cover them.
        if matches!(action, CuaAction::TypeText { .. } | CuaAction::Key { .. }) {
            return Decision::Deny(
                "a region-limited grant does not cover typing: keystrokes go to whatever has \
                 focus, which the region cannot constrain"
                    .to_string(),
            );
        }
    }

    Decision::Allow
}

/// Spend one action from the grant. Returns what is left.
pub fn consume() -> Option<u32> {
    let mut slot = GRANT.lock().ok()?;
    let g = slot.as_mut()?;
    g.actions_left = g.actions_left.saturating_sub(1);
    let left = g.actions_left;
    if left == 0 {
        // Spent grants disappear rather than lingering at zero, so `current()`
        // and the panel agree.
        *slot = None;
    }
    Some(left)
}

/// The grant as the UI shows it.
pub fn status() -> Value {
    match current() {
        Some(g) => json!({
            "active": true,
            "actions_left": g.actions_left,
            "seconds_left": (g.expires_at - now_secs()).max(0),
            "allow_writes": g.allow_writes,
            "region": g.region.map(|r| json!({
                "x": r.x, "y": r.y, "width": r.width, "height": r.height
            })),
        }),
        None => json!({ "active": false }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::cua::Button;

    /// The grant is process-global on purpose — the UI thread grants it and the
    /// agent's tool thread consumes it — so these tests, which `cargo test`
    /// runs in parallel, have to take turns with it.
    static SERIAL: Mutex<()> = Mutex::new(());

    /// Exclusive access plus a clean slate.
    fn guard() -> std::sync::MutexGuard<'static, ()> {
        let g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        revoke();
        g
    }

    fn click_at(x: i32, y: i32) -> CuaAction {
        CuaAction::Click {
            button: Button::Left,
            count: 1,
            at: Some((x, y)),
        }
    }

    #[test]
    fn with_no_grant_everything_still_asks() {
        let _serial = guard();
        assert_eq!(decide(&CuaAction::Screenshot), Decision::Ask);
        assert_eq!(decide(&click_at(1, 1)), Decision::Ask);
        assert_eq!(status()["active"], false);
    }

    #[test]
    fn a_grant_covers_actions_until_it_runs_out() {
        let _serial = guard();
        grant(3, 60, true, None);
        for _ in 0..3 {
            assert_eq!(decide(&click_at(5, 5)), Decision::Allow);
            consume();
        }
        // Spent: back to asking, not silently allowing.
        assert_eq!(decide(&click_at(5, 5)), Decision::Ask);
        assert!(current().is_none());
        revoke();
    }

    #[test]
    fn a_read_only_grant_refuses_writes_without_a_dialog() {
        let _serial = guard();
        grant(10, 60, false, None);
        assert_eq!(decide(&CuaAction::Screenshot), Decision::Allow);
        assert_eq!(decide(&CuaAction::ScreenSize), Decision::Allow);
        assert_eq!(decide(&CuaAction::CursorPosition), Decision::Allow);

        // Refused rather than asked: an agent must not be able to widen a
        // look-only grant by retrying until the user clicks allow.
        match decide(&click_at(1, 1)) {
            Decision::Deny(why) => assert!(why.contains("read-only"), "{why}"),
            other => panic!("expected Deny, got {other:?}"),
        }
        match decide(&CuaAction::TypeText { text: "x".into() }) {
            Decision::Deny(_) => {}
            other => panic!("expected Deny, got {other:?}"),
        }
        revoke();
    }

    #[test]
    fn a_region_grant_confines_the_pointer() {
        let _serial = guard();
        let region = Region { x: 100, y: 100, width: 200, height: 200 };
        grant(50, 60, true, Some(region));

        assert_eq!(decide(&click_at(150, 150)), Decision::Allow);
        // Edges: the far edge is exclusive, like a pixel rectangle.
        assert_eq!(decide(&click_at(100, 100)), Decision::Allow);
        assert!(matches!(decide(&click_at(300, 150)), Decision::Deny(_)));
        assert!(matches!(decide(&click_at(99, 150)), Decision::Deny(_)));

        // A drag out of the region is still a drag out of the region.
        let out = CuaAction::Drag {
            button: Button::Left,
            from: Some((150, 150)),
            to: (900, 900),
        };
        assert!(matches!(decide(&out), Decision::Deny(_)));

        // Reads are unaffected — they touch no coordinate.
        assert_eq!(decide(&CuaAction::Screenshot), Decision::Allow);
        revoke();
    }

    #[test]
    fn a_region_grant_does_not_cover_typing() {
        // Keystrokes go to whatever holds focus, which a rectangle cannot
        // constrain — so "only this window" cannot honestly include typing.
        let _serial = guard();
        grant(50, 60, true, Some(Region { x: 0, y: 0, width: 10, height: 10 }));
        match decide(&CuaAction::TypeText { text: "rm -rf /".into() }) {
            Decision::Deny(why) => assert!(why.contains("focus"), "{why}"),
            other => panic!("expected Deny, got {other:?}"),
        }
        match decide(&CuaAction::Key { key: "Return".into(), modifiers: vec![] }) {
            Decision::Deny(_) => {}
            other => panic!("expected Deny, got {other:?}"),
        }
        revoke();
    }

    #[test]
    fn an_expired_grant_stops_covering_and_clears_itself() {
        let _serial = guard();
        // Grant one second, then move past it by hand rather than sleeping.
        grant(10, 1, true, None);
        {
            let mut slot = GRANT.lock().unwrap();
            slot.as_mut().unwrap().expires_at = now_secs() - 1;
        }
        assert_eq!(decide(&click_at(1, 1)), Decision::Ask);
        assert!(current().is_none(), "expired grant was cleared");
        assert_eq!(status()["active"], false);
        revoke();
    }

    #[test]
    fn bounds_are_clamped_so_a_ui_bug_cannot_mint_an_unlimited_grant() {
        let _serial = guard();
        let g = grant(u32::MAX, i64::MAX, true, None);
        assert_eq!(g.actions_left, MAX_ACTIONS);
        assert!(g.expires_at <= now_secs() + MAX_SECONDS);

        // Zero is not "unlimited" either; it is one.
        let g = grant(0, 0, true, None);
        assert_eq!(g.actions_left, 1);
        assert!(g.expires_at > now_secs() - 1);
        revoke();
    }

    #[test]
    fn revoking_is_immediate() {
        let _serial = guard();
        grant(100, 600, true, None);
        assert_eq!(decide(&click_at(1, 1)), Decision::Allow);
        revoke();
        assert_eq!(decide(&click_at(1, 1)), Decision::Ask);
    }

    #[test]
    fn status_reports_what_the_panel_needs() {
        let _serial = guard();
        grant(7, 120, false, Some(Region { x: 1, y: 2, width: 3, height: 4 }));
        let s = status();
        assert_eq!(s["active"], true);
        assert_eq!(s["actions_left"], 7);
        assert_eq!(s["allow_writes"], false);
        assert_eq!(s["region"]["width"], 3);
        assert!(s["seconds_left"].as_i64().unwrap() > 0);
        revoke();
    }
}

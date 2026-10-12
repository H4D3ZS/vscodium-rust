//! Local usage tally — the honest port of upstream's account/usage panel.
//!
//! Upstream shows a coding-plan quota. This IDE has no quota (inference runs on
//! the user's own hardware — that is the product's premise), so there is nothing
//! to count *against*. What is still worth knowing is what the machine actually
//! did: turns, tokens produced, tool calls, time spent, per model.
//!
//! Everything here comes from events the engine already emits, so nothing new is
//! plumbed through the engine: `inference-progress` with `status: "complete"`
//! carries `total_tokens` and `elapsed_secs`, and `ai-tool-call` fires once per
//! call. Input tokens are deliberately absent — the engine only reports
//! `n_prompt_tokens` on the context-overflow error path, so a prompt-token
//! column would read 0 for every healthy turn, which is worse than no column.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Where the tally lives: next to the chat history, so one session dir holds
/// everything a user might want to clear.
pub fn usage_path(session_dir: Option<&Path>) -> PathBuf {
    let dir = session_dir
        .map(|d| d.to_path_buf())
        .or_else(|| dirs::home_dir().map(|h| h.join(".vscodium-rust")))
        .unwrap_or_else(|| PathBuf::from("."));
    dir.join("usage.json")
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelUsage {
    pub turns: u64,
    pub tokens_out: u64,
    pub tool_calls: u64,
    pub wall_secs: u64,
}

impl ModelUsage {
    fn merge(&mut self, other: &ModelUsage) {
        self.turns += other.turns;
        self.tokens_out += other.tokens_out;
        self.tool_calls += other.tool_calls;
        self.wall_secs += other.wall_secs;
    }

    /// Output tokens per second across every recorded turn.
    pub fn tokens_per_sec(&self) -> f64 {
        if self.wall_secs == 0 {
            0.0
        } else {
            self.tokens_out as f64 / self.wall_secs as f64
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UsageStats {
    pub per_model: BTreeMap<String, ModelUsage>,
    /// Unix seconds of the first recorded turn, so the UI can say "since …"
    /// instead of implying the numbers are all-time.
    #[serde(default)]
    pub since: i64,
}

/// A model id that is empty or unknown still has to land somewhere, or the turn
/// silently vanishes from the tally.
const UNKNOWN_MODEL: &str = "(unknown model)";

fn key(model: &str) -> String {
    let trimmed = model.trim();
    if trimmed.is_empty() {
        UNKNOWN_MODEL.to_string()
    } else {
        trimmed.to_string()
    }
}

impl UsageStats {
    /// One completed inference turn.
    pub fn record_turn(&mut self, model: &str, tokens_out: u64, wall_secs: u64) {
        self.stamp();
        let e = self.per_model.entry(key(model)).or_default();
        e.turns += 1;
        e.tokens_out += tokens_out;
        e.wall_secs += wall_secs;
    }

    /// One tool call. Separate from `record_turn` because a turn fires many.
    pub fn record_tool_call(&mut self, model: &str) {
        self.stamp();
        self.per_model.entry(key(model)).or_default().tool_calls += 1;
    }

    fn stamp(&mut self) {
        if self.since == 0 {
            self.since = super::chat_store::now_secs();
        }
    }

    /// Every model summed.
    pub fn total(&self) -> ModelUsage {
        let mut t = ModelUsage::default();
        for u in self.per_model.values() {
            t.merge(u);
        }
        t
    }

    /// Models by token volume, busiest first — the order a reader wants.
    pub fn by_volume(&self) -> Vec<(&str, &ModelUsage)> {
        let mut rows: Vec<(&str, &ModelUsage)> =
            self.per_model.iter().map(|(k, v)| (k.as_str(), v)).collect();
        rows.sort_by(|a, b| {
            b.1.tokens_out
                .cmp(&a.1.tokens_out)
                .then_with(|| a.0.cmp(b.0))
        });
        rows
    }

    pub fn is_empty(&self) -> bool {
        self.per_model.is_empty()
    }

    pub fn clear(&mut self) {
        self.per_model.clear();
        self.since = 0;
    }
}

/// A corrupt or missing file loads as an empty tally — usage stats are never
/// worth failing a launch over.
pub fn load(path: &Path) -> UsageStats {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Atomic write, same tmp+rename as the chat history: a kill mid-write must not
/// leave a truncated file that then loads as empty.
pub fn save(path: &Path, stats: &UsageStats) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(json) = serde_json::to_string(stats) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// 1_234_567 → "1.2M". Counts in this panel are read at a glance, not audited.
pub fn human_count(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.1}k", n as f64 / 1_000.0),
        1_000_000..=999_999_999 => format!("{:.1}M", n as f64 / 1_000_000.0),
        _ => format!("{:.1}B", n as f64 / 1_000_000_000.0),
    }
}

/// 3_725 → "1h 2m". Seconds are dropped past a minute; nobody reads them.
pub fn human_dur(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m")
    } else {
        format!("{s}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tallies_turns_and_tool_calls_per_model() {
        let mut s = UsageStats::default();
        s.record_turn("qwen", 100, 10);
        s.record_turn("qwen", 50, 5);
        s.record_tool_call("qwen");
        s.record_tool_call("qwen");
        s.record_turn("tartarus", 20, 1);

        let q = &s.per_model["qwen"];
        assert_eq!((q.turns, q.tokens_out, q.tool_calls, q.wall_secs), (2, 150, 2, 15));
        assert_eq!(q.tokens_per_sec(), 10.0);

        let t = s.total();
        assert_eq!((t.turns, t.tokens_out, t.tool_calls, t.wall_secs), (3, 170, 2, 16));

        // Busiest model first, regardless of insertion or alphabetical order.
        assert_eq!(s.by_volume().first().unwrap().0, "qwen");

        // A zero-duration turn must not divide by zero.
        let mut z = UsageStats::default();
        z.record_turn("m", 5, 0);
        assert_eq!(z.per_model["m"].tokens_per_sec(), 0.0);
    }

    #[test]
    fn empty_model_id_still_lands_somewhere() {
        let mut s = UsageStats::default();
        s.record_turn("   ", 10, 1);
        assert_eq!(s.per_model[UNKNOWN_MODEL].turns, 1);
        assert_eq!(s.per_model.len(), 1);
    }

    #[test]
    fn since_is_stamped_once_on_the_first_record() {
        let mut s = UsageStats::default();
        assert_eq!(s.since, 0);
        s.record_turn("m", 1, 1);
        let first = s.since;
        assert!(first > 0);
        s.record_turn("m", 1, 1);
        assert_eq!(s.since, first, "later turns must not move the start");
        s.clear();
        assert_eq!(s.since, 0);
        assert!(s.is_empty());
    }

    #[test]
    fn round_trips_and_survives_a_corrupt_file() {
        let dir = std::env::temp_dir().join(format!("usage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("usage.json");

        let mut s = UsageStats::default();
        s.record_turn("qwen", 7, 3);
        s.record_tool_call("qwen");
        save(&path, &s);
        let back = load(&path);
        assert_eq!(back.per_model["qwen"], s.per_model["qwen"]);
        assert_eq!(back.since, s.since);

        std::fs::write(&path, "{not json").unwrap();
        assert!(load(&path).is_empty());

        // A path that was never written loads empty rather than panicking.
        assert!(load(&dir.join("absent.json")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn formats_counts_and_durations_for_glancing_at() {
        assert_eq!(human_count(0), "0");
        assert_eq!(human_count(999), "999");
        assert_eq!(human_count(1_500), "1.5k");
        assert_eq!(human_count(1_234_567), "1.2M");
        assert_eq!(human_count(2_000_000_000), "2.0B");

        assert_eq!(human_dur(0), "0s");
        assert_eq!(human_dur(45), "45s");
        assert_eq!(human_dur(90), "1m");
        assert_eq!(human_dur(3_725), "1h 2m");
    }
}

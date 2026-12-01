//! Parses the engine's `autonomous_loop` chunk stream (plain text interleaved
//! with `[TOOL_START:{..}]`, `[TOOL_END:{..}]`, `[METRICS:..]` markers and
//! `<think>` tags) into [`AcpEvent`]s.

use super::events::{AcpEvent, ToolInfo};
use serde_json::Value;

#[derive(Default)]
pub struct ChunkParser {
    in_thinking: bool,
    next_tool: u64,
    /// (id, name) of tool calls that have started but not ended.
    open: Vec<(String, String)>,
}

fn marker_json<'a>(chunk: &'a str, marker: &str) -> Option<Value> {
    let start = chunk.find(marker)? + marker.len();
    let end = chunk[start..].find(']')? + start;
    serde_json::from_str(&chunk[start..end]).ok()
}

impl ChunkParser {
    pub fn feed(&mut self, chunk: &str) -> Vec<AcpEvent> {
        if chunk.is_empty() || chunk.contains("[METRICS:") || chunk.contains("[STREAM_STATS:") {
            return Vec::new();
        }
        if chunk.contains("[TOOL_START:") {
            return self.tool_start(marker_json(chunk, "[TOOL_START:"));
        }
        if chunk.contains("[TOOL_END:") {
            return self.tool_end(marker_json(chunk, "[TOOL_END:"));
        }
        self.text(chunk)
    }

    fn tool_start(&mut self, v: Option<Value>) -> Vec<AcpEvent> {
        let Some(name) = v.as_ref().and_then(|v| v["name"].as_str()).filter(|n| !n.is_empty()) else {
            return Vec::new();
        };
        self.next_tool += 1;
        let id = format!("tool-{}", self.next_tool);
        self.open.push((id.clone(), name.to_string()));
        let args = v.as_ref().and_then(|v| v["args"].as_str()).unwrap_or_default();
        let title = if args.is_empty() { name.to_string() } else { format!("{name} {}", truncate(args, 120)) };
        vec![AcpEvent::Tool(ToolInfo { id, title, status: "in_progress".into(), output: None })]
    }

    fn tool_end(&mut self, v: Option<Value>) -> Vec<AcpEvent> {
        let name = v.as_ref().and_then(|v| v["name"].as_str()).unwrap_or_default();
        let Some(pos) = self.open.iter().rposition(|(_, n)| n == name) else {
            return Vec::new();
        };
        let (id, name) = self.open.remove(pos);
        vec![AcpEvent::Tool(ToolInfo { id, title: name, status: "completed".into(), output: None })]
    }

    /// Splits text on `<think>` / `</think>` into Thought and Text events.
    fn text(&mut self, mut rest: &str) -> Vec<AcpEvent> {
        let mut out = Vec::new();
        while !rest.is_empty() {
            let tag = if self.in_thinking { "</think>" } else { "<think>" };
            let (part, next) = match rest.find(tag) {
                Some(i) => (&rest[..i], Some(&rest[i + tag.len()..])),
                None => (rest, None),
            };
            if !part.is_empty() {
                let text = part.to_string();
                out.push(if self.in_thinking { AcpEvent::Thought(text) } else { AcpEvent::Text(text) });
            }
            match next {
                Some(n) => {
                    self.in_thinking = !self.in_thinking;
                    rest = n;
                }
                None => break,
            }
        }
        out
    }
}

fn truncate(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}...", &s[..i]),
        None => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_thoughts_and_text() {
        let mut p = ChunkParser::default();
        let ev = p.feed("<think>hmm</think>answer");
        assert_eq!(ev, vec![AcpEvent::Thought("hmm".into()), AcpEvent::Text("answer".into())]);
        assert_eq!(p.feed("<think>still"), vec![AcpEvent::Thought("still".into())]);
        assert_eq!(p.feed("more"), vec![AcpEvent::Thought("more".into())]);
    }

    #[test]
    fn tool_markers_pair_up_and_metrics_are_dropped() {
        let mut p = ChunkParser::default();
        let start = p.feed(r#"[TOOL_START:{"name":"read_file","args":"{\"path\":\"a\"}"}]"#);
        let AcpEvent::Tool(t) = &start[0] else { panic!("expected tool") };
        assert_eq!(t.status, "in_progress");
        let end = p.feed(r#"[TOOL_END:{"name":"read_file"}]"#);
        let AcpEvent::Tool(e) = &end[0] else { panic!("expected tool") };
        assert_eq!((e.id.as_str(), e.status.as_str()), (t.id.as_str(), "completed"));
        assert!(p.feed(r#"[METRICS:{"predicted_n":3}]"#).is_empty());
    }
}

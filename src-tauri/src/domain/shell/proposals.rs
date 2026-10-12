//! Edit proposals as the engine hands them over, and their line delta.
//!
//! Moved out of `panels/proposals.rs`; the panel keeps only its rendering. See
//! the parent module for why.

/// One queued edit, normalised out of the engine's JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditProposal {
    pub path: String,
    pub description: String,
    pub old_content: String,
    pub new_content: String,
}

impl EditProposal {
    /// Read a proposal out of the engine queue.
    ///
    /// Two producers write this queue with different spellings
    /// (`old_content` from the tool path, `oldContent` from the Claude-Code
    /// path), so both are accepted — keying on one silently dropped half of
    /// the proposals.
    pub fn from_json(v: &serde_json::Value) -> Option<Self> {
        let pick = |a: &str, b: &str| {
            v.get(a)
                .or_else(|| v.get(b))
                .and_then(|x| x.as_str())
                .unwrap_or_default()
                .to_string()
        };
        let path = v
            .get("path")
            .or_else(|| v.get("file"))
            .and_then(|x| x.as_str())
            .unwrap_or_default()
            .to_string();
        if path.is_empty() {
            return None;
        }
        Some(Self {
            path,
            description: pick("description", "desc"),
            old_content: pick("old_content", "oldContent"),
            new_content: pick("new_content", "newContent"),
        })
    }

    /// `(added, removed)` line counts, for the summary on the card.
    pub fn line_delta(&self) -> (usize, usize) {
        let old: Vec<&str> = self.old_content.lines().collect();
        let new: Vec<&str> = self.new_content.lines().collect();
        // A line-multiset comparison: cheap, and it does not pretend to be a
        // real diff — the diff viewer is one click away for that.
        let mut removed = 0usize;
        let mut remaining: Vec<&str> = new.clone();
        for line in &old {
            if let Some(pos) = remaining.iter().position(|l| l == line) {
                remaining.remove(pos);
            } else {
                removed += 1;
            }
        }
        (remaining.len(), removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_both_key_spellings_from_the_engine() {
        let snake = json!({
            "path": "src/a.rs",
            "old_content": "a\n",
            "new_content": "b\n",
            "description": "rename"
        });
        let camel = json!({
            "path": "src/a.rs",
            "oldContent": "a\n",
            "newContent": "b\n"
        });
        let a = EditProposal::from_json(&snake).unwrap();
        assert_eq!(a.old_content, "a\n");
        assert_eq!(a.new_content, "b\n");
        assert_eq!(a.description, "rename");

        let b = EditProposal::from_json(&camel).unwrap();
        assert_eq!(b.old_content, "a\n");
        assert_eq!(b.new_content, "b\n");

        // Without a path there is nothing to apply to.
        assert!(EditProposal::from_json(&json!({ "new_content": "x" })).is_none());
    }

    #[test]
    fn line_delta_counts_additions_and_removals() {
        let p = EditProposal {
            path: "f".into(),
            description: String::new(),
            old_content: "keep\ndrop\nkeep2\n".into(),
            new_content: "keep\nkeep2\nadd1\nadd2\n".into(),
        };
        assert_eq!(p.line_delta(), (2, 1));

        // A pure addition reports no removals.
        let add_only = EditProposal {
            path: "f".into(),
            description: String::new(),
            old_content: "a\n".into(),
            new_content: "a\nb\n".into(),
        };
        assert_eq!(add_only.line_delta(), (1, 0));

        // A new file is all additions.
        let created = EditProposal {
            path: "f".into(),
            description: String::new(),
            old_content: String::new(),
            new_content: "x\ny\n".into(),
        };
        assert_eq!(created.line_delta(), (2, 0));
    }
}

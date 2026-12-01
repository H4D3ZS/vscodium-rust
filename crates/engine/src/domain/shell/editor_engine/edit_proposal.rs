//! A model-proposed replacement of a range (Cmd-K), held until accepted or
//! rejected. Pure data + helpers so the stale-check and the edit it produces
//! are testable without a window.

use super::diff::DiffModel;
use super::lsp::{LspPosition, LspRange, LspTextEdit};

/// Text between two `(row, col)` positions (end exclusive, columns in chars).
/// Positions past the end of a line or of the file are clamped.
pub fn text_in_range(lines: &[String], start: (usize, usize), end: (usize, usize)) -> String {
    if lines.is_empty() || start >= end {
        return String::new();
    }
    let last = lines.len() - 1;
    let (sr, er) = (start.0.min(last), end.0.min(last));
    let mut out = String::new();
    for row in sr..=er {
        let chars: Vec<char> = lines[row].chars().collect();
        let from = if row == sr {
            start.1.min(chars.len())
        } else {
            0
        };
        let to = if row == er {
            end.1.min(chars.len())
        } else {
            chars.len()
        };
        if from < to {
            out.extend(&chars[from..to]);
        }
        if row != er {
            out.push('\n');
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditProposal {
    pub start: (usize, usize),
    pub end: (usize, usize),
    /// Exact text of the range when the request was made.
    pub original: String,
    pub proposed: String,
}

impl EditProposal {
    /// True when the range no longer holds what the model was shown (the user
    /// kept typing). Applying then would clobber their edit, so it is refused.
    pub fn is_stale(&self, lines: &[String]) -> bool {
        text_in_range(lines, self.start, self.end) != self.original
    }

    pub fn is_noop(&self) -> bool {
        self.original == self.proposed
    }

    pub fn to_text_edit(&self) -> LspTextEdit {
        LspTextEdit {
            range: LspRange {
                start: LspPosition {
                    line: self.start.0,
                    character: self.start.1,
                },
                end: LspPosition {
                    line: self.end.0,
                    character: self.end.1,
                },
            },
            new_text: self.proposed.clone(),
        }
    }

    /// Line diff for the accept/reject preview.
    pub fn diff(&self, file_path: &str) -> DiffModel {
        DiffModel::new(
            "Current".into(),
            &self.original,
            "Proposed".into(),
            &self.proposed,
            file_path.into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::shell::editor_engine::model::MonacoModel;

    fn lines(s: &str) -> Vec<String> {
        s.split('\n').map(str::to_string).collect()
    }

    #[test]
    fn range_text_spans_lines_and_clamps() {
        let l = lines("alpha\nbeta\ngamma");
        assert_eq!(text_in_range(&l, (0, 2), (1, 2)), "pha\nbe");
        assert_eq!(text_in_range(&l, (1, 0), (1, 99)), "beta");
        assert_eq!(text_in_range(&l, (2, 0), (40, 40)), "gamma");
        assert_eq!(text_in_range(&l, (1, 3), (1, 3)), "");
        assert_eq!(text_in_range(&[], (0, 0), (1, 1)), "");
    }

    #[test]
    fn range_text_counts_chars_not_bytes() {
        assert_eq!(text_in_range(&lines("héllo"), (0, 1), (0, 3)), "él");
    }

    #[test]
    fn typing_inside_the_range_makes_the_proposal_stale() {
        let p = EditProposal {
            start: (0, 0),
            end: (0, 5),
            original: "hello".into(),
            proposed: "HELLO".into(),
        };
        assert!(!p.is_stale(&lines("hello world")));
        assert!(p.is_stale(&lines("hexllo world")));
        // Typing after the range leaves it intact.
        assert!(!p.is_stale(&lines("hellox world")));
    }

    #[test]
    fn accepted_proposal_replaces_exactly_its_range_and_undoes() {
        let mut m = MonacoModel::new("fn a() {\n    old();\n}\n".into(), "rust".into());
        let l: Vec<String> = m.buffer.lines().to_vec();
        let p = EditProposal {
            start: (1, 4),
            end: (1, 10),
            original: text_in_range(&l, (1, 4), (1, 10)),
            proposed: "new_call();".into(),
        };
        assert_eq!(p.original, "old();");
        assert!(!p.is_stale(&l));
        m.apply_text_edits(&[p.to_text_edit()]);
        assert_eq!(m.buffer.text(), "fn a() {\n    new_call();\n}\n");
        assert!(m.undo());
        assert_eq!(m.buffer.text(), "fn a() {\n    old();\n}\n");
    }

    #[test]
    fn diff_counts_changed_lines() {
        let p = EditProposal {
            start: (0, 0),
            end: (2, 0),
            original: "a\nb\nc".into(),
            proposed: "a\nB\nc\nd".into(),
        };
        let d = p.diff("x.rs");
        assert_eq!((d.additions, d.deletions), (2, 1));
    }
}

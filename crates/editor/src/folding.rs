// Pure Rust Code Folding Engine for Monaco Editor Engine.
// Computes folding regions via brace matching and indentation levels,
// allowing collapsible code sections in the gutter.

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldingRange {
    pub start_row: usize,
    pub end_row: usize,
    pub is_collapsed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct FoldingModel {
    pub ranges: Vec<FoldingRange>,
}

impl FoldingModel {
    pub fn new() -> Self {
        Self { ranges: Vec::new() }
    }

    pub fn compute_from_lines(&mut self, lines: &[String]) {
        // Index the old state once instead of searching all ranges at every
        // closing brace. Most documents have no collapsed ranges.
        let mut previous = HashMap::new();
        if self.ranges.iter().any(|range| range.is_collapsed) {
            previous.reserve(self.ranges.len());
            for range in &self.ranges {
                previous
                    .entry((range.start_row, range.end_row))
                    .or_insert(range.is_collapsed);
            }
        }
        let mut new_ranges = Vec::new();
        let mut brace_stack: Vec<usize> = Vec::new();

        for (row, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") || trimmed.is_empty() {
                continue;
            }

            for c in line.chars() {
                if c == '{' {
                    brace_stack.push(row);
                } else if c == '}' {
                    if let Some(start) = brace_stack.pop() {
                        if row > start {
                            new_ranges.push(FoldingRange {
                                start_row: start,
                                end_row: row,
                                is_collapsed: previous.get(&(start, row)).copied().unwrap_or(false),
                            });
                        }
                    }
                }
            }
        }

        new_ranges.sort_by_key(|r| r.start_row);
        self.ranges = new_ranges;
    }

    pub fn toggle_fold(&mut self, row: usize) -> bool {
        if let Some(range) = self.ranges.iter_mut().find(|r| r.start_row == row) {
            range.is_collapsed = !range.is_collapsed;
            true
        } else {
            false
        }
    }

    pub fn is_line_hidden(&self, row: usize) -> bool {
        for range in &self.ranges {
            if range.is_collapsed && row > range.start_row && row <= range.end_row {
                return true;
            }
        }
        false
    }

    pub fn range_at(&self, row: usize) -> Option<&FoldingRange> {
        self.ranges.iter().find(|r| r.start_row == row)
    }
}

#[cfg(test)]
mod tests {
    use super::FoldingModel;

    #[test]
    fn rebuild_preserves_collapsed_ranges_at_the_same_coordinates() {
        let mut lines: Vec<String> = (0..3)
            .flat_map(|_| ["{", "  body", "}"].map(str::to_owned))
            .collect();
        let mut folds = FoldingModel::new();
        folds.compute_from_lines(&lines);
        assert!(folds.toggle_fold(0));
        assert!(folds.toggle_fold(6));
        lines.insert(7, "  more".into());
        folds.compute_from_lines(&lines);
        assert!(folds.range_at(0).unwrap().is_collapsed);
        assert!(!folds.range_at(3).unwrap().is_collapsed);
        assert_eq!(folds.range_at(6).unwrap().end_row, 9);
        assert!(!folds.range_at(6).unwrap().is_collapsed);
    }

    #[test]
    fn test_folding_computation() {
        let lines = vec![
            "fn main() {".to_string(),
            "    let x = 10;".to_string(),
            "    println!(\"{x}\");".to_string(),
            "}".to_string(),
        ];

        let mut fm = FoldingModel::new();
        fm.compute_from_lines(&lines);
        assert_eq!(fm.ranges.len(), 1);
        assert_eq!(fm.ranges[0].start_row, 0);
        assert_eq!(fm.ranges[0].end_row, 3);
        assert!(!fm.ranges[0].is_collapsed);

        assert!(!fm.is_line_hidden(1));
        fm.toggle_fold(0);
        assert!(fm.is_line_hidden(1));
        assert!(fm.is_line_hidden(2));
        assert!(fm.is_line_hidden(3));
    }
}

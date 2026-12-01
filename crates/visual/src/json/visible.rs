//! Rows of the expanded tree, for a virtualised list.

use super::tree::{NodeId, Tree};
use std::collections::HashSet;

/// Cap on rows produced for the virtualised tree.
pub const MAX_VISIBLE_ROWS: usize = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VisibleRow {
    pub id: NodeId,
    pub depth: u16,
}

/// Rows of the expanded tree in document order (iterative; capped at
/// [`MAX_VISIBLE_ROWS`], the bool is `true` when rows were dropped).
pub fn flatten_visible(tree: &Tree, expanded: &HashSet<NodeId>) -> (Vec<VisibleRow>, bool) {
    let mut rows = Vec::new();
    if tree.is_empty() {
        return (rows, false);
    }
    let mut stack = vec![(0u32, 0u16)];
    while let Some((id, depth)) = stack.pop() {
        if rows.len() >= MAX_VISIBLE_ROWS {
            return (rows, true);
        }
        rows.push(VisibleRow { id, depth });
        if tree.kind(id).is_container() && expanded.contains(&id) {
            let kids: Vec<_> = tree.children(id).collect();
            stack.extend(kids.into_iter().rev().map(|c| (c, depth.saturating_add(1))));
        }
    }
    (rows, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{"a":[1,{"b":"x y","c d":null}],"e":{"f":true,"g":1.5},"":""}"#;

    #[test]
    fn huge_array_parses_and_flatten_caps() {
        let n = 300_000;
        let src = format!("[{}]", vec!["1"; n].join(","));
        let t = Tree::parse(&src).unwrap();
        assert_eq!(t.len(), n + 1);
        let (rows, truncated) = flatten_visible(&t, &HashSet::from([0]));
        assert_eq!(rows.len(), MAX_VISIBLE_ROWS);
        assert!(truncated);
    }

    #[test]
    fn flatten_follows_expansion_and_to_json_round_trips() {
        let t = Tree::parse(DOC).unwrap();
        assert_eq!(flatten_visible(&t, &HashSet::new()).0.len(), 1);
        let ex = t.default_expanded(10, 100);
        let (rows, trunc) = flatten_visible(&t, &ex);
        assert_eq!((rows.len(), trunc), (t.len(), false));
        assert_eq!(rows[1].depth, 1);
        let v: serde_json::Value = serde_json::from_str(&t.to_json(0, 1 << 20)).unwrap();
        assert_eq!(v, serde_json::from_str::<serde_json::Value>(DOC).unwrap());
        assert!(t.to_json(0, 10).ends_with('…'));
    }
}

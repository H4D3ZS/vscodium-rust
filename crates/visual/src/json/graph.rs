//! Node-graph model: every expanded container becomes a box listing its
//! primitive members; nested containers become child boxes joined by edges.

use super::tree::{NodeId, Tree};
use std::collections::{HashSet, VecDeque};

pub const MAX_GRAPH_NODES: usize = 2000;
const MAX_ROWS: usize = 24;
const CHAR_W: f32 = 7.2;
pub const ROW_H: f32 = 18.0;
pub const HEADER_H: f32 = 26.0;
const PAD: f32 = 12.0;

#[derive(Debug, Clone)]
pub struct Row {
    pub key: String,
    pub value: String,
    /// Tree node this row stands for (containers are clickable to expand).
    pub target: NodeId,
    pub is_container: bool,
    /// Container member that has no box (collapsed or beyond the node cap).
    pub collapsed: bool,
}

#[derive(Debug, Clone)]
pub struct GraphNode {
    pub tree_id: NodeId,
    pub title: String,
    pub rows: Vec<Row>,
    /// Members not listed (row cap).
    pub more_rows: usize,
    pub parent: Option<usize>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct GraphEdge {
    pub from: usize,
    pub row: usize,
    pub to: usize,
}

#[derive(Debug, Default)]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    /// Expanded containers dropped because of [`MAX_GRAPH_NODES`] ("+N more").
    pub hidden: usize,
    pub width: f32,
    pub height: f32,
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).chain(std::iter::once('…')).collect()
    }
}

fn title_of(tree: &Tree, id: NodeId) -> String {
    let name = match (tree.key(id), tree.index(id)) {
        (Some(k), _) => k.to_string(),
        (None, Some(i)) => format!("[{i}]"),
        _ => "$".into(),
    };
    format!("{} {}", clip(&name, 24), tree.summary(id, 0))
}

fn make_node(tree: &Tree, id: NodeId, parent: Option<usize>) -> GraphNode {
    let mut rows = Vec::new();
    for c in tree.children(id).take(MAX_ROWS) {
        let key = tree
            .key(c)
            .map(str::to_string)
            .or_else(|| tree.index(c).map(|i| format!("[{i}]")));
        rows.push(Row {
            key: clip(&key.unwrap_or_default(), 24),
            value: tree.summary(c, 32),
            target: c,
            is_container: tree.kind(c).is_container(),
            collapsed: false,
        });
    }
    let more_rows = tree.child_count(id).saturating_sub(rows.len());
    let shown = rows.len() + usize::from(more_rows > 0);
    let widest = rows
        .iter()
        .map(|r| r.key.chars().count() + r.value.chars().count() + 3)
        .chain([title_of(tree, id).chars().count()])
        .max()
        .unwrap_or(8);
    GraphNode {
        tree_id: id,
        title: title_of(tree, id),
        rows,
        more_rows,
        parent,
        x: 0.0,
        y: 0.0,
        w: (widest as f32 * CHAR_W + PAD * 2.0).clamp(120.0, 420.0),
        h: HEADER_H + shown as f32 * ROW_H + PAD / 2.0,
    }
}

/// Build the boxes for `expanded` containers (the root is always shown), in
/// breadth-first order so a parent's index is smaller than its children's.
/// Layout coordinates are filled by [`super::layout_graph`].
pub fn build_graph(tree: &Tree, expanded: &HashSet<NodeId>) -> Graph {
    let mut g = Graph::default();
    if tree.is_empty() || !tree.kind(0).is_container() {
        return g;
    }
    g.nodes.push(make_node(tree, 0, None));
    let mut queue = VecDeque::from([0usize]);
    while let Some(ni) = queue.pop_front() {
        for ri in 0..g.nodes[ni].rows.len() {
            let (target, is_container) = {
                let r = &g.nodes[ni].rows[ri];
                (r.target, r.is_container)
            };
            if !is_container {
                continue;
            }
            if !expanded.contains(&target) {
                g.nodes[ni].rows[ri].collapsed = true;
            } else if g.nodes.len() >= MAX_GRAPH_NODES {
                g.nodes[ni].rows[ri].collapsed = true;
                g.hidden += 1;
            } else {
                let child = make_node(tree, target, Some(ni));
                g.nodes.push(child);
                let to = g.nodes.len() - 1;
                g.edges.push(GraphEdge {
                    from: ni,
                    row: ri,
                    to,
                });
                queue.push_back(to);
            }
        }
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_boxes_edges_and_collapsed_rows() {
        let t = Tree::parse(r#"{"a":1,"b":{"c":[1,2],"d":{"e":true}},"f":[]}"#).unwrap();
        let b = t.children(0).nth(1).unwrap();
        let g = build_graph(&t, &HashSet::from([0, b]));
        assert_eq!(g.nodes.len(), 2);
        assert_eq!(g.edges.len(), 1);
        assert_eq!(g.nodes[0].rows[0].value, "1");
        assert!(g.nodes[0].rows[2].collapsed); // "f" not expanded
        assert!(g.nodes[1].rows.iter().all(|r| r.collapsed)); // c, d not expanded
        assert_eq!(g.nodes[1].parent, Some(0));
    }

    #[test]
    fn visible_node_count_is_capped() {
        fn nest(d: usize) -> String {
            if d == 0 {
                return "{\"k\":1}".into();
            }
            format!("[{}]", vec![nest(d - 1); 24].join(","))
        }
        let t = Tree::parse(&nest(3)).unwrap();
        let all = t.default_expanded(10, usize::MAX);
        let g = build_graph(&t, &all);
        assert_eq!(g.nodes.len(), MAX_GRAPH_NODES);
        assert!(g.hidden > 0);
    }
}

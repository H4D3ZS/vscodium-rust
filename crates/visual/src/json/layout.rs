//! Layered left-to-right layout for the box tree from [`super::build_graph`].
//!
//! Layer = depth. Each box owns a vertical slot as tall as its subtree needs,
//! its children stack inside that slot and the box is centred in it, so boxes
//! in one layer can never overlap (slots are disjoint by construction).

use super::graph::Graph;

const LAYER_GAP: f32 = 90.0;
const NODE_GAP: f32 = 18.0;

/// Fill `x`, `y`, `width`, `height`. Requires parents to precede children
/// (guaranteed by `build_graph`).
pub fn layout_graph(g: &mut Graph) {
    let n = g.nodes.len();
    if n == 0 {
        return;
    }
    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut depth = vec![0usize; n];
    for (i, node) in g.nodes.iter().enumerate() {
        if let Some(p) = node.parent {
            kids[p].push(i);
            depth[i] = depth[p] + 1;
        }
    }
    // Subtree extent, children before parents.
    let mut extent = vec![0f32; n];
    for i in (0..n).rev() {
        let stack: f32 = kids[i].iter().map(|&k| extent[k]).sum::<f32>()
            + NODE_GAP * kids[i].len().saturating_sub(1) as f32;
        extent[i] = g.nodes[i].h.max(stack);
    }
    // Column x offsets from the widest box per layer.
    let layers = depth.iter().max().copied().unwrap_or(0) + 1;
    let mut col_w = vec![0f32; layers];
    for (i, node) in g.nodes.iter().enumerate() {
        col_w[depth[i]] = col_w[depth[i]].max(node.w);
    }
    let mut col_x = vec![0f32; layers];
    for l in 1..layers {
        col_x[l] = col_x[l - 1] + col_w[l - 1] + LAYER_GAP;
    }
    // Slot tops, parents before children.
    let mut slot_top = vec![0f32; n];
    for i in 0..n {
        let node = &mut g.nodes[i];
        node.x = col_x[depth[i]];
        node.y = slot_top[i] + (extent[i] - node.h) / 2.0;
        let used: f32 = kids[i].iter().map(|&k| extent[k]).sum::<f32>()
            + NODE_GAP * kids[i].len().saturating_sub(1) as f32;
        let mut y = slot_top[i] + (extent[i] - used) / 2.0;
        for &k in &kids[i] {
            slot_top[k] = y;
            y += extent[k] + NODE_GAP;
        }
    }
    g.width = col_x[layers - 1] + col_w[layers - 1];
    g.height = extent[0];
}

#[cfg(test)]
mod tests {
    use super::super::{build_graph, Tree};
    use super::*;

    fn overlaps(a: &super::super::GraphNode, b: &super::super::GraphNode) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    #[test]
    fn no_overlaps_and_layered_left_to_right() {
        let doc = (0..40)
            .map(|i| {
                format!(
                    "{{\"id\":{i},\"items\":[{}],\"meta\":{{\"a\":{{\"b\":[1,2,3]}}}}}}",
                    (0..i % 7)
                        .map(|j| format!(
                            "{{\"n\":{j},\"long_field_name_here\":\"some long string value {j}\"}}"
                        ))
                        .collect::<Vec<_>>()
                        .join(",")
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let t = Tree::parse(&format!("[{doc}]")).unwrap();
        let mut g = build_graph(&t, &t.default_expanded(10, usize::MAX));
        layout_graph(&mut g);
        assert!(g.nodes.len() > 100);
        for (i, a) in g.nodes.iter().enumerate() {
            assert!(
                a.x >= 0.0
                    && a.y >= -0.01
                    && a.x + a.w <= g.width + 0.01
                    && a.y + a.h <= g.height + 0.01
            );
            for b in &g.nodes[i + 1..] {
                assert!(!overlaps(a, b), "{} overlaps {}", a.title, b.title);
            }
        }
        for e in &g.edges {
            assert!(g.nodes[e.to].x > g.nodes[e.from].x + g.nodes[e.from].w);
        }
    }
}

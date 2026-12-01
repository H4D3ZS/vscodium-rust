//! JSON: compact arena tree, virtual tree rows, search and graph layout.

mod graph;
mod layout;
mod search;
mod tree;
mod visible;

pub use graph::{build_graph, Graph, GraphEdge, GraphNode, Row, HEADER_H, MAX_GRAPH_NODES, ROW_H};
pub use layout::layout_graph;
pub use search::{search, Hit, MAX_HITS};
pub use tree::{
    Kind, NodeId, ParseError, Tree, MAX_JSON_BYTES, MAX_NODES,
};
pub use visible::{flatten_visible, VisibleRow, MAX_VISIBLE_ROWS};

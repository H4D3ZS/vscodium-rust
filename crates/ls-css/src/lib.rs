//! Native CSS / SCSS / Less language service. No Node, no JS.
//!
//! Parsing: a tolerant scanner (`scan`) for structure plus `raffia` for strict
//! syntax errors. Data: CC0 MDN tables (see `data/README`).

pub mod api;
pub mod color;
pub mod complete;
pub mod complete_emmet;
pub mod complete_sel;
pub mod complete_value;
pub mod data;
pub mod diag;
pub mod doc;
pub mod emmet_css;
pub mod fold;
pub mod format;
pub mod hover;
pub mod lex;
pub mod links;
pub mod named_colors;
pub mod refs;
pub mod rpc;
pub mod scan;
pub mod selrange;
pub mod server;
pub mod symbols;
pub mod text;

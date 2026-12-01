//! Native HTML language service with Emmet. No Node, no JS.
//!
//! `<style>` regions are served by the in-process `ls-css` library;
//! `<script>` regions are exposed via `html/embeddedRegions`.

pub mod complete;
pub mod ctx;
pub mod data;
pub mod diag;
pub mod doc;
pub mod embedded;
pub mod emmet;
pub mod format;
pub mod hover;
pub mod linked;
pub mod links;
pub mod parse;
pub mod server;
pub mod symbols;
pub use ls_css::emmet_css;

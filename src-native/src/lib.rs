#![recursion_limit = "256"]
// Deliberately-allowed clippy lints. These are idiomatic for a large GPU UI /
// editor codebase and rewriting them adds risk without improving the product;
// all correctness- and performance-affecting lints are fixed, not allowed.
//   - too_many_arguments: render/layout fns thread many theme+state params.
//   - type_complexity:     callback/handler tuple types in the panel registry.
//   - needless_range_loop: buffer passes index parallel line/token structures.
//   - manual_strip:        a few hand-written prefix scans kept for clarity.
//   - should_implement_trait / mut_range_bound: intentional in the snippet and
//     delta-triage algorithms respectively.
#![allow(clippy::too_many_arguments)]
#![allow(clippy::type_complexity)]
#![allow(clippy::needless_range_loop)]
#![allow(clippy::manual_strip)]
#![allow(clippy::should_implement_trait)]
#![allow(clippy::mut_range_bound)]

#[path = "app.rs"]
mod app;
pub use app::*;
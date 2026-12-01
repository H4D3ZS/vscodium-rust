//! Mermaid: fence extraction, validation, repair and rendering.

mod ai_repair;
mod auto;
mod extract;
mod raster;
mod render;
mod repair;

pub use ai_repair::{repair_with_model, MAX_MODEL_RETRIES};
pub use auto::{render_auto, Fix, Rendered};
pub use extract::{extract_diagrams, parse_diagram_content, Diagram, MAX_DIAGRAMS};
pub use raster::{rasterize, rasterize_png, Raster};
pub use render::{render, validate, Diag};
pub use repair::{aggressive_repair, repair};

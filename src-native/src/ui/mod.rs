pub mod activity_bar;
pub mod components;
pub mod context_menu;
pub(crate) mod fonts;
pub mod icons;
pub mod inference_health;
pub mod inline_edit;
pub mod input_box;
pub mod markdown;
pub mod markdown_blocks;
pub mod mcp_approval;
pub mod nav_banners;
pub mod quick_open;
pub mod responsive;
pub mod sidebar_dock;
pub mod status_bar;
pub mod thought_process;
pub mod titlebar;
pub mod toast;
pub mod welcome;
pub mod welcome_row;
pub mod workspace;
pub(crate) mod workspace_tabs;

pub use components::empty_state;
pub use context_menu::{ContextMenuItem, ContextMenuState};
pub use inference_health::{
    render_inference_health_dashboard, InferenceHealthState, InferenceModelInfo, InferenceStatus,
};
pub use inline_edit::InlineEditState;
pub use input_box::{InputBoxMode, InputBoxState};
pub use quick_open::QuickOpenState;
pub use thought_process::{render_thought_process_hud, AiThought};
pub use toast::{Toast, ToastManager};
pub use welcome::render_branded_welcome_screen;
pub(crate) use workspace::render_workspace;

use crate::app_state::HadesNativeState;
use crate::panels::hidden_cmd::hidden_cmd;
use crate::panels::live_frame::decode_frame;
use crate::panels::proc_guard::{
    run_with_timeout, sleep_unless, Backoff, ProcessSession, SingleFlight,
};
use crate::ui::icons::{icon_12, icon_14, ui_icon, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

type Th = crate::theme::Theme;

mod advisories;
use advisories::*;
mod arsenal;
use arsenal::*;
mod audit;
mod exploit;
pub use audit::*;
pub use exploit::*;
mod bundle_intel;
use bundle_intel::*;
mod cairn;
pub use cairn::*;
mod capture;
pub use capture::*;
mod correlation;
use correlation::*;
mod device_ops;
pub use device_ops::*;
mod fingerprint;
use fingerprint::*;
mod frame;
pub use frame::*;
mod hunt;
pub use hunt::*;
mod input;
pub use input::*;
mod intercept;
use intercept::*;
mod intruder;
use intruder::*;
mod jailbreak;
use jailbreak::*;
mod mirror;
pub use mirror::*;
mod models;
pub use models::*;
mod oast;
use oast::*;
mod overview;
use overview::*;
mod panel;
pub use panel::*;
mod proxy;
pub use proxy::*;
mod refresh;
pub use refresh::*;
mod repeater;
use repeater::*;
mod scan;
pub use scan::*;
mod scanner;
use scanner::*;
mod sentinel;
use sentinel::*;
mod tools;
pub use tools::*;
mod wda;
pub use wda::*;
mod widgets;
use widgets::*;

pub struct ApexPanel;

impl crate::panels::traits::WorkbenchPanel for ApexPanel {
    fn id(&self) -> &'static str {
        "apex"
    }

    fn title(&self) -> &'static str {
        "APEX SECURITY"
    }

    fn icon(&self) -> IconName {
        IconName::Shield
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_apex_panel(state, cx).into_any_element()
    }
}
mod jailbreak_device;
use jailbreak_device::*;
mod jailbreak_apps;
use jailbreak_apps::*;
mod sentinel_findings;
use sentinel_findings::*;
mod sentinel_detail;
use sentinel_detail::*;
mod advisories_detail;
use advisories_detail::*;
mod oast_feed;
use oast_feed::*;
mod intruder_results;
use intruder_results::*;
mod intercept_flows;
use intercept_flows::*;

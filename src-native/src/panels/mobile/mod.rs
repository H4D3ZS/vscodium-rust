type Th = crate::theme::Theme;
use crate::app_state::HadesNativeState;
use crate::domain::layout::EmulatorSubTab;
use crate::panels::apex::get_apex_state;
use crate::ui::icons::{icon_12, icon_14, IconName};
use crate::HadesAppView;
use gpui_kit::gpui::*;

mod build;
use build::*;
mod chassis;
use chassis::*;
pub use mirror::*;
mod android;
mod mirror;
use android::*;
mod toolchain;
use toolchain::*;
mod gradle;
use gradle::*;
mod security;
use security::*;
pub use tool_cache::*;
mod tool_cache;
mod touch;

pub struct MobilePanel;

impl crate::panels::traits::WorkbenchPanel for MobilePanel {
    fn id(&self) -> &'static str {
        "mobile"
    }

    fn title(&self) -> &'static str {
        "DEVICES"
    }

    fn icon(&self) -> IconName {
        IconName::Smartphone
    }

    fn render(&self, state: &HadesNativeState, cx: &mut Context<HadesAppView>) -> AnyElement {
        render_mobile_panel(state, cx).into_any_element()
    }
}

pub fn render_mobile_panel(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let theme = &state.theme;
    // TEMP-DEMO: `VSCODIUM_AUTO_PAIRING` attaches before the window opens and
    // stashes the desired sub-tab in the vphone slot. Consume it here so the
    // live screen is what renders first, without the user navigating.
    let mut active_subtab = state.layout.emulator_subtab;
    if let Some(sub) = crate::panels::vphone::take_pending_subtab() {
        active_subtab = sub;
    }

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_sidebar)
        .p_2p5()
        .gap_2p5()
        // ── 1. Top Sub-Tabs Row (UnifiedEmulatorPanel.tsx parity) ──
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .p_1()
                .rounded(px(7.0))
                .bg(rgb(0x131722))
                .border_1()
                .border_color(rgb(0x23293a))
                .children(
                    [
                        (EmulatorSubTab::Device, "iPhone (USB)", IconName::Smartphone),
                        (
                            EmulatorSubTab::Vphone,
                            "iPhone Emulator",
                            IconName::Smartphone,
                        ), // sub-tab stays short; panel titles it in full
                        (EmulatorSubTab::Build, "Build", IconName::Play),
                        (EmulatorSubTab::Security, "Security", IconName::Shield),
                        (EmulatorSubTab::Toolchain, "Toolchain", IconName::Terminal),
                        (EmulatorSubTab::Android, "Android", IconName::Smartphone),
                        (EmulatorSubTab::Gradle, "Gradle", IconName::Settings),
                    ]
                    .into_iter()
                    .map(|(tab, label, ic)| {
                        let is_sel = active_subtab == tab;
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1p5()
                            .px_3()
                            .py_1()
                            .rounded(px(5.0))
                            .cursor_pointer()
                            .bg(if is_sel {
                                rgb(0x007acc)
                            } else {
                                rgba(0x00000000)
                            })
                            .text_color(if is_sel { rgb(0xffffff) } else { rgb(0x94a3b8) })
                            .text_xs()
                            .font_weight(if is_sel {
                                FontWeight::BOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .hover(|s| {
                                s.bg(if is_sel { rgb(0x0066aa) } else { rgb(0x1e2436) })
                                    .text_color(rgb(0xffffff))
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _event, _window, cx| {
                                    this.state.layout.emulator_subtab = tab;
                                    cx.notify();
                                }),
                            )
                            .child(icon_12(
                                ic,
                                if is_sel { rgb(0xffffff) } else { rgb(0x64748b) },
                            ))
                            .child(label)
                    }),
                ),
        )
        // ── 2. Active Tab Content Switcher ──
        .child(
            div()
                .id("mobile_panel_content_scroll")
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .child(match active_subtab {
                    EmulatorSubTab::Vphone => {
                        crate::panels::vphone::render_vphone(state, cx).into_any_element()
                    }
                    EmulatorSubTab::Android => {
                        render_android_emulator(state, cx).into_any_element()
                    }
                    EmulatorSubTab::IPhone | EmulatorSubTab::Device => {
                        render_physical_device_mirror(state, cx).into_any_element()
                    }
                    EmulatorSubTab::Security => render_security_suite(state, cx).into_any_element(),
                    EmulatorSubTab::Toolchain => {
                        render_mobile_toolchain(state, cx).into_any_element()
                    }
                    EmulatorSubTab::Gradle => render_gradle_tools(state, cx).into_any_element(),
                    EmulatorSubTab::Build => render_mobile_build(state, cx).into_any_element(),
                }),
        )
}

// ─────────────────────────────────────────────────────────────────────────────
// CROSS-PLATFORM BUILD (Flutter / React Native / KMP / Xamarin / Cordova)

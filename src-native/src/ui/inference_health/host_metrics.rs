use crate::theme::Theme;
use gpui_kit::gpui::*;

/// Host resources: this process, system RAM, and free space on the workspace
/// volume. Ported from upstream's resource manager, which is the half of
/// "can this machine run this model" that VRAM alone does not answer.
#[derive(Clone, Copy, Default)]
pub struct HostResources {
    pub process_mb: u64,
    pub cpu_pct: f32,
    pub ram_used_gb: u64,
    pub ram_total_gb: u64,
    pub disk_free_gb: Option<u64>,
}

fn resources_slot() -> &'static std::sync::RwLock<HostResources> {
    static R: std::sync::OnceLock<std::sync::RwLock<HostResources>> = std::sync::OnceLock::new();
    R.get_or_init(|| std::sync::RwLock::new(HostResources::default()))
}

pub fn host_resources() -> HostResources {
    resources_slot().read().map(|r| *r).unwrap_or_default()
}

/// Sample host resources off the UI thread. Cheap but not free (sysinfo walks
/// the process table), so the caller rate-limits it.
pub fn sample_host_resources(workspace: std::path::PathBuf) {
    static SAMPLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if SAMPLING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    ::engine::event_sink::spawn_detached(async move {
        let monitor = ::engine::infrastructure::performance::PerformanceMonitor::new();
        if let Some(stats) = monitor.get_stats().await {
            let disk = ::engine::system_profile::volume_free_gb(&workspace);
            if let Ok(mut slot) = resources_slot().write() {
                *slot = HostResources {
                    process_mb: stats.memory_mb,
                    cpu_pct: stats.cpu_usage,
                    ram_used_gb: stats.total_ram_gb.saturating_sub(stats.available_ram_gb),
                    ram_total_gb: stats.total_ram_gb,
                    disk_free_gb: disk,
                };
            }
        }
        SAMPLING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

/// One row of label/value chips, as both the host-resource row and the usage
/// row draw them.
pub(super) fn stat_chip_row(theme: &Theme, pairs: Vec<(&'static str, String)>) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .px_2p5()
        .py_1p5()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .children(pairs.into_iter().map(|(label, value)| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1()
                .child(div().text_xs().text_color(theme.text_subtle).child(label))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(value),
                )
        }))
}

/// Local usage, in place of upstream's plan quota: there is no cap to show, so
/// this shows what the hardware actually did. Hidden until the first turn —
/// a row of zeroes teaches the reader nothing.
pub(super) fn render_usage_section(
    theme: &Theme,
    usage: &crate::state::usage_stats::UsageStats,
) -> Option<impl IntoElement> {
    use crate::state::usage_stats::{human_count, human_dur};

    if usage.is_empty() {
        return None;
    }
    let total = usage.total();
    let chips = stat_chip_row(
        theme,
        vec![
            ("Turns", human_count(total.turns)),
            ("Tokens out", human_count(total.tokens_out)),
            ("Tools", human_count(total.tool_calls)),
            ("Time", human_dur(total.wall_secs)),
            ("tok/s", format!("{:.0}", total.tokens_per_sec())),
        ],
    );

    // Busiest few only: this panel is 400px wide and the tally is unbounded.
    let per_model: Vec<_> = usage
        .by_volume()
        .into_iter()
        .take(3)
        .map(|(name, u)| {
            let label = name.to_string();
            let detail = format!(
                "{} turns · {} tok · {}",
                human_count(u.turns),
                human_count(u.tokens_out),
                human_dur(u.wall_secs)
            );
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_primary)
                        .truncate()
                        .child(label),
                )
                .child(div().text_xs().text_color(theme.text_subtle).child(detail))
        })
        .collect();

    Some(
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_subtle)
                    .child("Local usage"),
            )
            .child(chips)
            .children(per_model),
    )
}

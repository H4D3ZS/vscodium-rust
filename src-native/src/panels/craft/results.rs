//! Craft panel read-outs: the four steps, progress, permission prompts and the comparison.

use super::widgets::{button, section};
use crate::theme::Theme;
use crate::ui::icons::IconName;
use crate::HadesAppView;
use ::engine::domain::craft::{CheckReport, Status, Step};
use gpui_kit::gpui::*;

const STEPS: [(Step, &str); 4] = [
    (Step::Study, "1 Study"),
    (Step::Build, "2 Build"),
    (Step::Check, "3 Check"),
    (Step::Ready, "4 Ready"),
];

fn rank(step: Step) -> usize {
    STEPS.iter().position(|(s, _)| *s == step).unwrap_or(0)
}

/// Study / Build / Check / Ready, the current one highlighted, finished ones green.
pub fn steps(theme: &Theme, status: &Status) -> Div {
    let now = rank(status.step);
    let row = STEPS.iter().enumerate().map(|(i, (_, label))| {
        let color = match i {
            _ if i == now && status.running => theme.status_yellow,
            _ if i == now && status.step == Step::Ready => theme.status_green,
            _ if i == now => theme.accent,
            _ if i < now => theme.status_green,
            _ => theme.text_subtle,
        };
        div()
            .flex_1()
            .py_1()
            .text_xs()
            .text_center()
            .border_b_2()
            .border_color(color)
            .text_color(color)
            .child(*label)
    });
    div().flex().flex_row().gap_1().children(row)
}

/// The status line plus the last lines of what the agent did.
pub fn progress(theme: &Theme, status: &Status) -> Div {
    let lines = status.log.iter().rev().take(6).rev().map(|l| {
        let l: String = l.chars().take(160).collect();
        div().text_xs().text_color(theme.text_subtle).child(l)
    });
    let mut s =
        section(theme, "PROGRESS").child(div().text_xs().text_color(theme.text_primary).child(
            if status.message.is_empty() {
                "Enter a public website address and press Study.".to_string()
            } else {
                status.message.clone()
            },
        ));
    if let Some(agent) = &status.agent {
        s = s.child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(format!("Builder: {agent} (round {})", status.round)),
        );
    }
    s.children(lines)
}

/// ACP permission prompts the builder raised; answers go back through the agent's own channel.
pub fn permissions(
    theme: &Theme,
    status: &Status,
    craft: &::engine::domain::craft::Craft,
    cx: &mut Context<HadesAppView>,
) -> Option<Div> {
    if status.permissions.is_empty() {
        return None;
    }
    let mut s = section(theme, "THE BUILDER ASKS");
    for p in &status.permissions {
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .child(
                div()
                    .text_xs()
                    .text_color(theme.status_yellow)
                    .child(p.title.clone()),
            );
        for o in &p.options {
            let (c, id, oid) = (craft.clone(), p.id, o.id.clone());
            row = row.child(
                button(
                    theme,
                    &o.name,
                    if o.allow {
                        IconName::Check
                    } else {
                        IconName::X
                    },
                    true,
                    o.allow,
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_t, _e, _w, cx| {
                        c.resolve_permission(id, Some(oid.clone()));
                        cx.notify();
                    }),
                ),
            );
        }
        let (c, id) = (craft.clone(), p.id);
        row = row.child(
            button(theme, "Deny", IconName::X, true, false).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_t, _e, _w, cx| {
                    c.resolve_permission(id, None);
                    cx.notify();
                }),
            ),
        );
        s = s.child(row);
    }
    Some(s)
}

fn thumb(theme: &Theme, path: &std::path::Path, caption: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .gap_0p5()
        .child(
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child(caption.to_string()),
        )
        .child(
            div()
                .h(px(96.0))
                .overflow_hidden()
                .border_1()
                .border_color(theme.border_subtle)
                .child(
                    img(path.to_path_buf())
                        .w_full()
                        .object_fit(ObjectFit::Cover),
                ),
        )
}

/// The latest comparison: per width, how alike, with the original and the build side by side.
pub fn comparison(theme: &Theme, status: &Status) -> Option<Div> {
    let report: &CheckReport = status.checks.last()?;
    let tint = if report.passed {
        theme.status_green
    } else {
        theme.status_yellow
    };
    let mut s =
        section(theme, "COMPARISON").child(div().text_xs().text_color(tint).child(format!(
            "Round {}: {:.0}% alike overall{}",
            report.round,
            report.overall,
            if report.passed { " (good enough)" } else { "" }
        )));
    for sc in &report.scores {
        s = s
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_primary)
                    .child(format!("{} px: {:.0}% alike", sc.width, sc.similarity)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_1()
                    .child(thumb(theme, &sc.original, "original"))
                    .child(thumb(theme, &sc.built, "yours")),
            );
    }
    for n in &report.notes {
        s = s.child(
            div()
                .text_xs()
                .text_color(theme.status_red)
                .child(n.clone()),
        );
    }
    if status.checks.len() > 1 {
        let history = status
            .checks
            .iter()
            .map(|c| format!("{:.0}%", c.overall))
            .collect::<Vec<_>>()
            .join(" > ");
        s = s.child(
            div()
                .text_xs()
                .text_color(theme.text_subtle)
                .child(format!("Rounds: {history}")),
        );
    }
    Some(s)
}

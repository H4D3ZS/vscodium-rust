use super::*;

pub(super) fn status_dot(color: Rgba) -> impl IntoElement {
    div()
        .size_2p5()
        .rounded(px(999.0))
        .bg(color)
        .border_1()
        .border_color(rgba(0xffffff30))
}

pub(super) fn fmt_bytes(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1}MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.1}KB", n as f64 / 1024.0)
    } else {
        format!("{n}B")
    }
}


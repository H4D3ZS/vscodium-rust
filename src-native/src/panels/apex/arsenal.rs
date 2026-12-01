use super::*;

pub(super) fn check_cli_tool(name: &str) -> (&'static str, bool) {
    static TOOL_CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (&'static str, bool)>>> =
        std::sync::OnceLock::new();
    let cache = TOOL_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(&res) = guard.get(name) {
            return res;
        }
    }

    #[cfg(windows)]
    let mut cmd = std::process::Command::new("where.exe");
    #[cfg(not(windows))]
    let mut cmd = std::process::Command::new("which");
    cmd.arg(name);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let res = if let Ok(out) = cmd.output() {
        if out.status.success() {
            ("Installed", true)
        } else {
            ("Not Installed", false)
        }
    } else {
        ("Not Installed", false)
    };

    if let Ok(mut guard) = cache.lock() {
        guard.insert(name.to_string(), res);
    }
    res
}

pub(super) fn render_arsenal_tab(theme: &crate::theme::Theme) -> impl IntoElement {
    let (frida_status, frida_ok) = check_cli_tool("frida");
    let (adb_status, adb_ok) = check_cli_tool("adb");
    let (openssl_status, openssl_ok) = check_cli_tool("openssl");
    let (go_ios_status, go_ios_ok) = {
        if let Some(ref path) = ::engine::domain::sentinel::jbops::go_ios_path() {
            if path.exists() {
                ("Ready", true)
            } else {
                check_cli_tool("ios")
            }
        } else {
            check_cli_tool("ios")
        }
    };


    let tools = [
        (
            "MobHunt Static Security Engine",
            "Native Rust SAST engine with parallel file inspection and the 7-Question submission gate",
            "Native Core",
            theme.status_green,
        ),
        (
            "Frida Dynamic Instrumentation",
            "Real-time JavaScript DBI hooks for SSL pinning and jailbreak bypass",
            frida_status,
            if frida_ok { theme.status_green } else { theme.text_muted },
        ),
        (
            "go-ios Device Hardware Bridge",
            "Native USB multiplexing, tunneling, and FairPlay decryption extraction",
            go_ios_status,
            if go_ios_ok { theme.status_green } else { theme.text_muted },
        ),
        (
            "Android Debug Bridge (ADB)",
            "Android device shell, package manager, and content provider query interface",
            adb_status,
            if adb_ok { theme.status_green } else { theme.text_muted },
        ),
        (
            "OpenSSL Cryptographic Engine",
            "PKCS#12 client certificate password recovery and cipher analysis",
            openssl_status,
            if openssl_ok { theme.status_green } else { theme.text_muted },
        ),
    ];

    div()
        .flex()
        .flex_col()
        .gap_2p5()
        .children(tools.into_iter().map(|(name, desc, status, color)| {
            div()
                .flex()
                .flex_col()
                .p_2p5()
                .rounded(px(6.0))
                .bg(theme.bg_card)
                .border_1()
                .border_color(theme.border_subtle)
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(name),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(3.0))
                                .bg(theme.bg_raised)
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(color)
                                .child(status),
                        ),
                )
                .child(div().text_xs().text_color(theme.text_muted).child(desc))
        }))
}


pub(super) fn render_audit_card(
    title: &str,
    badge: &str,
    badge_color: Rgba,
    description: &str,
    theme: &crate::theme::Theme,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .p_2p5()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .gap_1()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.text_primary)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(3.0))
                        .bg(theme.bg_raised)
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(badge_color)
                        .child(badge.to_string()),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(description.to_string()),
        )
        .into_any_element()
}


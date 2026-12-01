use super::*;

pub(super) fn module_grid(
    target_app: String,
    frida_ok: bool,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .p_2()
        .rounded(px(6.0))
        .bg(theme.bg_card)
        .border_1()
        .border_color(theme.border_subtle)
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap_1p5()
                .child(icon_14(IconName::Shield, theme.accent))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child("MASVS Exploit Modules"),
                )
                .child(
                    div().flex_1().flex().justify_end().child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(3.0))
                            .text_xs()
                            .text_color(if frida_ok {
                                rgb(0x22c55eu32)
                            } else {
                                rgb(0xf97316u32)
                            })
                            .bg(theme.bg_sidebar)
                            .child(if frida_ok {
                                "Frida live"
                            } else {
                                "Static / go-ios"
                            }),
                    ),
                ),
        )
        .child(module_buttons(target_app.clone(), theme, cx))
}

pub(super) fn module_buttons(
    target_app: String,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    div().flex().flex_col().gap_1().children(
        [
            (
                "SSL Pinning Bypass",
                "MASVS-NETWORK",
                "Bypass cert pinning and proxy HTTPS traffic",
            ),
            (
                "Keychain Extraction",
                "MASVS-STORAGE",
                "Dump Keychain items and access groups",
            ),
            (
                "Biometric Bypass",
                "MASVS-AUTH",
                "Patch LocalAuthentication to skip biometrics",
            ),
            (
                "Deep Link Attack",
                "MASVS-PLATFORM",
                "Fuzz custom URL schemes and deep links",
            ),
            (
                "Crypto Key Dump",
                "MASVS-CRYPTO",
                "Extract hardcoded keys and weak cipher usage",
            ),
            (
                "Anti-Tamper Bypass",
                "MASVS-RESILIENCE",
                "Disable jailbreak detection and anti-debug",
            ),
            (
                "Permission Audit",
                "MASVS-PRIVACY",
                "Enumerate runtime permissions and IDFA usage",
            ),
            (
                "Code Injection",
                "MASVS-CODE",
                "Probe for SQLi, injection, and unsafe deserialization",
            ),
            (
                "WebView Attack",
                "MASVS-PLATFORM",
                "Audit WKWebView JS bridge and file:// access",
            ),
        ]
        .into_iter()
        .map(|(module, category, desc)| {
            module_row(module, category, desc, target_app.clone(), theme, cx)
        }),
    )
}

pub(super) fn module_row(
    module: &'static str,
    category: &'static str,
    desc: &'static str,
    target_app: String,
    theme: &Th,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let module_s = module.to_string();
    let module_fire = module_s.clone();
    let tgt = target_app.clone();
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1p5()
        .px_2()
        .py_1p5()
        .rounded(px(5.0))
        .bg(theme.bg_sidebar)
        .border_1()
        .border_color(theme.border_subtle)
        .hover(|s| s.bg(theme.bg_hover).border_color(theme.accent))
        .cursor_pointer()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(module_s.clone()),
                        )
                        .child(
                            div()
                                .px_1()
                                .rounded(px(2.0))
                                .text_xs()
                                .text_color(theme.accent)
                                .bg(theme.bg_card)
                                .child(category),
                        ),
                )
                .child(div().text_xs().text_color(theme.text_muted).child(desc)),
        )
        .child(
            div()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .bg(theme.accent)
                .hover(|s| s.bg(theme.accent_hover))
                .text_xs()
                .text_color(rgb(0xffffffu32))
                .child("Run")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_this, _e, _w, cx| {
                        execute_exploit_module_background(module_fire.clone(), tgt.clone());
                        cx.notify();
                    }),
                ),
        )
}

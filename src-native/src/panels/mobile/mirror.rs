use super::chassis::Chassis;
use super::*;
use crate::domain::layout::FocusedPanel;
use crate::panels::apex as apex_ops;

/// The selected iPhone as the mirror panel sees it.
struct DeviceView {
    name: String,
    ios: String,
    udid: String,
    has_device: bool,
    mirror_active: bool,
    is_scanning: bool,
}

/// Small toolbar button look; `weight: None` leaves the default.
#[derive(Clone, Copy)]
struct Chip {
    label: &'static str,
    bg: u32,
    hover: u32,
    text: u32,
    border: Option<u32>,
    weight: Option<FontWeight>,
    narrow: bool,
}

impl Chip {
    const fn new(label: &'static str, bg: u32, hover: u32, text: u32) -> Self {
        Self {
            label,
            bg,
            hover,
            text,
            border: None,
            weight: Some(FontWeight::MEDIUM),
            narrow: false,
        }
    }
    const fn bordered(mut self, color: u32) -> Self {
        self.border = Some(color);
        self
    }
    const fn weight(mut self, w: Option<FontWeight>) -> Self {
        self.weight = w;
        self
    }
    const fn narrow(mut self) -> Self {
        self.narrow = true;
        self
    }

    fn render(self) -> Div {
        let mut d = div().py_0p5().rounded(px(4.0)).bg(rgb(self.bg));
        d = if self.narrow { d.px_1p5() } else { d.px_2() };
        if let Some(b) = self.border {
            d = d.border_1().border_color(rgb(b));
        }
        if let Some(w) = self.weight {
            d = d.font_weight(w);
        }
        let hover = self.hover;
        d.hover(move |s| s.bg(rgb(hover)))
            .cursor_pointer()
            .text_xs()
            .text_color(rgb(self.text))
            .child(self.label)
    }
}

/// A toolbar button that runs `run` on the selected device, or explains why it can't.
struct DeviceAction {
    chip: Chip,
    offline: &'static str,
    toast: &'static str,
    run: fn(String),
}

const HOME_LOOK: Chip = Chip::new("Home", 0x1e2436, 0x2a334c, 0xffffff).bordered(0x2e364f);
const VOLUME_LOOK: Chip = Chip::new("", 0x1e2436, 0x2a334c, 0x94a3b8)
    .bordered(0x2e364f)
    .weight(Some(FontWeight::BOLD))
    .narrow();

const ACTIONS: [DeviceAction; 7] = [
    DeviceAction {
        chip: HOME_LOOK,
        offline: "Connect an iPhone via USB to interact",
        toast: "Home dispatched to iOS device",
        run: |u| apex_ops::send_device_hardware_button_background(u, "home"),
    },
    DeviceAction {
        chip: Chip {
            label: "Apps",
            ..HOME_LOOK
        },
        offline: "Connect an iPhone via USB to interact",
        toast: "App Switcher gesture sent",
        run: |u| apex_ops::send_device_swipe_background(u, 414.0, 1750.0, 414.0, 1050.0, 0.42),
    },
    DeviceAction {
        chip: Chip {
            label: "Lock",
            ..HOME_LOOK
        },
        offline: "Connect an iPhone via USB to interact",
        toast: "Lock / Wake dispatched to iOS device",
        run: |u| apex_ops::send_device_hardware_button_background(u, "lock"),
    },
    DeviceAction {
        chip: Chip {
            label: "−",
            ..VOLUME_LOOK
        },
        offline: "Connect an iPhone via USB",
        toast: "Volume Down sent",
        run: |u| apex_ops::send_device_hardware_button_background(u, "volumeDown"),
    },
    DeviceAction {
        chip: Chip {
            label: "+",
            ..VOLUME_LOOK
        },
        offline: "Connect an iPhone via USB",
        toast: "Volume Up sent",
        run: |u| apex_ops::send_device_hardware_button_background(u, "volumeUp"),
    },
    DeviceAction {
        chip: Chip::new("Snap", 0x007acc, 0x0062a3, 0xffffff).weight(Some(FontWeight::BOLD)),
        offline: "Connect an iPhone via USB",
        toast: "Capturing screenshot from iOS device...",
        run: apex_ops::capture_device_screenshot_background,
    },
    DeviceAction {
        chip: Chip::new("WDA", 0x272b3c, 0x353a4f, 0x94a3b8),
        offline: "Connect an iPhone via USB",
        toast: "Inspecting UI view hierarchy via Appium WDA...",
        run: apex_ops::inspect_wda_ui_hierarchy_background,
    },
];

fn action_button(a: &DeviceAction, v: &DeviceView, cx: &mut Context<HadesAppView>) -> Div {
    let (has_device, udid, offline, toast, run) =
        (v.has_device, v.udid.clone(), a.offline, a.toast, a.run);
    a.chip.render().on_mouse_down(
        MouseButton::Left,
        cx.listener(move |this, _e, _w, cx| {
            if !has_device {
                this.state.toast_manager.push_info(offline);
                return;
            }
            run(udid.clone());
            this.state.toast_manager.push_info(toast);
            cx.notify();
        }),
    )
}

pub fn render_physical_device_mirror(
    state: &HadesNativeState,
    cx: &mut Context<HadesAppView>,
) -> impl IntoElement {
    let v = {
        let a = get_apex_state().lock().unwrap_or_else(|e| e.into_inner());
        match a.connected_devices.first() {
            Some(d) => DeviceView {
                name: d.name.clone(),
                ios: d.ios_version.clone(),
                udid: d.udid.clone(),
                has_device: true,
                mirror_active: a.mirror_active,
                is_scanning: a.is_scanning_devices,
            },
            None => DeviceView {
                name: "No Device Detected".to_string(),
                ios: String::new(),
                udid: String::new(),
                has_device: false,
                mirror_active: a.mirror_active,
                is_scanning: a.is_scanning_devices,
            },
        }
    };
    let chassis = Chassis {
        udid: &v.udid,
        name: &v.name,
        ios: &v.ios,
        has_device: v.has_device,
        mirror_active: v.mirror_active,
    };
    div()
        .flex()
        .flex_col()
        .size_full()
        .p_1p5()
        .gap_1p5()
        .bg(state.theme.bg_sidebar)
        .child(top_bar(&v, cx))
        .child(render_physical_iphone_xr_chassis(state, &chassis, cx))
        .child(bottom_bar(
            &v,
            state.layout.focused == FocusedPanel::DeviceMirror,
            cx,
        ))
}

fn bar() -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .w_full()
        .h(px(28.0))
        .rounded(px(6.0))
        .bg(rgb(0x131722))
        .border_1()
        .border_color(rgb(0x23293a))
}

fn top_bar(v: &DeviceView, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    bar().px_2().child(device_title(v)).child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .child(stream_button(v, cx))
            .child(pair_button(v, cx))
            .child(tunnel_button(v, cx))
            .child(popout_button(cx)),
    )
}

fn device_title(v: &DeviceView) -> impl IntoElement {
    let dot = if !v.has_device {
        0xef4444
    } else if v.mirror_active {
        0x22c55e
    } else {
        0xeab308
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1p5()
        .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(rgb(dot)))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(if v.has_device {
                    rgb(0xffffff)
                } else {
                    rgb(0xf87171)
                })
                .child(if v.has_device {
                    v.name.clone()
                } else {
                    "OFFLINE".to_string()
                }),
        )
        .children(v.has_device.then(|| {
            div()
                .px_1p5()
                .py_0p5()
                .rounded(px(3.0))
                .bg(rgb(0x1e293b))
                .text_xs()
                .text_color(rgb(0x38bdf8))
                .child(format!("iOS {}", v.ios))
        }))
}

/// Scan / Start / Stop, depending on whether a device is present and mirroring.
fn stream_button(v: &DeviceView, cx: &mut Context<HadesAppView>) -> Div {
    let (has_device, active, udid) = (v.has_device, v.mirror_active, v.udid.clone());
    let (label, bg, hover) = if !has_device {
        (
            if v.is_scanning { "Scanning..." } else { "Scan" },
            0x1a2030,
            0x252e46,
        )
    } else if active {
        ("Stop", 0x7f1d1d, 0x991b1b)
    } else {
        ("▶ Start", 0x007acc, 0x0066aa)
    };
    Chip::new(label, bg, hover, 0xffffff)
        .weight(Some(FontWeight::BOLD))
        .render()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| {
                let toasts = &mut this.state.toast_manager;
                if !has_device {
                    apex_ops::trigger_device_refresh();
                    toasts.push_info("Scanning USB bus for iOS devices...");
                } else if active {
                    apex_ops::stop_screen_mirror_background();
                    toasts.push_info("Screen mirror paused");
                } else {
                    apex_ops::start_screen_mirror_background(udid.clone());
                    toasts.push_info("Screen mirror started");
                }
                cx.notify();
            }),
        )
}

fn pair_button(v: &DeviceView, cx: &mut Context<HadesAppView>) -> Div {
    let on = v.has_device;
    let chip = if on {
        Chip::new("Pair", 0x1e293b, 0x273449, 0x38bdf8).bordered(0x334155)
    } else {
        Chip::new("Pair", 0x131722, 0x273449, 0x64748b).bordered(0x1e2436)
    };
    let action = DeviceAction {
        chip: chip.weight(None),
        offline: "Connect iPhone via USB first",
        toast: "Verifying pairing certificate & trust with iPhone...",
        run: apex_ops::pair_and_mount_device_background,
    };
    action_button(&action, v, cx)
}

fn tunnel_button(v: &DeviceView, cx: &mut Context<HadesAppView>) -> Div {
    let chip = if v.has_device {
        Chip::new("Tunnel", 0x164e63, 0x155e75, 0x67e8f9).bordered(0x0e7490)
    } else {
        Chip::new("Tunnel", 0x131722, 0x155e75, 0x64748b).bordered(0x1e2436)
    };
    let action = DeviceAction {
        chip: chip.weight(None),
        offline: "Connect iPhone via USB first",
        toast: "Resetting & starting userspace USB tunnel (port 60105)...",
        run: apex_ops::restart_device_tunnel_background,
    };
    action_button(&action, v, cx)
}

/// Opens the draggable device window as a separate process.
fn popout_button(cx: &mut Context<HadesAppView>) -> Div {
    Chip::new("⤢ Pop-out", 0x1e293b, 0x334155, 0x38bdf8)
        .bordered(0x38bdf8)
        .weight(Some(FontWeight::BOLD))
        .render()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _e, _w, cx| {
                if let Ok(exe) = std::env::current_exe() {
                    let mut cmd = std::process::Command::new(&exe);
                    cmd.arg("--device-window")
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null());
                    let _ = cmd.spawn();
                    this.state
                        .toast_manager
                        .push_info("Device window launched (draggable, movable & resizable)");
                    cx.notify();
                }
            }),
        )
}

fn bottom_bar(v: &DeviceView, focused: bool, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let mut keys = div().flex().flex_row().items_center().gap_1();
    for a in &ACTIONS {
        keys = keys.child(action_button(a, v, cx));
    }
    bar().px_1p5().child(keys).child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1p5()
            .child(paste_button(v, cx))
            .child(focus_toggle(focused, cx)),
    )
}

fn paste_button(v: &DeviceView, cx: &mut Context<HadesAppView>) -> Div {
    let (has_device, udid) = (v.has_device, v.udid.clone());
    Chip::new("📋 Paste", 0x1e293b, 0x334155, 0x38bdf8)
        .weight(Some(FontWeight::BOLD))
        .render()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _e, _w, cx| {
                if !has_device {
                    this.state
                        .toast_manager
                        .push_info("Connect an iPhone via USB");
                    return;
                }
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    apex_ops::paste_clipboard_to_device_background(udid.clone(), text.clone());
                    apex_ops::send_device_text_background(udid.clone(), text);
                    this.state
                        .toast_manager
                        .push_success("Clipboard pasted to iOS device");
                }
                cx.notify();
            }),
        )
}

/// Shows whether keyboard input is routed to the phone; clicking focuses the mirror.
fn focus_toggle(focused: bool, cx: &mut Context<HadesAppView>) -> impl IntoElement {
    let (bg, border, dot, text, label) = if focused {
        (0x0f291e, 0x166534, 0x22c55e, 0x4ade80, "⌨ Active")
    } else {
        (0x161b26, 0x23293a, 0x64748b, 0x94a3b8, "⌨ Type")
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded(px(4.0))
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _e, window, cx| {
                this.state.layout.focused = FocusedPanel::DeviceMirror;
                window.focus(&this.focus_handle, cx);
                cx.notify();
            }),
        )
        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(rgb(dot)))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(text))
                .child(label),
        )
}

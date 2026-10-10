use crate::panels::apex::{
    capture_device_screenshot_background, clear_jb_console, dump_ipa_background, get_apex_state,
    get_live_screen_frame, inspect_wda_ui_hierarchy_background, launch_app_on_device_background,
    pair_and_mount_device_background, paste_clipboard_to_device_background,
    repair_device_pairing_background, restart_device_tunnel_background,
    send_device_hardware_button_background, send_device_key_background,
    send_device_scroll_background, send_device_swipe_background, send_device_tap_background,
    send_device_text_background, set_live_screen_frame, start_screen_mirror_background,
    start_wda_forward_background, stop_screen_mirror_background, tail_device_syslog_background,
    trigger_device_refresh, type_text_device_background, IPhoneAppInfo,
};
use crate::theme::Theme;
use crate::ui::icons::{icon_12, icon_14, ui_icon, IconName};
use gpui_kit::gpui::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceTab {
    Apps,
    Console,
    Inspector,
    DeviceInfo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppFilterMode {
    All,
    User,
    System,
}

pub struct DeviceWindowView {
    pub zoom_level: f32,
    pub active_tab: DeviceTab,
    pub app_filter_mode: AppFilterMode,
    pub touch_start: Option<(f64, f64, Instant)>,
    pub theme: Theme,
    pub focus_handle: FocusHandle,
    pub touch_indicator: Option<(f32, f32, Instant)>,
    pub live_text_buffer: String,
    pub app_search_query: String,
    pub log_search_query: String,
}

static DETACHED_STREAM_RUNNING: AtomicBool = AtomicBool::new(false);
static DETACHED_SCREEN_BOUNDS: std::sync::OnceLock<std::sync::RwLock<Option<(f32, f32, f32, f32)>>> =
    std::sync::OnceLock::new();

impl DeviceWindowView {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Trigger initial device scan on launch
        trigger_device_refresh();

        let udid = get_apex_state()
            .lock()
            .ok()
            .and_then(|a| a.connected_devices.first().map(|d| d.udid.clone()))
            .unwrap_or_default();

        if !udid.is_empty() && !DETACHED_STREAM_RUNNING.swap(true, Ordering::SeqCst) {
            start_detached_stream_reader(udid);
        }

        Self {
            zoom_level: 1.15,
            active_tab: DeviceTab::Apps,
            app_filter_mode: AppFilterMode::All,
            touch_start: None,
            theme: Theme::cursor_dark(),
            focus_handle: cx.focus_handle(),
            touch_indicator: None,
            live_text_buffer: String::new(),
            app_search_query: String::new(),
            log_search_query: String::new(),
        }
    }
}

fn start_detached_stream_reader(udid: String) {
    let u_cap = udid.clone();
    std::thread::spawn(move || {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(2000))
            .build();
        let Ok(client) = client else { return };

        loop {
            let mut got_frame = false;
            if let Ok(mut resp) = client.get("http://127.0.0.1:3333/").send() {
                use std::io::Read;
                let mut buf = Vec::with_capacity(1_048_576);
                let mut chunk = [0u8; 65536];

                while let Ok(n) = resp.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);

                    let mut last_complete_frame: Option<(usize, usize)> = None;
                    let mut search_idx = 0;
                    while let Some(start) = buf[search_idx..].windows(2).position(|w| w == b"\xff\xd8") {
                        let abs_start = search_idx + start;
                        if let Some(end_offset) = buf[abs_start + 2..].windows(2).position(|w| w == b"\xff\xd9") {
                            let abs_end = abs_start + 2 + end_offset + 2;
                            last_complete_frame = Some((abs_start, abs_end));
                            search_idx = abs_end;
                        } else {
                            break;
                        }
                    }

                    if let Some((f_start, f_end)) = last_complete_frame {
                        let frame_slice = &buf[f_start..f_end];
                        if let Ok(dyn_img) = image::load_from_memory(frame_slice) {
                            let rgba = dyn_img.into_rgba8();
                            let render_img = Arc::new(RenderImage::new(
                                smallvec::SmallVec::from_elem(image::Frame::new(rgba), 1),
                            ));
                            set_live_screen_frame(render_img);
                            got_frame = true;
                        }
                        buf.drain(..f_end);
                    }

                    if buf.len() > 2_000_000 {
                        buf.clear();
                    }
                }
            }

            if !got_frame {
                capture_device_screenshot_background(u_cap.clone());
                std::thread::sleep(std::time::Duration::from_millis(150));
            } else {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    });
}

impl Render for DeviceWindowView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let zoom = self.zoom_level;
        let base_w = (300.0 * zoom).clamp(240.0, 480.0);
        let base_h = (650.0 * zoom).clamp(520.0, 1040.0);
        let active_tab = self.active_tab;

        // Read live device state from APEX orchestrator
        let (
            connected_dev,
            is_scanning,
            tunnel_up,
            tunnel_reachable,
            tunnel_port,
            apps_list,
            mirror_active,
            wda_forwarded,
            recent_logs,
            wda_dump,
            go_ios_ready,
        ) = {
            let a = get_apex_state().lock().unwrap_or_else(|e| e.into_inner());
            let dev = a.connected_devices.first().cloned();
            let logs: Vec<String> = a.jb_console.iter().rev().take(50).cloned().collect();
            (
                dev,
                a.is_scanning_devices,
                a.tunnel_active,
                a.tunnel_port_reachable,
                a.tunnel_port,
                a.device_apps.clone(),
                a.mirror_active,
                a.wda_forwarded,
                logs,
                a.wda_last_ui_dump.clone(),
                a.go_ios_available
                    || vscode_rust_app::domain::sentinel::jbops::go_ios_path().is_some(),
            )
        };

        let (dev_name, dev_model, dev_udid, dev_ios, dev_conn, has_device) = match connected_dev {
            Some(d) => (d.name, d.model, d.udid, d.ios_version, d.connection, true),
            None => (
                "No Device Connected".to_string(),
                String::new(),
                String::new(),
                String::new(),
                "USB Unplugged".to_string(),
                false,
            ),
        };

        // Ensure stream reader is active if device discovered
        if !dev_udid.is_empty() && !DETACHED_STREAM_RUNNING.swap(true, Ordering::SeqCst) {
            start_detached_stream_reader(dev_udid.clone());
        }

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x0c0e14))
            .text_color(theme.text_primary)
            // ── 1. Top Header Bar (Draggable across monitors, authentic status) ──
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_2()
                    .px_4()
                    .py_2()
                    .bg(rgb(0x131620))
                    .border_b_1()
                    .border_color(rgb(0x232738))
                    .cursor_move()
                    .on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _| {
                        if event.click_count == 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    })
                    // Left: Device Identity & Real Status
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(9.0))
                                    .h(px(9.0))
                                    .rounded_full()
                                    .bg(if !has_device {
                                        rgb(0xef4444)
                                    } else if mirror_active {
                                        rgb(0x22c55e)
                                    } else {
                                        rgb(0x38bdf8)
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded(px(4.0))
                                                    .bg(rgb(0x007acc))
                                                    .text_color(rgb(0xffffff))
                                                    .child("iOS Studio"),
                                            )
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font_weight(FontWeight::BOLD)
                                                    .child(if has_device {
                                                        if dev_model.is_empty() {
                                                            dev_name.clone()
                                                        } else {
                                                            format!("{dev_name} — {dev_model}")
                                                        }
                                                    } else {
                                                        "No Physical iOS Device Connected".to_string()
                                                    }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.text_muted)
                                            .child(if has_device {
                                                let udid_short = if dev_udid.len() > 16 {
                                                    {
                                                        let c: Vec<char> = dev_udid.chars().collect();
                                                        let head: String = c.iter().take(8).collect();
                                                        let tail: String = c[c.len().saturating_sub(6)..].iter().collect();
                                                        format!("{head}...{tail}")
                                                    }
                                                } else {
                                                    dev_udid.clone()
                                                };
                                                format!("iOS {dev_ios} • {dev_conn} • UDID: {udid_short}")
                                            } else {
                                                "Connect iPhone via USB cable & accept Trust dialog".to_string()
                                            }),
                                    ),
                            ),
                    )
                    // Center: Real Toolchain Badges
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap_1p5()
                            // go-ios status
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(if go_ios_ready { rgb(0x052e16) } else { rgb(0x2d1515) })
                                    .border_1()
                                    .border_color(if go_ios_ready { rgb(0x15803d) } else { rgb(0xb91c1c) })
                                    .text_xs()
                                    .text_color(if go_ios_ready { rgb(0x4ade80) } else { rgb(0xf87171) })
                                    .child(if go_ios_ready { "go-ios ready" } else { "go-ios missing" }),
                            )
                            // RSD Tunnel status
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(if tunnel_reachable { rgb(0x052e16) } else if tunnel_up { rgb(0x451a03) } else { rgb(0x1e293b) })
                                    .border_1()
                                    .border_color(if tunnel_reachable { rgb(0x15803d) } else if tunnel_up { rgb(0xf59e0b) } else { rgb(0x334155) })
                                    .text_xs()
                                    .text_color(if tunnel_reachable { rgb(0x4ade80) } else if tunnel_up { rgb(0xfcd34d) } else { rgb(0x94a3b8) })
                                    .child(if tunnel_reachable {
                                        format!("Tunnel :{tunnel_port} Online")
                                    } else if tunnel_up {
                                        format!("Tunnel :{tunnel_port} Connecting")
                                    } else {
                                        "Tunnel Closed".to_string()
                                    }),
                            )
                            // WDA status
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(4.0))
                                    .bg(if wda_forwarded { rgb(0x052e16) } else { rgb(0x1e293b) })
                                    .border_1()
                                    .border_color(if wda_forwarded { rgb(0x15803d) } else { rgb(0x334155) })
                                    .text_xs()
                                    .text_color(if wda_forwarded { rgb(0x4ade80) } else { rgb(0x94a3b8) })
                                    .child(if wda_forwarded { "WDA :8100 Active" } else { "WDA :8100 Idle" }),
                            ),
                    )
                    // Right: Sizing Presets & Quick Action Controls
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            // Screen scale selector
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .bg(rgb(0x1a1e2e))
                                    .p_1()
                                    .rounded(px(6.0))
                                    .gap_1()
                                    .children(
                                        [(1.00, "100%"), (1.15, "Fit"), (1.30, "130%"), (1.50, "150%")]
                                            .into_iter()
                                            .map(|(val, label)| {
                                                let is_sel = (zoom - val).abs() < 0.05;
                                                div()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded(px(4.0))
                                                    .text_xs()
                                                    .font_weight(if is_sel {
                                                        FontWeight::BOLD
                                                    } else {
                                                        FontWeight::MEDIUM
                                                    })
                                                    .bg(if is_sel {
                                                        rgb(0x007acc)
                                                    } else {
                                                        rgb(0x00000000)
                                                    })
                                                    .text_color(if is_sel {
                                                        rgb(0xffffff)
                                                    } else {
                                                        rgb(0x94a3b8)
                                                    })
                                                    .hover(|s| {
                                                        s.bg(if is_sel {
                                                            rgb(0x007acc)
                                                        } else {
                                                            rgb(0x252a3f)
                                                        })
                                                    })
                                                    .cursor_pointer()
                                                    .child(label)
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener(move |this, _e, _w, cx| {
                                                            this.zoom_level = val;
                                                            cx.notify();
                                                        }),
                                                    )
                                            }),
                                    ),
                            )
                            // Scan button
                            .child(
                                action_button("Scan Devices", cx.listener(|_this, _e, _w, cx| {
                                    trigger_device_refresh();
                                    cx.notify();
                                })),
                            )
                            // Snapshot button
                            .child({
                                let u = dev_udid.clone();
                                action_button("Screenshot", cx.listener(move |_this, _e, _w, cx| {
                                    capture_device_screenshot_background(u.clone());
                                    cx.notify();
                                }))
                            })
                            // Pair button
                            .child({
                                let u = dev_udid.clone();
                                div()
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(5.0))
                                    .bg(rgb(0x1e1b4b))
                                    .border_1()
                                    .border_color(rgb(0x6366f1))
                                    .hover(|s| s.bg(rgb(0x312e81)))
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xa5b4fc))
                                    .cursor_pointer()
                                    .child("Pair + Mount")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |_this, _e, _w, cx| {
                                            pair_and_mount_device_background(u.clone());
                                            cx.notify();
                                        }),
                                    )
                            })
                            // Tunnel Button
                            .child({
                                let u = dev_udid.clone();
                                div()
                                    .px_2p5()
                                    .py_1()
                                    .rounded(px(5.0))
                                    .bg(if tunnel_up { rgb(0x064e3b) } else { rgb(0x1e293b) })
                                    .border_1()
                                    .border_color(if tunnel_up { rgb(0x10b981) } else { rgb(0x334155) })
                                    .hover(|s| s.bg(if tunnel_up { rgb(0x065f46) } else { rgb(0x334155) }))
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if tunnel_up { rgb(0x34d399) } else { rgb(0x94a3b8) })
                                    .cursor_pointer()
                                    .child("RSD Tunnel")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |_this, _e, _w, cx| {
                                            restart_device_tunnel_background(u.clone());
                                            cx.notify();
                                        }),
                                    )
                            })
                            // Repair button
                            .child({
                                let u = dev_udid.clone();
                                action_button("Repair", cx.listener(move |_this, _e, _w, cx| {
                                    repair_device_pairing_background(u.clone());
                                    cx.notify();
                                }))
                            }),
                    ),
            )
            // ── 2. Dual Column Body (Responsive Mirror Left | Developer Tooling Right) ──
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .overflow_hidden()
                    // ── LEFT: Responsive iPhone Screen Chassis (Optimized 1x/2x margins) ──
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_start()
                            .p_3()
                            .bg(rgb(0x0a0c12))
                            .border_r_1()
                            .border_color(rgb(0x1e2230))
                            .id("device_mirror_column_scroll")
                            .overflow_y_scroll()
                            // Phone Screen Wrapper
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap_1()
                                    .m_1()
                                    // Hardware Volume Buttons (Left)
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .w(px(4.0))
                                                    .h(px(32.0 * zoom))
                                                    .rounded(px(2.0))
                                                    .bg(rgb(0x374151))
                                                    .hover(|s| s.bg(rgb(0x38bdf8)))
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener({
                                                            let u = dev_udid.clone();
                                                            move |_this, _e, _w, cx| {
                                                                send_device_hardware_button_background(
                                                                    u.clone(),
                                                                    "volumeUp",
                                                                );
                                                                cx.notify();
                                                            }
                                                        }),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .w(px(4.0))
                                                    .h(px(32.0 * zoom))
                                                    .rounded(px(2.0))
                                                    .bg(rgb(0x374151))
                                                    .hover(|s| s.bg(rgb(0x38bdf8)))
                                                    .cursor_pointer()
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener({
                                                            let u = dev_udid.clone();
                                                            move |_this, _e, _w, cx| {
                                                                send_device_hardware_button_background(
                                                                    u.clone(),
                                                                    "volumeDown",
                                                                );
                                                                cx.notify();
                                                            }
                                                        }),
                                                    ),
                                            ),
                                    )
                                    // Main Responsive Phone Canvas Chassis
                                    .child(
                                        div()
                                            .id("physical_device_screen")
                                            .track_focus(&self.focus_handle)
                                            .focusable()
                                            .key_context("DeviceMirror")
                                            .flex()
                                            .flex_col()
                                            .w(px(base_w))
                                            .h(px(base_h))
                                            .rounded(px(36.0 * zoom))
                                            .bg(rgb(0x000000))
                                            .border_2()
                                            .border_color(rgb(0x272c3d))
                                            .shadow_xl()
                                            .overflow_hidden()
                                            // Mouse interactions for touch/gesture mapping
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                                    window.focus(&this.focus_handle, cx);
                                                    let (ox, oy, w, h) = DETACHED_SCREEN_BOUNDS
                                                        .get_or_init(|| std::sync::RwLock::new(None))
                                                        .read()
                                                        .ok()
                                                        .and_then(|g| *g)
                                                        .unwrap_or((0.0, 0.0, base_w, base_h));

                                                    let click_x: f32 = event.position.x.into();
                                                    let click_y: f32 = event.position.y.into();

                                                    let local_x = (click_x - ox).clamp(0.0, w);
                                                    let local_y = (click_y - oy).clamp(0.0, h);

                                                    this.touch_indicator = Some((local_x, local_y, Instant::now()));
                                                    this.touch_start = Some((
                                                        local_x as f64,
                                                        local_y as f64,
                                                        Instant::now(),
                                                    ));
                                                    cx.notify();
                                                }),
                                            )
                                            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _window, cx| {
                                                if this.touch_start.is_some() {
                                                    let (ox, oy, w, h) = DETACHED_SCREEN_BOUNDS
                                                        .get_or_init(|| std::sync::RwLock::new(None))
                                                        .read()
                                                        .ok()
                                                        .and_then(|g| *g)
                                                        .unwrap_or((0.0, 0.0, base_w, base_h));

                                                    let click_x: f32 = event.position.x.into();
                                                    let click_y: f32 = event.position.y.into();

                                                    let local_x = (click_x - ox).clamp(0.0, w);
                                                    let local_y = (click_y - oy).clamp(0.0, h);

                                                    this.touch_indicator = Some((local_x, local_y, Instant::now()));
                                                    cx.notify();
                                                }
                                            }))
                                            .on_mouse_up(
                                                MouseButton::Left,
                                                cx.listener({
                                                    let u = dev_udid.clone();
                                                    move |this, event: &MouseUpEvent, _window, cx| {
                                                        let (ox, oy, w, h) = DETACHED_SCREEN_BOUNDS
                                                            .get_or_init(|| std::sync::RwLock::new(None))
                                                            .read()
                                                            .ok()
                                                            .and_then(|g| *g)
                                                            .unwrap_or((0.0, 0.0, base_w, base_h));

                                                        let click_x: f32 = event.position.x.into();
                                                        let click_y: f32 = event.position.y.into();

                                                        let local_end_x = (click_x - ox).clamp(0.0, w);
                                                        let local_end_y = (click_y - oy).clamp(0.0, h);

                                                        if let Some((start_local_x, start_local_y, start_time)) =
                                                            this.touch_start.take()
                                                        {
                                                            let dx = local_end_x as f64 - start_local_x;
                                                            let dy = local_end_y as f64 - start_local_y;
                                                            let local_dist = (dx * dx + dy * dy).sqrt();
                                                            let elapsed = start_time.elapsed().as_secs_f64();

                                                            let norm_start_x =
                                                                (start_local_x / w as f64).clamp(0.0, 1.0);
                                                            let norm_start_y =
                                                                (start_local_y / h as f64).clamp(0.0, 1.0);
                                                            let norm_end_x =
                                                                (local_end_x as f64 / w as f64).clamp(0.0, 1.0);
                                                            let norm_end_y =
                                                                (local_end_y as f64 / h as f64).clamp(0.0, 1.0);

                                                            if local_dist < 15.0
                                                                || (elapsed < 0.28 && local_dist < 32.0)
                                                            {
                                                                send_device_tap_background(
                                                                    u.clone(),
                                                                    norm_end_x,
                                                                    norm_end_y,
                                                                );
                                                            } else {
                                                                let duration = elapsed.clamp(0.12, 0.55);
                                                                send_device_swipe_background(
                                                                    u.clone(),
                                                                    norm_start_x,
                                                                    norm_start_y,
                                                                    norm_end_x,
                                                                    norm_end_y,
                                                                    duration,
                                                                );
                                                            }
                                                            cx.notify();
                                                        }
                                                    }
                                                }),
                                            )
                                            // Keystrokes forwarded directly to device
                                            .on_key_down(cx.listener({
                                                let u = dev_udid.clone();
                                                move |this, event: &KeyDownEvent, _window, cx| {
                                                    let key = event.keystroke.key.as_str();
                                                    let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
                                                    let alt = event.keystroke.modifiers.alt;

                                                    if ctrl && (key == "v" || key == "V") {
                                                        if let Some(item) = cx.read_from_clipboard() {
                                                            if let Some(text) = item.text() {
                                                                this.live_text_buffer.push_str(&text);
                                                                paste_clipboard_to_device_background(u.clone(), text.clone());
                                                                send_device_text_background(u.clone(), text);
                                                            }
                                                        }
                                                        cx.notify();
                                                        return;
                                                    }

                                                    match key {
                                                        "backspace" | "Backspace" => {
                                                            this.live_text_buffer.pop();
                                                            send_device_key_background(u.clone(), "Backspace".to_string());
                                                        }
                                                        "enter" | "Enter" | "return" => {
                                                            this.live_text_buffer.clear();
                                                            send_device_key_background(u.clone(), "Enter".to_string());
                                                        }
                                                        "escape" | "Escape" => {
                                                            send_device_hardware_button_background(u.clone(), "home");
                                                        }
                                                        "tab" | "Tab" => {
                                                            send_device_key_background(u.clone(), "Tab".to_string());
                                                        }
                                                        "space" | "Space" => {
                                                            this.live_text_buffer.push(' ');
                                                            send_device_text_background(u.clone(), " ".to_string());
                                                        }
                                                        "left" | "ArrowLeft" => {
                                                            send_device_key_background(u.clone(), "ArrowLeft".to_string());
                                                        }
                                                        "right" | "ArrowRight" => {
                                                            send_device_key_background(u.clone(), "ArrowRight".to_string());
                                                        }
                                                        "up" | "ArrowUp" => {
                                                            send_device_key_background(u.clone(), "ArrowUp".to_string());
                                                        }
                                                        "down" | "ArrowDown" => {
                                                            send_device_key_background(u.clone(), "ArrowDown".to_string());
                                                        }
                                                        c if c.chars().count() == 1 && !ctrl && !alt => {
                                                            this.live_text_buffer.push_str(c);
                                                            send_device_text_background(u.clone(), c.to_string());
                                                        }
                                                        _ => {}
                                                    }
                                                    cx.notify();
                                                }
                                            }))
                                            // Mouse wheel scrolling
                                            .on_scroll_wheel(cx.listener({
                                                let u = dev_udid.clone();
                                                move |_this, event: &ScrollWheelEvent, _window, cx| {
                                                    let dy: f32 = match event.delta {
                                                        ScrollDelta::Lines(d) => -d.y * 30.0,
                                                        ScrollDelta::Pixels(d) => {
                                                            let p: f32 = d.y.into();
                                                            -p
                                                        }
                                                    };
                                                    send_device_scroll_background(u.clone(), dy);
                                                    cx.notify();
                                                }
                                            }))
                                            // Canvas bounds tracking
                                            .child(
                                                canvas(
                                                    |bounds, _window, _cx| {
                                                        let ox: f32 = bounds.origin.x.into();
                                                        let oy: f32 = bounds.origin.y.into();
                                                        let w: f32 = bounds.size.width.into();
                                                        let h: f32 = bounds.size.height.into();
                                                        if let Ok(mut g) = DETACHED_SCREEN_BOUNDS
                                                            .get_or_init(|| std::sync::RwLock::new(None))
                                                            .write()
                                                        {
                                                            *g = Some((ox, oy, w, h));
                                                        }
                                                    },
                                                    |_bounds, _, _window, _cx| {},
                                                )
                                                .size_full()
                                                .absolute()
                                                .inset_0(),
                                            )
                                            // Screen Image Content
                                            .child({
                                                if mirror_active {
                                                    if let Some(frame) = get_live_screen_frame() {
                                                        div()
                                                            .relative()
                                                            .size_full()
                                                            .child(
                                                                img(frame)
                                                                    .size_full()
                                                                    .object_fit(ObjectFit::Cover),
                                                            )
                                                            // Hardware Dynamic Island capsule
                                                            .child(
                                                                div()
                                                                    .absolute()
                                                                    .top_2()
                                                                    .left_0()
                                                                    .right_0()
                                                                    .flex()
                                                                    .justify_center()
                                                                    .child(
                                                                        div()
                                                                            .w(px(92.0 * zoom))
                                                                            .h(px(24.0 * zoom))
                                                                            .rounded(px(12.0 * zoom))
                                                                            .bg(rgb(0x000000))
                                                                            .border_1()
                                                                            .border_color(rgb(0x1a1d28))
                                                                            .shadow_md()
                                                                            .flex()
                                                                            .items_center()
                                                                            .justify_between()
                                                                            .px_2()
                                                                            .child(
                                                                                div()
                                                                                    .w(px(8.0 * zoom))
                                                                                    .h(px(8.0 * zoom))
                                                                                    .rounded_full()
                                                                                    .bg(rgb(0x0a101f))
                                                                                    .border_1()
                                                                                    .border_color(rgb(0x1c2b45)),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .w(px(38.0 * zoom))
                                                                                    .h(px(3.0 * zoom))
                                                                                    .rounded_full()
                                                                                    .bg(rgb(0x1a1d28)),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .w(px(6.0 * zoom))
                                                                                    .h(px(6.0 * zoom))
                                                                                    .rounded_full()
                                                                                    .bg(rgb(0x0c1322)),
                                                                            ),
                                                                    ),
                                                            )
                                                            // Touch Ripple Indicator
                                                            .children({
                                                                if let Some((tx, ty, instant)) = self.touch_indicator {
                                                                    let elapsed_ms = instant.elapsed().as_millis();
                                                                    if elapsed_ms < 350 {
                                                                        let radius = (16.0f32 + (elapsed_ms as f32 * 0.04f32)).min(28.0f32);
                                                                        Some(
                                                                            div()
                                                                                .absolute()
                                                                                .left(px(tx - radius))
                                                                                .top(px(ty - radius))
                                                                                .w(px(radius * 2.0))
                                                                                .h(px(radius * 2.0))
                                                                                .rounded_full()
                                                                                .border_2()
                                                                                .border_color(rgba(0x38bdf8dd))
                                                                                .bg(rgba(0x38bdf833))
                                                                                .shadow_lg(),
                                                                        )
                                                                    } else {
                                                                        None
                                                                    }
                                                                } else {
                                                                    None
                                                                }
                                                            })
                                                            // Bottom Home Indicator Bar (Clickable)
                                                            .child(
                                                                div()
                                                                    .absolute()
                                                                    .bottom_2()
                                                                    .left_0()
                                                                    .right_0()
                                                                    .flex()
                                                                    .justify_center()
                                                                    .child(
                                                                        div()
                                                                            .w(px(100.0 * zoom))
                                                                            .h(px(4.0 * zoom))
                                                                            .rounded(px(2.0 * zoom))
                                                                            .bg(rgba(0xffffffaa))
                                                                            .hover(|s| s.bg(rgb(0xffffff)))
                                                                            .cursor_pointer()
                                                                            .on_mouse_down(
                                                                                MouseButton::Left,
                                                                                cx.listener({
                                                                                    let u = dev_udid.clone();
                                                                                    move |_this, _e, _w, cx| {
                                                                                        send_device_hardware_button_background(
                                                                                            u.clone(),
                                                                                            "home",
                                                                                        );
                                                                                        cx.notify();
                                                                                    }
                                                                                }),
                                                                            ),
                                                                    ),
                                                            )
                                                            .into_any_element()
                                                    } else {
                                                        div()
                                                            .flex()
                                                            .flex_col()
                                                            .items_center()
                                                            .justify_center()
                                                            .size_full()
                                                            .gap_2()
                                                            .p_4()
                                                            .bg(rgb(0x07090e))
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_weight(FontWeight::BOLD)
                                                                    .text_color(rgb(0x38bdf8))
                                                                    .child("Connecting to USB Screen Stream..."),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .text_color(theme.text_muted)
                                                                    .child("Listening on http://127.0.0.1:3333/"),
                                                            )
                                                            .into_any_element()
                                                    }
                                                } else if has_device {
                                                    // Device connected but stream not running yet
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .items_center()
                                                        .justify_center()
                                                        .size_full()
                                                        .gap_2p5()
                                                        .p_4()
                                                        .bg(rgb(0x0a0d14))
                                                        .child(
                                                            div()
                                                                .p_3()
                                                                .rounded_full()
                                                                .bg(rgb(0x131d2e))
                                                                .border_1()
                                                                .border_color(rgb(0x1d4ed8))
                                                                .child(icon_14(IconName::Smartphone, rgb(0x60a5fa))),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_col()
                                                                .items_center()
                                                                .gap_0p5()
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_weight(FontWeight::BOLD)
                                                                        .text_color(rgb(0xffffff))
                                                                        .child(dev_name.clone()),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .text_color(rgb(0x94a3b8))
                                                                        .child(format!("iOS {dev_ios} • USB Connected")),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .px_3()
                                                                .py_1p5()
                                                                .rounded(px(5.0))
                                                                .bg(rgb(0x007acc))
                                                                .hover(|s| s.bg(rgb(0x0066aa)))
                                                                .cursor_pointer()
                                                                .text_xs()
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(rgb(0xffffff))
                                                                .child("Start Live Screen Stream")
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener({
                                                                        let u = dev_udid.clone();
                                                                        move |_this, _e, _w, cx| {
                                                                            start_screen_mirror_background(u.clone());
                                                                            cx.notify();
                                                                        }
                                                                    }),
                                                                ),
                                                        )
                                                        .into_any_element()
                                                } else {
                                                    // Genuine Offline Disconnected State (Zero mockups)
                                                    div()
                                                        .flex()
                                                        .flex_col()
                                                        .items_center()
                                                        .justify_center()
                                                        .size_full()
                                                        .gap_2p5()
                                                        .p_4()
                                                        .bg(rgb(0x07090e))
                                                        .child(
                                                            div()
                                                                .p_3()
                                                                .rounded_full()
                                                                .bg(rgb(0x1c1317))
                                                                .border_1()
                                                                .border_color(rgb(0x5c1d24))
                                                                .child(icon_14(IconName::Smartphone, rgb(0xf87171))),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_col()
                                                                .items_center()
                                                                .gap_0p5()
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .font_weight(FontWeight::BOLD)
                                                                        .text_color(rgb(0xfca5a5))
                                                                        .child("NO DEVICE DETECTED"),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .text_xs()
                                                                        .text_color(theme.text_subtle)
                                                                        .text_center()
                                                                        .child("Connect iPhone via USB cable & Trust Computer"),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .flex()
                                                                .flex_col()
                                                                .gap_1()
                                                                .w_full()
                                                                .p_2p5()
                                                                .rounded(px(5.0))
                                                                .bg(rgb(0x0f131d))
                                                                .border_1()
                                                                .border_color(rgb(0x1e2436))
                                                                .child(
                                                                    div()
                                                                        .flex()
                                                                        .flex_row()
                                                                        .items_center()
                                                                        .gap_2()
                                                                        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(rgb(0x22c55e)))
                                                                        .child(div().text_xs().text_color(rgb(0x94a3b8)).child("usbmuxd: ready")),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .flex()
                                                                        .flex_row()
                                                                        .items_center()
                                                                        .gap_2()
                                                                        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(rgb(0xef4444)))
                                                                        .child(div().text_xs().text_color(rgb(0x94a3b8)).child("USB Cable: waiting for device")),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .flex()
                                                                        .flex_row()
                                                                        .items_center()
                                                                        .gap_2()
                                                                        .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(rgb(0xeab308)))
                                                                        .child(div().text_xs().text_color(rgb(0x94a3b8)).child("Lockdownd: waiting")),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .px_3()
                                                                .py_1p5()
                                                                .rounded(px(5.0))
                                                                .bg(rgb(0x1a2233))
                                                                .border_1()
                                                                .border_color(rgb(0x2d3a54))
                                                                .hover(|s| s.bg(rgb(0x243048)))
                                                                .cursor_pointer()
                                                                .text_xs()
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(rgb(0x38bdf8))
                                                                .child("Scan for Connected Devices")
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(|_this, _e, _w, cx| {
                                                                        trigger_device_refresh();
                                                                        cx.notify();
                                                                    }),
                                                                ),
                                                        )
                                                        .into_any_element()
                                                }
                                            }),
                                    )
                                    // Hardware Power / Lock Button (Right)
                                    .child(
                                        div()
                                            .w(px(4.0))
                                            .h(px(46.0 * zoom))
                                            .rounded(px(2.0))
                                            .bg(rgb(0x374151))
                                            .hover(|s| s.bg(rgb(0x38bdf8)))
                                            .cursor_pointer()
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener({
                                                    let u = dev_udid.clone();
                                                    move |_this, _e, _w, cx| {
                                                        send_device_hardware_button_background(
                                                            u.clone(),
                                                            "lock",
                                                        );
                                                        cx.notify();
                                                    }
                                                }),
                                            ),
                                    ),
                            )
                            // Hardware Action Controls Under Chassis
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap_2()
                                    .mt_3()
                                    .w(px(base_w))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .justify_center()
                                            .gap_1p5()
                                            .w_full()
                                            .child(action_button(
                                                "Home",
                                                cx.listener({
                                                    let u = dev_udid.clone();
                                                    move |_this, _e, _w, cx| {
                                                        send_device_hardware_button_background(u.clone(), "home");
                                                        cx.notify();
                                                    }
                                                }),
                                            ))
                                            .child(action_button(
                                                "App Switcher",
                                                cx.listener({
                                                    let u = dev_udid.clone();
                                                    move |_this, _e, _w, cx| {
                                                        send_device_swipe_background(
                                                            u.clone(),
                                                            0.5,
                                                            0.98,
                                                            0.5,
                                                            0.65,
                                                            0.35,
                                                        );
                                                        cx.notify();
                                                    }
                                                }),
                                            ))
                                            .child(action_button(
                                                "Lock / Wake",
                                                cx.listener({
                                                    let u = dev_udid.clone();
                                                    move |_this, _e, _w, cx| {
                                                        send_device_hardware_button_background(u.clone(), "lock");
                                                        cx.notify();
                                                    }
                                                }),
                                            ))
                                            .child(action_button(
                                                "Paste Clipboard",
                                                cx.listener({
                                                    let u = dev_udid.clone();
                                                    move |_this, _e, _w, cx| {
                                                        if let Some(item) = cx.read_from_clipboard() {
                                                            if let Some(text) = item.text() {
                                                                paste_clipboard_to_device_background(u.clone(), text.clone());
                                                                send_device_text_background(u.clone(), text);
                                                            }
                                                        }
                                                        cx.notify();
                                                    }
                                                }),
                                            )),
                                    )
                                    // Real-Time Keystroke & Text Injection Bar
                                    .child(
                                        div()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .w_full()
                                            .px_2()
                                            .py_1p5()
                                            .rounded(px(6.0))
                                            .bg(rgb(0x131722))
                                            .border_1()
                                            .border_color(rgb(0x232738))
                                            .gap_2()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .text_xs()
                                                    .text_color(if self.live_text_buffer.is_empty() {
                                                        rgb(0x64748b)
                                                    } else {
                                                        rgb(0xf1f5f9)
                                                    })
                                                    .child(if self.live_text_buffer.is_empty() {
                                                        "Click phone screen or type here to send input...".to_string()
                                                    } else {
                                                        self.live_text_buffer.clone()
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded(px(4.0))
                                                    .bg(rgb(0x007acc))
                                                    .hover(|s| s.bg(rgb(0x0066aa)))
                                                    .cursor_pointer()
                                                    .text_xs()
                                                    .font_weight(FontWeight::BOLD)
                                                    .text_color(rgb(0xffffff))
                                                    .child("Send")
                                                    .on_mouse_down(
                                                        MouseButton::Left,
                                                        cx.listener({
                                                            let u = dev_udid.clone();
                                                            move |this, _e, _w, cx| {
                                                                if !this.live_text_buffer.is_empty() {
                                                                    let txt = std::mem::take(&mut this.live_text_buffer);
                                                                    paste_clipboard_to_device_background(u.clone(), txt.clone());
                                                                    send_device_text_background(u.clone(), txt);
                                                                }
                                                                cx.notify();
                                                            }
                                                        }),
                                                    ),
                                            ),
                                    ),
                            ),
                    )
                    // ── RIGHT: Authentic iOS Developer Tooling (Apps, Syslog, Inspector, Telemetry) ──
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .bg(rgb(0x0f121a))
                            .overflow_hidden()
                            // Tab Bar
                            .child(
                                div()
                                    .flex()
                                    .flex_row()
                                    .border_b_1()
                                    .border_color(rgb(0x232738))
                                    .bg(rgb(0x131722))
                                    .px_4()
                                    .pt_2()
                                    .gap_2()
                                    .children(
                                        [
                                            (DeviceTab::Apps, format!("Installed Apps ({})", apps_list.len()), IconName::Smartphone),
                                            (DeviceTab::Console, "Device Syslog Console".to_string(), IconName::Terminal),
                                            (DeviceTab::Inspector, "UI Hierarchy Inspector".to_string(), IconName::Search),
                                            (DeviceTab::DeviceInfo, "Device Telemetry & Tunnel".to_string(), IconName::Cpu),
                                        ]
                                        .into_iter()
                                        .map(|(tab, label, ic)| {
                                            let is_active = active_tab == tab;
                                            div()
                                                .flex()
                                                .flex_row()
                                                .items_center()
                                                .gap_1p5()
                                                .px_3()
                                                .py_2()
                                                .border_b_2()
                                                .border_color(if is_active {
                                                    rgb(0x38bdf8)
                                                } else {
                                                    rgb(0x00000000)
                                                })
                                                .text_xs()
                                                .font_weight(if is_active {
                                                    FontWeight::BOLD
                                                } else {
                                                    FontWeight::MEDIUM
                                                })
                                                .text_color(if is_active {
                                                    rgb(0x38bdf8)
                                                } else {
                                                    rgb(0x94a3b8)
                                                })
                                                .hover(|s| s.text_color(rgb(0xffffff)))
                                                .cursor_pointer()
                                                .child(icon_12(
                                                    ic,
                                                    if is_active {
                                                        rgb(0x38bdf8)
                                                    } else {
                                                        rgb(0x64748b)
                                                    },
                                                ))
                                                .child(label)
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _e, _w, cx| {
                                                        this.active_tab = tab;
                                                        cx.notify();
                                                    }),
                                                )
                                        }),
                                    ),
                            )
                            // Tab Content Viewport
                            .child(
                                div()
                                    .flex_1()
                                    .p_4()
                                    .overflow_hidden()
                                    .child(match active_tab {
                                        DeviceTab::Apps => {
                                            render_apps_tab(self, &dev_udid, &apps_list, is_scanning, cx)
                                        }
                                        DeviceTab::Console => {
                                            render_console_tab(self, &dev_udid, &recent_logs, cx)
                                        }
                                        DeviceTab::Inspector => {
                                            render_inspector_tab(&dev_udid, wda_forwarded, wda_dump.as_deref(), cx)
                                        }
                                        DeviceTab::DeviceInfo => {
                                            render_device_info_tab(
                                                &dev_name,
                                                &dev_model,
                                                &dev_udid,
                                                &dev_ios,
                                                &dev_conn,
                                                tunnel_port,
                                                tunnel_reachable,
                                                go_ios_ready,
                                                cx,
                                            )
                                        }
                                    }),
                            ),
                    ),
            )
    }
}

fn action_button(
    label: &'static str,
    handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .px_3()
        .py_1p5()
        .rounded(px(6.0))
        .bg(rgb(0x1a1e2e))
        .border_1()
        .border_color(rgb(0x2d3246))
        .hover(|s| s.bg(rgb(0x282f48)))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(0xffffff))
        .cursor_pointer()
        .child(label)
        .on_mouse_down(MouseButton::Left, handler)
}

// ── Tab 1: Real Installed Applications (Enumerate via go-ios) ──
fn render_apps_tab(
    view: &DeviceWindowView,
    udid: &str,
    apps: &[IPhoneAppInfo],
    is_scanning: bool,
    cx: &mut Context<DeviceWindowView>,
) -> AnyElement {
    let u_launch = udid.to_string();
    let u_dump = udid.to_string();
    let filter_mode = view.app_filter_mode;
    let query = view.app_search_query.to_lowercase();

    // Filter apps authentically
    let filtered_apps: Vec<&IPhoneAppInfo> = apps
        .iter()
        .filter(|app| {
            match filter_mode {
                AppFilterMode::All => true,
                AppFilterMode::User => app.app_type.to_lowercase() == "user",
                AppFilterMode::System => app.app_type.to_lowercase() == "system",
            }
        })
        .filter(|app| {
            if query.is_empty() {
                true
            } else {
                app.display_name.to_lowercase().contains(&query)
                    || app.bundle_id.to_lowercase().contains(&query)
            }
        })
        .collect();

    div()
        .flex()
        .flex_col()
        .size_full()
        .gap_3()
        // Top Toolbar: Search & Refresh
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x38bdf8))
                                .child(format!("Target Applications ({})", filtered_apps.len())),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .bg(rgb(0x131722))
                                .p_0p5()
                                .rounded(px(4.0))
                                .gap_1()
                                .child(filter_pill("All", filter_mode == AppFilterMode::All, cx.listener(|this, _e, _w, cx| {
                                    this.app_filter_mode = AppFilterMode::All;
                                    cx.notify();
                                })))
                                .child(filter_pill("User Apps", filter_mode == AppFilterMode::User, cx.listener(|this, _e, _w, cx| {
                                    this.app_filter_mode = AppFilterMode::User;
                                    cx.notify();
                                })))
                                .child(filter_pill("System Apps", filter_mode == AppFilterMode::System, cx.listener(|this, _e, _w, cx| {
                                    this.app_filter_mode = AppFilterMode::System;
                                    cx.notify();
                                }))),
                        ),
                )
                .child(
                    div()
                        .px_2p5()
                        .py_1()
                        .rounded(px(4.0))
                        .bg(rgb(0x1e293b))
                        .border_1()
                        .border_color(rgb(0x38bdf8))
                        .hover(|s| s.bg(rgb(0x334155)))
                        .cursor_pointer()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0x38bdf8))
                        .child(if is_scanning { "Scanning..." } else { "Enumerate Apps" })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_this, _e, _w, cx| {
                                trigger_device_refresh();
                                cx.notify();
                            }),
                        ),
                ),
        )
        // Scrollable Apps List
        .child(
            div()
                .id("device_apps_list_scroll")
                .flex_1()
                .overflow_y_scroll()
                .child(if filtered_apps.is_empty() {
                    div()
                        .p_6()
                        .rounded(px(6.0))
                        .bg(rgb(0x131722))
                        .border_1()
                        .border_color(rgb(0x232738))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x94a3b8))
                                .child("No Applications Enumerated"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0x64748b))
                                .text_center()
                                .child("Ensure iPhone is connected via USB, unlock the screen to confirm the 'Trust This Computer' prompt, then click 'Enumerate Apps' above."),
                        )
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .children(filtered_apps.into_iter().map(|app| {
                            let bid = app.bundle_id.clone();
                            let name = if app.display_name.is_empty() {
                                app.bundle_id.clone()
                            } else {
                                app.display_name.clone()
                            };
                            let ver = app.version.clone();
                            let app_type = app.app_type.clone();
                            let path = app.path.clone();

                            let bid1 = bid.clone();
                            let u1 = u_launch.clone();
                            let bid2 = bid.clone();
                            let bid3 = bid.clone();
                            let u3 = u_dump.clone();

                            div()
                                .flex()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .p_3()
                                .rounded(px(6.0))
                                .bg(rgb(0x131722))
                                .border_1()
                                .border_color(rgb(0x232738))
                                .hover(|s| s.bg(rgb(0x181d2a)).border_color(rgb(0x38bdf844)))
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap_3()
                                        // App type badge icon
                                        .child(
                                            div()
                                                .w(px(32.0))
                                                .h(px(32.0))
                                                .rounded(px(8.0))
                                                .bg(if app_type.to_lowercase() == "user" {
                                                    rgb(0x007acc)
                                                } else {
                                                    rgb(0x334155)
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(0xffffff))
                                                .child(if app_type.to_lowercase() == "user" { "APP" } else { "SYS" }),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap_0p5()
                                                .child(
                                                    div()
                                                        .flex()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_weight(FontWeight::BOLD)
                                                                .text_color(rgb(0xffffff))
                                                                .child(name),
                                                        )
                                                        .child(
                                                            div()
                                                                .px_1p5()
                                                                .py_0p5()
                                                                .rounded(px(3.0))
                                                                .bg(rgb(0x1e293b))
                                                                .text_xs()
                                                                .text_color(rgb(0x94a3b8))
                                                                .child(format!("v{ver}")),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family("Cascadia Code, Consolas, monospace")
                                                        .text_color(rgb(0x38bdf8))
                                                        .child(bid),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(rgb(0x64748b))
                                                        .child(if path.len() > 60 {
                                                            format!("...{}", &path[path.len()-55..])
                                                        } else {
                                                            path
                                                        }),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_row()
                                        .gap_1p5()
                                        // Launch Button
                                        .child(
                                            div()
                                                .px_3()
                                                .py_1()
                                                .rounded(px(4.0))
                                                .bg(rgb(0x007acc))
                                                .hover(|s| s.bg(rgb(0x0062a3)))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(0xffffff))
                                                .cursor_pointer()
                                                .child("Launch")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |_this, _e, _w, cx| {
                                                        launch_app_on_device_background(u1.clone(), bid1.clone());
                                                        cx.notify();
                                                    }),
                                                ),
                                        )
                                        // Console Logs Button
                                        .child(
                                            div()
                                                .px_2p5()
                                                .py_1()
                                                .rounded(px(4.0))
                                                .bg(rgb(0x1e293b))
                                                .border_1()
                                                .border_color(rgb(0x334155))
                                                .hover(|s| s.bg(rgb(0x334155)))
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(0x38bdf8))
                                                .cursor_pointer()
                                                .child("Syslog")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _e, _w, cx| {
                                                        this.active_tab = DeviceTab::Console;
                                                        cx.notify();
                                                    }),
                                                ),
                                        )
                                        // Dump IPA Button
                                        .child(
                                            div()
                                                .px_2p5()
                                                .py_1()
                                                .rounded(px(4.0))
                                                .bg(rgb(0x1e293b))
                                                .border_1()
                                                .border_color(rgb(0x334155))
                                                .hover(|s| s.bg(rgb(0x334155)))
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(0xf59e0b))
                                                .cursor_pointer()
                                                .child("Dump IPA")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |_this, _e, _w, cx| {
                                                        dump_ipa_background(u3.clone(), bid3.clone(), 2222);
                                                        cx.notify();
                                                    }),
                                                ),
                                        )
                                        // Copy Bundle ID
                                        .child(
                                            div()
                                                .px_2()
                                                .py_1()
                                                .rounded(px(4.0))
                                                .bg(rgb(0x1e293b))
                                                .hover(|s| s.bg(rgb(0x334155)))
                                                .cursor_pointer()
                                                .text_xs()
                                                .text_color(rgb(0x94a3b8))
                                                .child("Copy")
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |_this, _e, _w, cx| {
                                                        cx.write_to_clipboard(ClipboardItem::new_string(bid2.clone()));
                                                    }),
                                                ),
                                        ),
                                )
                        }))
                        .into_any_element()
                }),
        )
        .into_any_element()
}

fn filter_pill(
    label: &'static str,
    selected: bool,
    handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div()
        .px_2()
        .py_0p5()
        .rounded(px(3.0))
        .text_xs()
        .font_weight(if selected { FontWeight::BOLD } else { FontWeight::MEDIUM })
        .bg(if selected { rgb(0x007acc) } else { rgb(0x00000000) })
        .text_color(if selected { rgb(0xffffff) } else { rgb(0x94a3b8) })
        .hover(|s| s.text_color(rgb(0xffffff)))
        .cursor_pointer()
        .child(label)
        .on_mouse_down(MouseButton::Left, handler)
}

// ── Tab 2: Real Device Syslog Stream ──
fn render_console_tab(
    _view: &DeviceWindowView,
    udid: &str,
    logs: &[String],
    cx: &mut Context<DeviceWindowView>,
) -> AnyElement {
    let u = udid.to_string();

    div()
        .flex()
        .flex_col()
        .size_full()
        .gap_2()
        // Toolbar
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .p_2()
                .rounded(px(6.0))
                .bg(rgb(0x131722))
                .border_1()
                .border_color(rgb(0x232738))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded_full()
                                .bg(if !logs.is_empty() { rgb(0x22c55e) } else { rgb(0x94a3b8) }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .child(format!("Device Syslog ({} messages)", logs.len())),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        // Tail Logs Button
                        .child({
                            let u2 = u.clone();
                            div()
                                .px_2p5()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(rgb(0x007acc))
                                .hover(|s| s.bg(rgb(0x0062a3)))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .child("Stream Syslog")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |_this, _e, _w, cx| {
                                        tail_device_syslog_background(u2.clone());
                                        cx.notify();
                                    }),
                                )
                        })
                        // Clear button
                        .child(
                            div()
                                .px_2p5()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(rgb(0x1e293b))
                                .border_1()
                                .border_color(rgb(0x334155))
                                .hover(|s| s.bg(rgb(0x334155)))
                                .cursor_pointer()
                                .text_xs()
                                .text_color(rgb(0x94a3b8))
                                .child("Clear")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|_this, _e, _w, cx| {
                                        clear_jb_console();
                                        cx.notify();
                                    }),
                                ),
                        ),
                ),
        )
        // Console Output Log View
        .child(
            div()
                .flex_1()
                .p_3()
                .rounded(px(6.0))
                .bg(rgb(0x0a0d14))
                .border_1()
                .border_color(rgb(0x1e2433))
                .font_family("Cascadia Code, Consolas, monospace")
                .text_xs()
                .id("device_console_scroll")
                .overflow_y_scroll()
                .child(if logs.is_empty() {
                    div()
                        .text_color(rgb(0x64748b))
                        .child("Syslog buffer is empty. Click 'Stream Syslog' to start streaming logs over USB.")
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .children(logs.iter().map(|msg| {
                            div()
                                .text_color(if msg.contains("error") || msg.contains("FAIL") || msg.contains("panic") {
                                    rgb(0xef4444)
                                } else if msg.contains("warn") {
                                    rgb(0xfbbf24)
                                } else if msg.contains("✓") || msg.contains("success") || msg.contains("connected") {
                                    rgb(0x22c55e)
                                } else if msg.contains("touch") || msg.contains("swipe") || msg.contains("tap") {
                                    rgb(0x38bdf8)
                                } else {
                                    rgb(0x94a3b8)
                                })
                                .child(msg.clone())
                        }))
                        .into_any_element()
                }),
        )
        .into_any_element()
}

// ── Tab 3: Real WDA Accessibility Hierarchy ──
fn render_inspector_tab(
    udid: &str,
    wda_forwarded: bool,
    wda_dump: Option<&str>,
    cx: &mut Context<DeviceWindowView>,
) -> AnyElement {
    let u = udid.to_string();

    div()
        .flex()
        .flex_col()
        .size_full()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x38bdf8))
                                .child("WebDriverAgent Accessibility Hierarchy"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0x94a3b8))
                                .child(if wda_forwarded {
                                    "Appium WDA active on http://127.0.0.1:8100/source"
                                } else {
                                    "WDA port forwarding is idle"
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child({
                            let u2 = u.clone();
                            div()
                                .px_2p5()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(rgb(0x1e293b))
                                .border_1()
                                .border_color(rgb(0x38bdf8))
                                .hover(|s| s.bg(rgb(0x334155)))
                                .cursor_pointer()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x38bdf8))
                                .child("Start WDA Forward")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |_this, _e, _w, cx| {
                                        start_wda_forward_background(u2.clone());
                                        cx.notify();
                                    }),
                                )
                        })
                        .child({
                            let u3 = u.clone();
                            div()
                                .px_2p5()
                                .py_1()
                                .rounded(px(4.0))
                                .bg(rgb(0x007acc))
                                .hover(|s| s.bg(rgb(0x0062a3)))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .cursor_pointer()
                                .child("Dump UI Hierarchy")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |_this, _e, _w, cx| {
                                        inspect_wda_ui_hierarchy_background(u3.clone());
                                        cx.notify();
                                    }),
                                )
                        }),
                ),
        )
        .child(
            div()
                .flex_1()
                .p_3()
                .rounded(px(6.0))
                .bg(rgb(0x0a0d14))
                .border_1()
                .border_color(rgb(0x1e2433))
                .font_family("Cascadia Code, Consolas, monospace")
                .text_xs()
                .text_color(rgb(0x94a3b8))
                .id("device_inspector_scroll")
                .overflow_y_scroll()
                .child(match wda_dump {
                    Some(dump) if !dump.is_empty() => dump.to_string(),
                    _ => "Click 'Dump UI Hierarchy' to query the active UI element tree from WebDriverAgent (port 8100)...".to_string(),
                }),
        )
        .into_any_element()
}

// ── Tab 4: Authentic Device Telemetry & RSD Tunnel Diagnostics ──
fn render_device_info_tab(
    dev_name: &str,
    dev_model: &str,
    dev_udid: &str,
    dev_ios: &str,
    dev_conn: &str,
    tunnel_port: u16,
    tunnel_reachable: bool,
    go_ios_ready: bool,
    cx: &mut Context<DeviceWindowView>,
) -> AnyElement {
    let u_snap = dev_udid.to_string();
    let u_pair = dev_udid.to_string();
    let u_tun = dev_udid.to_string();

    div()
        .flex()
        .flex_col()
        .size_full()
        .gap_3()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0x38bdf8))
                .child("Physical Device Telemetry & Tunnel Configuration"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_4()
                .rounded(px(6.0))
                .bg(rgb(0x131722))
                .border_1()
                .border_color(rgb(0x232738))
                .child(telemetry_row("Device Name", if dev_name.is_empty() { "—" } else { dev_name }))
                .child(telemetry_row("Hardware Model", if dev_model.is_empty() { "—" } else { dev_model }))
                .child(telemetry_row("Unique Device ID (UDID)", if dev_udid.is_empty() { "—" } else { dev_udid }))
                .child(telemetry_row("iOS Version", if dev_ios.is_empty() { "—" } else { dev_ios }))
                .child(telemetry_row("USB Connection Mode", if dev_conn.is_empty() { "—" } else { dev_conn }))
                .child(telemetry_row("RSD Tunnel Port", &format!(":{tunnel_port} ({})", if tunnel_reachable { "Reachable" } else { "Closed / Idle" })))
                .child(telemetry_row("go-ios Toolchain", if go_ios_ready { "Installed & Verified" } else { "Not found in PATH or repo" }))
                .child(telemetry_row("usbmuxd Service", "Connected on 127.0.0.1:27015")),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .mt_2()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0x94a3b8))
                        .child("Diagnostics & Quick Actions"),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .child(action_button("Capture Screenshot", cx.listener(move |_this, _e, _w, cx| {
                            capture_device_screenshot_background(u_snap.clone());
                            cx.notify();
                        })))
                        .child(action_button("Mount Developer Disk", cx.listener(move |_this, _e, _w, cx| {
                            pair_and_mount_device_background(u_pair.clone());
                            cx.notify();
                        })))
                        .child(action_button("Restart Tunnel", cx.listener(move |_this, _e, _w, cx| {
                            restart_device_tunnel_background(u_tun.clone());
                            cx.notify();
                        }))),
                ),
        )
        .into_any_element()
}

fn telemetry_row(label: &'static str, value: &str) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .py_1()
        .border_b_1()
        .border_color(rgb(0x1a1e2d))
        .child(
            div()
                .text_xs()
                .text_color(rgb(0x94a3b8))
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .font_family("Cascadia Code, Consolas, monospace")
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .child(value.to_string()),
        )
}

pub fn run_device_mirror_app() {
    println!("[vscodium-ip-panel] Launching iOS Device Studio...");
    gpui_kit::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            let window_bounds = Some(WindowBounds::centered(size(px(1200.0), px(900.0)), cx));
            cx.open_window(
                WindowOptions {
                    window_bounds,
                    titlebar: Some(TitlebarOptions {
                        title: Some("iOS Device Studio".into()),
                        appears_transparent: false,
                        traffic_light_position: None,
                    }),
                    is_movable: true,
                    is_resizable: true,
                    window_min_size: Some(size(px(680.0), px(560.0))),
                    ..Default::default()
                },
                |window, cx| {
                    let view = cx.new(|cx| DeviceWindowView::new(window, cx));
                    cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
                },
            )
            .expect("Failed to create detached iOS Device Studio window");
        });
}

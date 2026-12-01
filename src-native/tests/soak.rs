//! Headless memory-soak gate. Drives the app's real model/state code (no window)
//! in loops and fails if resident memory keeps growing after warm-up.
//!
//!   cargo test --release --test soak -- --nocapture          # short CI mode (~90 s)
//!   SOAK_MINUTES=30 cargo test --release --test soak -- --nocapture
//!   SOAK_SCENARIOS=a,c ...                                    # subset of a,a2,b,c,d,e,f
//!
//! Scenarios: (a) edit+undo churn (a2: big-paste churn), (b) terminal flood, (c) agent-chat stream,
//! (d) device frame replacement, (e) search + quick-open over a generated repo,
//! (f) file-watcher churn: bursts of writes/creates/deletes, watcher restarts, tab reloads.
//! One `#[test]` runs them sequentially so RSS is not confounded by test threads.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vscodium_rust::commands::CommandRegistry;
use vscodium_rust::domain::terminal::*;
use vscodium_rust::panels::live_frame::{decode_frame, painted, FrameRetainer};
use vscodium_rust::panels::search::{SearchParams, SearchState};
use vscodium_rust::state::{ChatMessage, FileNode, HadesNativeState, OpenTab};
use vscodium_rust::terminal_pty::{drain_warp_events, WarpOutput};
use vscodium_rust::ui::markdown_blocks::{parse, parse_cached};
use vscodium_rust::ui::QuickOpenState;

// ---------------------------------------------------------------- RSS

#[cfg(target_os = "macos")]
#[allow(deprecated)]
fn rss_mb() -> f64 {
    unsafe {
        let mut info: libc::mach_task_basic_info = std::mem::zeroed();
        let mut count = (std::mem::size_of::<libc::mach_task_basic_info>() / 4) as u32;
        let kr = libc::task_info(
            libc::mach_task_self(),
            libc::MACH_TASK_BASIC_INFO,
            &mut info as *mut _ as *mut libc::integer_t,
            &mut count,
        );
        assert_eq!(kr, 0, "task_info failed");
        info.resident_size as f64 / 1048576.0
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn rss_mb() -> f64 {
    let s = fs::read_to_string("/proc/self/statm").expect("statm");
    let pages: f64 = s
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);
    pages * unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as f64 / 1048576.0
}

// ---------------------------------------------------------------- stats

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

struct Report {
    name: &'static str,
    iters: usize,
    secs: f64,
    start: f64,
    warm: f64,
    end: f64,
    slope_mb_min: f64,
    verdict: Result<(), String>,
}

fn median(v: &[f64]) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[s.len() / 2]
}

/// Theil-Sen slope (median of pairwise slopes, per sample) of `y`. Robust to
/// the allocator's sawtooth RSS, unlike least squares with an r^2 gate.
fn theil_sen(y: &[f64]) -> f64 {
    let stride = (y.len() / 400).max(1);
    let pts: Vec<(f64, f64)> = y
        .iter()
        .enumerate()
        .step_by(stride)
        .map(|(i, v)| (i as f64, *v))
        .collect();
    let mut slopes = Vec::new();
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            slopes.push((pts[j].1 - pts[i].1) / (pts[j].0 - pts[i].0));
        }
    }
    if slopes.is_empty() {
        0.0
    } else {
        median(&slopes)
    }
}

fn env_f64(key: &str, default: f64) -> f64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// Run `iter` until `budget` elapses (and `min_iters` ran), sampling RSS after
/// every iteration, then judge growth after warm-up.
fn drive(
    name: &'static str,
    budget: Duration,
    min_iters: usize,
    mut iter: impl FnMut(usize),
) -> Report {
    let t0 = Instant::now();
    let mut samples = Vec::new();
    let mut i = 0;
    while (t0.elapsed() < budget || i < min_iters) && i < 200_000 {
        iter(i);
        samples.push(rss_mb());
        i += 1;
    }
    let secs = t0.elapsed().as_secs_f64();
    let n = samples.len();
    let w = |a: f64, b: f64| {
        &samples
            [(n as f64 * a) as usize..((n as f64 * b) as usize).max((n as f64 * a) as usize + 1)]
    };
    let warm = median(w(0.30, 0.40));
    let end = median(w(0.90, 1.0));
    let tail = &samples[n / 2..];
    let slope = theil_sen(tail);
    let slope_mb_min = slope * (n as f64 / secs) * 60.0;

    let allowance = env_f64("SOAK_ALLOWANCE_MB", 32.0);
    let max_slope = env_f64("SOAK_MAX_SLOPE_MB_MIN", 6.0);
    let mut why = Vec::new();
    if end > warm * 1.05 + allowance {
        why.push(format!(
            "final {end:.0} MB > warm {warm:.0} * 1.05 + {allowance} MB"
        ));
    }
    if slope_mb_min > max_slope {
        why.push(format!("slope {slope_mb_min:.1} MB/min > {max_slope}"));
    }
    Report {
        name,
        iters: n,
        secs,
        start: samples[0],
        warm,
        end,
        slope_mb_min,
        verdict: if why.is_empty() {
            Ok(())
        } else {
            Err(why.join("; "))
        },
    }
}

// ---------------------------------------------------------------- scenario a

fn rust_source(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("fn f_{i}(x: u32) -> u32 {{ let y = x * {i}; /* c{i} */ y + 1 }}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn scenario_a(budget: Duration) -> Report {
    use vscodium_rust::editor::engine::decorations::{DiagnosticMarker, DiagnosticSeverity};
    let src = rust_source(1500);
    let mut rng = Rng(0x9e3779b97f4a7c15);
    drive("a edit+undo", budget, 30, |_| {
        // open 2 files, edit, undo/redo, attach diagnostics, close
        let mut tabs: Vec<OpenTab> = (0..2)
            .map(|k| OpenTab::new(format!("/ws/f{k}.rs"), format!("f{k}.rs"), src.clone()))
            .collect();
        for tab in &mut tabs {
            for e in 0..100 {
                tab.model.set_cursor(rng.below(1400), rng.below(30));
                match e % 5 {
                    0 => tab.insert_newline(),
                    1 | 2 => tab.insert_char('x'),
                    3 => tab.backspace(),
                    _ => tab.delete(),
                }
            }
            for _ in 0..60 {
                tab.undo();
            }
            for _ in 0..30 {
                tab.redo();
            }
            tab.model.diagnostics = (0..200)
                .map(|r| DiagnosticMarker {
                    row: r,
                    start_col: 0,
                    end_col: 3,
                    severity: DiagnosticSeverity::Warning,
                    message: format!("unused variable `v{r}`"),
                    source: "rust-analyzer".into(),
                })
                .collect();
        }
        drop(tabs);
    })
}

/// One long-lived buffer hit with large pastes and wipes (also what a
/// whole-document format-on-save or replace-all does). Guards `PieceTable`
/// compaction: RSS must not grow with the total bytes ever inserted.
fn scenario_a2(budget: Duration) -> Report {
    let mut tab = OpenTab::new("/ws/big.rs".into(), "big.rs".into(), String::new());
    let paste = "let paste = 12345; // soak payload\n".repeat(2000); // ~70 KB
    let r = drive("a2 paste churn", budget, 30, |_| {
        for _ in 0..30 {
            tab.model.insert_text(&paste);
            tab.model.select_all();
            tab.model.delete_selection();
        }
        tab.sync_from_model();
    });
    r
}

// ---------------------------------------------------------------- scenario b

fn flood_chunk(rng: &mut Rng, chunk: usize, size: usize) -> Vec<u8> {
    let mut buf = Vec::with_capacity(size + 8);
    if chunk % 16 == 7 {
        // newline-free blob (e.g. `cat` of a minified file)
        buf.extend((0..size).map(|_| b'a' + rng.below(26) as u8));
        return buf;
    }
    while buf.len() < size {
        match rng.below(20) {
            0 => buf.extend((0..40).map(|_| rng.next() as u8)), // raw binary, invalid UTF-8
            1 => buf.extend_from_slice(b"\xC3"),                // dangling lead byte
            2 => buf.extend_from_slice("progress 50%\r100%\r".as_bytes()),
            3 => buf.extend_from_slice("\x1b[31mred\x1b[0m \u{e9}\u{4e16}\u{754c}\n".as_bytes()),
            _ => {
                buf.extend((0..rng.below(120)).map(|_| b' ' + rng.below(90) as u8));
                buf.push(b'\n');
            }
        }
    }
    buf.truncate(size);
    buf // may end mid-sequence on purpose
}

fn scenario_b(budget: Duration) -> Report {
    let mut rng = Rng(0xdeadbeefcafef00d);
    let mut blocks: Vec<TerminalBlock> = Vec::new();
    let mut seq = 0usize;
    drive("b term flood", budget, 30, |_| {
        seq += 1;
        let id = format!("blk{seq}");
        blocks.push(TerminalBlock::new(
            id.clone(),
            "yes".into(),
            PathBuf::from("/"),
            None,
        ));
        let mut out = WarpOutput::default();
        let mut clock = Instant::now();
        for chunk in 0..64 {
            out.feed(&flood_chunk(&mut rng, chunk, 64 * 1024)); // 4 MB / iteration
            clock += Duration::from_millis(40);
            if let Some(lines) = out.take_snapshot(clock) {
                WARP_EVENT_QUEUE.lock().unwrap().push(WarpEvent::Output {
                    id: id.clone(),
                    lines,
                });
            }
            if chunk % 4 == 3 {
                apply(&mut blocks, drain_warp_events());
            }
        }
        let lines = out.finish();
        WARP_EVENT_QUEUE.lock().unwrap().push(WarpEvent::Output {
            id: id.clone(),
            lines,
        });
        WARP_EVENT_QUEUE.lock().unwrap().push(WarpEvent::Finish {
            id,
            duration_ms: 1,
            exit_code: 0,
        });
        apply(&mut blocks, drain_warp_events());
        cap_blocks(&mut blocks, MAX_TERMINAL_BLOCKS, MAX_TERMINAL_BLOCK_BYTES);
        // Close the older half now and then, as a user would.
        if seq % 10 == 0 {
            blocks.drain(..blocks.len() / 2);
        }
        let b = blocks.last().unwrap();
        assert!(
            b.lines.len() <= MAX_BLOCK_LINES + 1,
            "block lines uncapped: {}",
            b.lines.len()
        );
        let bytes: usize = b.lines.iter().map(String::len).sum();
        assert!(
            bytes <= MAX_BLOCK_BYTES + MAX_BLOCK_LINE_BYTES * 2,
            "block bytes uncapped: {bytes}"
        );
        assert!(WARP_EVENT_QUEUE.lock().unwrap().is_empty());
    })
}

fn apply(blocks: &mut [TerminalBlock], events: Vec<WarpEvent>) {
    for ev in events {
        match ev {
            WarpEvent::Output { id, lines } => {
                if let Some(b) = blocks.iter_mut().find(|b| b.id == id) {
                    b.lines = lines;
                }
            }
            WarpEvent::Finish {
                id,
                duration_ms,
                exit_code,
            } => {
                if let Some(b) = blocks.iter_mut().find(|b| b.id == id) {
                    b.is_running = false;
                    b.duration_ms = Some(duration_ms);
                    b.exit_code = Some(exit_code);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- scenario c

fn chat_text(rng: &mut Rng, i: usize) -> String {
    let mut s = format!("## Step {i}\n\nSome **bold** and `code` with a [link](http://x/{i}).\n\n");
    for k in 0..rng.below(8) + 2 {
        s.push_str(&format!(
            "- item {k} *emph* {}\n",
            "word ".repeat(rng.below(20))
        ));
    }
    s.push_str("\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n");
    s.push_str(&"filler sentence. ".repeat(rng.below(60)));
    s
}

fn scenario_c(budget: Duration) -> Report {
    let mut state = HadesNativeState::new();
    let mut rng = Rng(0x1234567890abcdef);
    let mut n = 0usize;
    drive("c chat stream", budget, 30, |_| {
        state.chat.messages.clear();
        for m in 0..200 {
            n += 1;
            state
                .chat
                .messages
                .push(ChatMessage::user(format!("question {n}")));
            let full = chat_text(&mut rng, n);
            // Stream it in ~40 byte chunks, rendering the live tail like the UI does.
            let sc = state.chat.turn.lock().unwrap().streamed_content.clone();
            sc.lock().unwrap().clear();
            let bytes = full.as_bytes();
            let mut at = 0;
            let mut chunks = 0;
            while at < bytes.len() {
                let mut end = (at + 40).min(bytes.len());
                while !full.is_char_boundary(end) {
                    end += 1;
                }
                sc.lock().unwrap().push_str(&full[at..end]);
                at = end;
                chunks += 1;
                if chunks % 6 == 0 {
                    let tail = state.current_streaming_text();
                    let _ = parse(&tail);
                }
            }
            state.chat.messages.push(ChatMessage::assistant(full));
            if m % 20 == 19 {
                state.sync_active_thread();
            }
            // Finished messages render through the cache.
            let start = state.chat_window_start();
            for msg in &state.chat.messages[start..] {
                let _ = parse_cached(&msg.text);
            }
        }
        state.sync_active_thread();
    })
}

// ---------------------------------------------------------------- scenario d

fn encoded_frames(count: usize) -> Vec<Vec<u8>> {
    let mut rng = Rng(77);
    (0..count)
        .map(|k| {
            let img = image::RgbaImage::from_fn(320, 568, |x, y| {
                let n = (rng.next() & 0x1f) as u8;
                image::Rgba([(x as u8).wrapping_add(k as u8), (y as u8) ^ n, n, 255])
            });
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(img)
                .to_rgb8()
                .write_to(&mut out, image::ImageFormat::Jpeg)
                .unwrap();
            out.into_inner()
        })
        .collect()
}

fn scenario_d(budget: Duration) -> Report {
    let frames = encoded_frames(6);
    let tab_image = decode_frame(&frames[0]).unwrap();
    let mut retainer = FrameRetainer::default();
    let mut weak = Vec::new();
    drive("d live frames", budget, 30, |it| {
        let mut latest = None;
        for r in 0..120 {
            // Replaced frame each render; image tab painted every render.
            let frame = decode_frame(&frames[(it + r) % frames.len()]).unwrap();
            weak.push(std::sync::Arc::downgrade(&frame));
            if r % 25 != 24 {
                // r % 25 == 24: panel hidden, nothing painted
                painted(frame.clone());
                painted(tab_image.clone());
            }
            latest = Some(frame);
            drop(retainer.advance());
        }
        drop(latest);
        // Stream stopped: everything is released, no stale Arc held anywhere.
        drop(retainer.advance());
        drop(retainer.advance());
        let alive = weak.iter().filter(|w| w.strong_count() > 0).count();
        assert_eq!(alive, 0, "{alive} replaced frames still referenced");
        weak.clear();
    })
}

// ---------------------------------------------------------------- scenario e

fn gen_repo(root: &Path) {
    let mut rng = Rng(0xabcdef0123456789);
    for d in 0..30 {
        let dir = root.join(format!("pkg{d}/src/mod{}", d % 7));
        fs::create_dir_all(&dir).unwrap();
        for f in 0..10 {
            let body: String = (0..rng.below(800) + 100)
                .map(|l| {
                    if l % 97 == 0 {
                        format!("// TODO needle_{d}_{f}_{l}\n")
                    } else {
                        format!("pub fn fn_{d}_{f}_{l}(a: i32) -> i32 {{ a + {l} }}\n")
                    }
                })
                .collect();
            fs::write(dir.join(format!("file{f}.rs")), body).unwrap();
        }
    }
    let big = root.join("big");
    fs::create_dir_all(&big).unwrap();
    for i in 0..4 {
        // 1.9 MB (searched) and 5 MB (over the size limit) text files
        let line = "lorem ipsum dolor sit amet needle consectetur\n";
        fs::write(
            big.join(format!("log{i}.txt")),
            line.repeat(if i % 2 == 0 { 42_000 } else { 110_000 }),
        )
        .unwrap();
    }
    fs::write(
        big.join("min.js"),
        format!("var a=[{}];", "1,".repeat(900_000)),
    )
    .unwrap(); // one 1.8 MB line
    let bin = root.join("assets");
    fs::create_dir_all(&bin).unwrap();
    for i in 0..40 {
        let len = 64 * 1024 + rng.below(4 * 1024 * 1024);
        let mut v: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        if i % 2 == 0 {
            v[10] = 0; // NUL sniffed as binary
        } else {
            v.iter_mut().for_each(|b| *b |= 0x80); // no NUL but invalid UTF-8
            v[0] = 1;
        }
        fs::write(bin.join(format!("blob{i}.bin")), v).unwrap();
    }
    for skipped in ["node_modules/x", ".git/objects", "target/debug"] {
        let d = root.join(skipped);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("junk.rs"), "needle\n".repeat(1000)).unwrap();
    }
}

fn scenario_e(budget: Duration, root: &Path) -> Report {
    gen_repo(root);
    let mut state = HadesNativeState::with_initial_path(Some(root.to_path_buf()));
    let mut tree = Vec::new();
    FileNode::populate_tree(root, &mut tree, 8);
    state.workspace.tree = tree;
    let commands = CommandRegistry::new();
    let mut qo = QuickOpenState::default();
    let queries = ["needle_3_4", "fn_12", "TODO", "lorem", "pub fn fn_29_9"];
    let report = drive("e search+open", budget, 30, |it| {
        let mut search = SearchState::default();
        for (k, q) in queries.iter().enumerate() {
            search.query = (*q).to_string();
            search.is_regex = k == 1;
            search.case_sensitive = k == 2;
            search.whole_word = k == 3;
            search.include_pattern = if k == 4 { "*.rs".into() } else { String::new() };
            let p: SearchParams = search.params();
            let outcome = SearchState::compute_search(root, &p);
            assert!(outcome
                .matches
                .iter()
                .all(|m| !m.relative_path.contains("node_modules")));
            assert!(outcome.matches.len() <= 500);
            search.apply_search_results(outcome);
        }
        for k in 0..60 {
            qo.query = format!("file{}", (it + k) % 10);
            qo.refresh_list(&state, &commands);
            assert!(qo.filtered_files.len() <= 30);
        }
    });
    let _ = fs::remove_dir_all(root);
    report
}

// ---------------------------------------------------------------- scenario f

/// Watcher churn: write, rewrite and delete files (some in ignored dirs) while
/// the watcher feeds open tabs and the explorer tree, and restart the watcher
/// the way a workspace switch does. Memory must stay flat and the queues bounded.
fn scenario_f(budget: Duration, root: &Path) -> Report {
    let _ = fs::remove_dir_all(root);
    for d in ["src", "target/debug", "node_modules/pkg"] {
        fs::create_dir_all(root.join(d)).unwrap();
    }
    let mut state = HadesNativeState::with_initial_path(Some(root.to_path_buf()));
    for k in 0..8 {
        let p = root.join(format!("src/open{k}.rs"));
        fs::write(&p, "fn main() {}\n").unwrap();
        state.open_file(&p.to_string_lossy());
    }
    state.restart_watcher();
    let report = drive("f watcher churn", budget, 40, |it| {
        for k in 0..200 {
            let name = format!("src/f{}.rs", (it * 7 + k) % 64);
            fs::write(root.join(&name), format!("// {it} {k}\n")).unwrap();
            if k % 5 == 0 {
                let _ = fs::remove_file(root.join(&name));
            }
            fs::write(root.join(format!("target/debug/t{}.o", k % 32)), "x").unwrap();
            fs::write(root.join(format!("node_modules/pkg/m{}.js", k % 32)), "x").unwrap();
        }
        for k in 0..8 {
            let p = root.join(format!("src/open{k}.rs"));
            fs::write(&p, format!("fn main() {{ /* {it} */ }}\n")).unwrap();
        }
        // Give the backend a moment, then drain like the UI tick does.
        std::thread::sleep(Duration::from_millis(40));
        for _ in 0..3 {
            state.poll_fs_changes();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(state
            .workspace
            .watcher
            .as_ref()
            .is_some_and(|w| !w.is_stopped()));
        if it % 10 == 9 {
            state.restart_watcher(); // what a workspace switch does
        }
    });
    state.stop_watcher();
    assert!(state.workspace.watcher.is_none());
    let _ = fs::remove_dir_all(root);
    report
}

// ---------------------------------------------------------------- main

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "memory soak is only meaningful optimised: run scripts/soak.sh (release)"
)]
fn memory_soak() {
    #[cfg(not(unix))]
    {
        eprintln!("soak: RSS probe implemented for unix only; skipping");
        return;
    }
    // Never touch the developer's real session/chat history.
    let home = std::env::temp_dir().join(format!("soak-home-{}", std::process::id()));
    fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);
    std::env::set_var("XDG_CONFIG_HOME", home.join(".config"));
    std::env::set_var("XDG_DATA_HOME", home.join(".local/share"));

    let minutes = env_f64("SOAK_MINUTES", 0.0);
    let total = if minutes > 0.0 { minutes * 60.0 } else { 100.0 };
    let want = std::env::var("SOAK_SCENARIOS").unwrap_or_else(|_| "a,a2,b,c,d,e,f".into());
    let wanted: Vec<&str> = want.split(',').map(str::trim).collect();
    let per = Duration::from_secs_f64(total / wanted.len() as f64);
    let repo = home.join("repo");

    let mut reports = Vec::new();
    for key in &wanted {
        reports.push(match *key {
            "a" => scenario_a(per),
            "a2" => scenario_a2(per),
            "b" => scenario_b(per),
            "c" => scenario_c(per),
            "d" => scenario_d(per),
            "e" => scenario_e(per, &repo),
            "f" => scenario_f(per, &home.join("watch")),
            other => panic!("unknown scenario {other}"),
        });
    }
    println!(
        "\n{:<15} {:>6} {:>6} {:>9} {:>9} {:>9} {:>11}",
        "scenario", "iters", "secs", "start MB", "warm MB", "end MB", "slope MB/min"
    );
    for r in &reports {
        println!(
            "{:<15} {:>6} {:>6.0} {:>9.1} {:>9.1} {:>9.1} {:>11.2}  {}",
            r.name,
            r.iters,
            r.secs,
            r.start,
            r.warm,
            r.end,
            r.slope_mb_min,
            match &r.verdict {
                Ok(()) => "ok".to_string(),
                Err(e) => format!("LEAK: {e}"),
            }
        );
    }
    let _ = fs::remove_dir_all(&home);
    let failed: Vec<_> = reports
        .iter()
        .filter(|r| r.verdict.is_err())
        .map(|r| r.name)
        .collect();
    assert!(
        failed.is_empty(),
        "memory kept growing after warm-up in: {failed:?}"
    );
}

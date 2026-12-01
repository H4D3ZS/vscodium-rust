//! Wall-time budgets for the heavy pure functions. `#[ignore]`d so a plain
//! `cargo test` stays fast and debug builds do not trip them; run with
//! `scripts/soak.sh perf` (= `cargo test --release --test perf_budgets -- --ignored --nocapture`).
//! Budgets are ~10x the measured release-mode time on an M-series laptop (editor edits ~3x: 5 ms/edit on a
//! 5k-line file, O(lines) per edit, see report) so
//! CI noise does not flake them; they catch order-of-magnitude regressions.
//! Each case reports the best of three runs.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use vscodium_rust::panels::problems::{
    collect_all_diagnostics, compute_problems_badge, filter_diagnostics, ProblemSeverityFilter,
};
use vscodium_rust::panels::search::{SearchParams, SearchState};
use vscodium_rust::state::{HadesNativeState, OpenTab};
use vscodium_rust::terminal_pty::WarpOutput;
use vscodium_rust::ui::markdown_blocks::{parse, parse_cached};

fn best_of_3(name: &str, budget_ms: u64, mut f: impl FnMut()) {
    let best = (0..3)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .min()
        .unwrap();
    println!(
        "PERF {name:<34} {:>8.1} ms  (budget {budget_ms} ms)",
        best.as_secs_f64() * 1e3
    );
    assert!(
        best < Duration::from_millis(budget_ms),
        "{name}: {best:?} over {budget_ms} ms budget"
    );
}

fn markdown_doc(bytes: usize) -> String {
    let mut s = String::new();
    let mut i = 0;
    while s.len() < bytes {
        s.push_str(&format!(
            "## Section {i}\n\nText with **bold**, `code` and [link](http://x/{i}).\n\n- a\n- b *c*\n\n```rust\nfn f{i}() {{}}\n```\n\n"
        ));
        i += 1;
    }
    s
}

#[test]
#[ignore]
fn perf_markdown_parse_cold_and_cached() {
    let doc = markdown_doc(400 * 1024);
    best_of_3("markdown parse 400 KB (cold)", 400, || {
        std::hint::black_box(parse(&doc));
    });
    // 300 distinct finished messages, as a long chat renders them, then hits.
    let msgs: Vec<String> = (0..300).map(|i| markdown_doc(2000 + i)).collect();
    for m in &msgs {
        parse_cached(m);
    }
    best_of_3("markdown parse_cached 300 msgs (warm)", 20, || {
        for m in msgs.iter().rev().take(200) {
            std::hint::black_box(parse_cached(m));
        }
    });
    best_of_3("markdown parse 200 msgs (no cache)", 400, || {
        for m in msgs.iter().take(200) {
            std::hint::black_box(parse(m));
        }
    });
}

#[test]
#[ignore]
fn perf_terminal_ingest_and_coalesce() {
    // 32 MB of mixed output (lines, CR rewrites, invalid UTF-8) in 64 KB reads,
    // with snapshots taken as the UI tick would (33 ms apart).
    let mut chunk = Vec::new();
    while chunk.len() < 64 * 1024 {
        chunk.extend_from_slice(b"compiling crate-name v1.2.3 (path/to/crate)\n");
        chunk.extend_from_slice(b"progress 10%\r50%\r100%\n");
        chunk.extend_from_slice(b"\xff\xfe bad bytes \xC3\n");
    }
    best_of_3("terminal ingest 32 MB", 1500, || {
        let mut out = WarpOutput::default();
        let mut clock = Instant::now();
        let mut snaps = 0;
        for _ in 0..512 {
            out.feed(&chunk);
            clock += Duration::from_millis(40);
            snaps += out.take_snapshot(clock).map_or(0, |s| s.len().min(1));
        }
        assert!(snaps > 0);
        std::hint::black_box(out.finish());
    });
    // Snapshots are throttled: feeding with no clock advance yields at most one.
    let mut out = WarpOutput::default();
    let now = Instant::now();
    let produced = (0..200)
        .filter(|_| {
            out.feed(&chunk);
            out.take_snapshot(now).is_some()
        })
        .count();
    assert!(produced <= 1, "snapshots not coalesced: {produced}");
}

fn sandboxed_home() {
    let home = std::env::temp_dir().join(format!("perf-home-{}", std::process::id()));
    fs::create_dir_all(&home).unwrap();
    std::env::set_var("HOME", &home);
}

#[test]
#[ignore]
fn perf_editor_edit_and_diagnostics_grouping() {
    use vscodium_rust::editor::engine::decorations::{DiagnosticMarker, DiagnosticSeverity};
    let src: String = (0..5000)
        .map(|i| format!("fn f_{i}(x: u32) -> u32 {{ x + {i} }}\n"))
        .collect();
    best_of_3("editor 5k-line open+500 edits+undo", 12000, || {
        let mut tab = OpenTab::new("/w/a.rs".into(), "a.rs".into(), src.clone());
        for e in 0..500 {
            tab.model.set_cursor((e * 7) % 4900, 3);
            if e % 4 == 0 {
                tab.insert_newline();
            } else {
                tab.insert_char('x');
            }
        }
        for _ in 0..250 {
            tab.undo();
        }
    });

    sandboxed_home();
    let mut state = HadesNativeState::new();
    for k in 0..30 {
        let mut tab = OpenTab::new(
            format!("/w/f{k}.rs"),
            format!("f{k}.rs"),
            "fn a() {}\n".into(),
        );
        tab.model.diagnostics = (0..500)
            .map(|r| DiagnosticMarker {
                row: r,
                start_col: 0,
                end_col: 1,
                severity: if r % 3 == 0 {
                    DiagnosticSeverity::Error
                } else {
                    DiagnosticSeverity::Warning
                },
                message: format!("unused variable `v{r}` in f{k}"),
                source: "ra".into(),
            })
            .collect();
        state.editor.tabs.push(tab);
    }
    best_of_3("diagnostics collect+filter (15k)", 100, || {
        let all = collect_all_diagnostics(&state);
        assert!(all.len() >= 15_000);
        std::hint::black_box(compute_problems_badge(&all));
        for q in ["", "v42", "f7"] {
            std::hint::black_box(filter_diagnostics(&all, ProblemSeverityFilter::All, q));
        }
    });
}

#[test]
#[ignore]
fn perf_search_over_n_files() {
    let root: PathBuf = std::env::temp_dir().join(format!("perf-search-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for d in 0..50 {
        let dir = root.join(format!("d{d}/sub"));
        fs::create_dir_all(&dir).unwrap();
        for f in 0..60 {
            let body: String = (0..200)
                .map(|l| format!("pub fn fn_{d}_{f}_{l}(a: i32) -> i32 {{ a + {l} }}\n"))
                .collect();
            fs::write(dir.join(format!("f{f}.rs")), body).unwrap();
        }
    }
    fs::write(root.join("blob.bin"), vec![0u8; 3_000_000]).unwrap();
    let mut s = SearchState::default();
    for (label, query, regex) in [
        ("plain", "fn_12_3_", false),
        ("regex", r"fn_\d+_9_19\d", true),
    ] {
        s.query = query.into();
        s.is_regex = regex;
        let p: SearchParams = s.params();
        best_of_3(&format!("search 3000 files ({label})"), 1500, || {
            let out = SearchState::compute_search(&root, &p);
            assert!(!out.matches.is_empty());
        });
    }
    let _ = fs::remove_dir_all(&root);
}

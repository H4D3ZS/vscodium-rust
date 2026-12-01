# Memory soak and perf gate

Headless (no window) loops over the app's real state and engine types. They fail
when resident memory keeps growing after warm-up.

```
scripts/soak.sh          # short mode, ~100 s, runs in CI
scripts/soak.sh long     # SOAK_MINUTES=30 (set SOAK_MINUTES=n to change)
scripts/soak.sh perf     # timing budgets (tests/perf_budgets.rs, #[ignore]d)
```

Tests: `src-native/tests/soak.rs`, `src-native/tests/perf_budgets.rs`.

## Scenarios (SOAK_SCENARIOS=a,a2,b,c,d,e to pick)
- a: open/edit/undo/redo/close tabs with diagnostics. a2: huge paste/wipe churn.
- b: terminal block flood (4 MB per iteration, invalid UTF-8, CR rewrites).
- c: agent chat: thousands of streamed chunks, `stream_tail`, `parse_cached`.
- d: device frames through `live_frame` retain/sweep, checked with `Weak`.
- e: search and quick-open over a generated repo (large, minified, binary files).

## Verdict
RSS is sampled after every iteration. A scenario fails when the median of the
last 10% exceeds the warm-up median (30-40%) times 1.05 plus 32 MB, or when the
Theil-Sen slope of the last 50% is above 6 MB/min. Overrides: `SOAK_ALLOWANCE_MB`,
`SOAK_MAX_SLOPE_MB_MIN`. Every scenario is a hard gate, run optimised only (debug `cargo test` skips it; CI runs `scripts/soak.sh short`). The tests point `HOME` at a temp dir; they never touch
real sessions or chats. Probe: `mach_task_basic_info` (macOS), `/proc/self/statm` (Linux).

## Not covered
No window: gpui rendering, `Window::drop_image`, real PTY children, LSP, and the
engine agent loop are not driven. `FrameRetainer::advance` stands in for `sweep`.

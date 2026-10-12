# Handoff — bundled terminal + PATH migration

State at the end of the session of 2026-10-12. Read this before touching
`src-tauri/src/domain/terminal/**`. The parity work is in
[`HANDOFF.md`](HANDOFF.md); this covers the terminal subsystem and the tool
resolution migration, which are new.

## Verify first

```bash
cd src-tauri  && cargo test --lib --no-default-features    # 1057 pass, 4 ignored
cd src-native && cargo test --tests                        # 165 pass, 2 ignored
cd src-tauri  && cargo check --lib --no-default-features    # clean
cd src-native && cargo check --all-targets                  # clean, 1 known warning
```

The known warning is pre-existing (`panels/logcat.rs:85`, unused `mut`).

See the terminal actually run — this prints a rendered session and is the
fastest way to understand the whole stack:

```bash
cd src-tauri && cargo test --lib --no-default-features demo::a_real_session \
  -- --ignored --nocapture
```

## Part 1 — the PATH migration (finished)

A GUI-launched app does not inherit your shell's environment. macOS starts it
from `launchd`, so `PATH` is `/usr/bin:/bin:/usr/sbin:/sbin` — no
`/opt/homebrew/bin`, no `~/.cargo/bin`, no pyenv/nvm/rustup shims. Every "works
in my terminal" bug traces here.

Before: **four** separate `which` helpers, **three** hand-rolled `PATH` patches,
and `which::which` at **40 call sites across 17 files**, each with its own
hardcoded Homebrew list.

Now: everything routes through `domain::services::runtime_env`, which runs the
user's login shell once (`zsh -ilc`, 4s timeout, 2 MiB cap), caches its
environment, and resolves tools against that. The `which` crate is **removed**
from `Cargo.toml`.

- `runtime_env::which(name)` — drop-in replacement for `which::which`, same
  signature on purpose so the sweep could not miss a site.
- `runtime_env::resolve_tool(&[names], env_override)` — preferred for new code.
- `runtime_env::apply_to(&mut Command)` — give a child the real `PATH` + proxy
  vars. **Use this for every spawn.**

Bugs this found: `mcp_resolver::prepend_path_env` joined `PATH` with a literal
`;`, so on macOS/Linux it produced `dir;/usr/bin:/bin` and the prepended
directory was never found.

## Part 2 — the bundled terminal (new)

Everything lives in `src-tauri/src/domain/terminal/`. It is in the **engine**
crate, not the shell crate, so it has no gpui dependency and its tests run in
~1s rather than needing the 4-minute `src-native` build.

| Module | What it owns | Tests |
|---|---|---|
| `vt.rs` | The emulator: escape sequences → cell grid | 36 + 5 perf |
| `session.rs` | A session: our shell + our emulator, **no PTY** | 22 |
| `profile.rs` | Which shell to run, bundled-first | 11 |
| `stream.rs` | Line discipline for the raw PTY path | 15 |
| `shell/lexer.rs` | Quoting → structured word parts | 33 |
| `shell/parser.rs` | Grammar → AST | 27 |
| `shell/expand.rs` | Expansion, splitting, globbing | 23 |
| `shell/exec.rs` | Execution, pipelines, redirections | 50 |
| `shell/builtins.rs` | `cd`, `export`, `test`, `[[`, `local`, … | — |
| `shell/pattern.rs` | `*` `?` `[...]` | 16 |
| `shell/arith.rs` | `$(( ))` | 17 |

### Why a shell at all

The terminal needed a POSIX shell to *already exist* on the machine. On Windows
that meant portable Git-for-Windows or a fall back to PowerShell — a different
language, where `ls | grep`, `rm -rf build` and `export FOO=1` mean something
else or nothing. Ours ships with the IDE, so the same script runs everywhere,
and `test`/`[`/globbing are builtins so they work with nothing installed.

**Because the shell runs in-process, the default session needs no PTY** — and
the PTY (ConPTY vs `openpty`) is the OS-specific part. That is the core of the
cross-platform claim.

### What works

POSIX `sh` as bash/zsh accept it: quoting, parameter expansion with modifiers,
command substitution, arithmetic, globs, pipelines, redirections, here-docs,
`if`/`while`/`until`/`for`/`case`, functions, subshells vs groups, `set -e`,
`set -o pipefail`. Plus bash extensions: **arrays** (`arr=(a b)`, `${arr[@]}`,
`${#arr[@]}`), **`[[ ]]`** with glob `==`, **`local`**, **`<(cmd)`**.

External tools resolve through `runtime_env`, so `node`, `npm`, `npx`, `yarn`,
`flutter`, `git`, `cargo` work from behind nvm/version-manager shims —
`toolchain_tests` asserts this, skipping tools that are absent.

### What does not

- `>(cmd)` — refused with a message; a temp file cannot express its ordering.
- `{1..3}` prints literally. **This is correct POSIX `sh`/dash behaviour**, not
  a bug, but it differs from bash. Brace expansion is unimplemented.
- No job control: `&` runs in the foreground and says so.
- No `trap`, no aliases, no `declare`/`readonly`, no associative arrays.

## Traps — each cost real time

- **A bare `\n` keeps the column.** `printf 'a\nb'` really does print `a` then
  ` b`. Programs emit CRLF. Several test fixtures were written wrongly before
  this was understood; the emulator was right.
- **`row_text()` trims trailing blanks**, so a prompt row reads `"~ $"`, not
  `"~ $ "`. Assertions must not expect the trailing space.
- **Pipelines must be concurrent.** Buffering a stage before starting the next
  makes `yes | head -3` eat memory until the OOM killer fires — it did. External
  stages are spawned as one OS-pipe chain; only a pipeline containing a builtin
  falls back to buffering, with a 64 MiB cap.
- **Reserved words are reserved only in command position.** `echo done` must
  print `done`; body terminators are found by the list parser before a command
  starts, never by bailing out of one.
- **Redirect paths resolve against the shell's cwd**, not the process's — `cd`
  moves the shell only. A here-string's word is *data*, not a path.
- **The lexer scans bytes but text is UTF-8.** `push(c as char)` turned `é` into
  `Ã©`. Use `take_utf8()` for any literal text.
- **Wrapped input lines need a multi-row redraw.** Erasing only the current row
  leaves a stale prompt per wrapped row. `Session::wrapped_rows` tracks it.
- **Throughput tests cannot assert absolute rates.** The same code measured
  14.9 MB/s alone and 4.6 MB/s under load, so an absolute threshold flipped
  with machine load rather than with the code. They now measure a **ratio
  against a baseline taken in the same test on the same machine**, which load
  affects equally, and run in the normal suite.

## Performance

Measured by `vt::throughput` (`cargo test ... throughput -- --ignored --nocapture`):

| | debug | release |
|---|---|---|
| plain output | 15.4 MB/s | **27.5 MB/s** |
| escape-heavy | 6.8 MB/s | **19.8 MB/s** |
| 20k progress redraws | 38 ms (1.9 µs each, O(1)) | |
| full-screen read | 0.41 ms (16 ms frame budget) | |

What was optimised, and why it mattered: the old reader loop locked a mutex and
cloned a `String` **per character**, could not carry a multi-byte character or
an escape sequence across reads, and had an unbounded pending buffer. `feed()`
now has an ASCII fast path that skips allocating a `String` copy per chunk.

## Wiring into the IDE

- `src-native/src/terminal_pty.rs` — `NativePtySession` owns an
  `Arc<Mutex<Session>>` (the session owns the emulator); the reader thread
  calls `feed()` once per read.
  Exposes `poll_lines()`, `screen_spans()`, `resize()`, `cursor()`.
- `src-native/src/state/mod.rs` — `terminal_lines` and `terminal_spans` are
  **replaced** each poll, not appended (appending double-printed redraws).
- `src-native/src/panels/terminal.rs` — renders `terminal_spans` as runs of
  identically-styled text with the xterm 16/256/truecolor palette.

## Windows: CI runs it; no Windows machine was available here

`.github/workflows/terminal-ci.yml` runs the terminal subsystem on
**windows-latest, ubuntu-latest and macos-latest** on every push: the ~261
tests, the live-session demo (which prints the rendered screen into the log, so
a human can *see* it working per platform), the shell-resolution report, and
throughput. It is scoped to `domain::terminal` because that is pure Rust with
no C dependencies — the full engine needs a Windows C toolchain for
`aws-lc-sys` and `zstd-sys`.

**Read the Windows log's "Report the shell this platform resolves" step first**:
that is the line that says whether a POSIX shell was found or it fell back to
PowerShell.

## What was verified locally

**Compiles for Windows; not yet *run* on Windows.** There is no Windows machine
in this environment. What was established:

- **The whole terminal subsystem type-checks for `x86_64-pc-windows-msvc`.**
  Every `#[cfg(windows)]` branch — the PowerShell screen capture, the shell
  precedence in `profile.rs`, `PATHEXT` handling in `runtime_env`, the
  non-unix `is_executable` — compiles for Windows. Reproduce it with the
  harness below; it takes about 15 seconds.

```bash
# A compile-only crate that includes the terminal sources directly, so the
# engine's C dependencies (aws-lc-sys, zstd-sys) cannot block the check.
mkdir -p /tmp/wincheck/src && cd /tmp/wincheck
cat > Cargo.toml <<'EOF'
[package]
name = "wincheck"
version = "0.0.0"
edition = "2021"
[dependencies]
dirs = "5"
[lib]
path = "src/lib.rs"
EOF
# lib.rs re-roots the real sources with #[path] and stubs the two
# `ide_shell` functions `profile.rs` needs. See the session transcript or
# rebuild it from the module tree in this document.
rustup target add x86_64-pc-windows-msvc
cargo check --target x86_64-pc-windows-msvc
```

All four targets check clean:

```
x86_64-pc-windows-msvc       compiles
aarch64-pc-windows-msvc      compiles
x86_64-unknown-linux-gnu     compiles
aarch64-apple-darwin         compiles
```

What is still unverified:

- `rustup target add x86_64-pc-windows-msvc` succeeds, but
  `cargo check --target x86_64-pc-windows-msvc` fails in `aws-lc-sys` and
  `zstd-sys` — C libraries needing a Windows C toolchain. **Unrelated to the
  terminal**, and not fixable without that toolchain.
- A portability audit of `domain/terminal/**` found exactly **one** platform
  API, `std::os::unix::fs::PermissionsExt`, already behind `#[cfg(unix)]`. No
  `libc`, no `/dev/fd`, no raw fds. The subsystem is portable Rust.
- That audit also found and fixed a real Windows bug: glob used
  `starts_with('/')` to detect an absolute path, which is false for `C:\foo`,
  so a Windows absolute pattern resolved against the cwd. Now uses
  `Path::is_absolute` and splits on both separators.

To close this properly: on a Windows box run `cargo test -p vscode-rust-app
--lib --no-default-features domain::terminal`, then the `demo::a_real_session`
demo, then check `profile::discover()` picks the bundled bash rather than
PowerShell.

## Open items, in the order I would do them

1. **Run it on Windows.** Never done — I had no Windows machine. The design
   removes the OS-specific layer, but that is reasoning, not evidence. Start
   with `profile::discover()` and the `session` demo.
2. **Verify the window fix visually.** `app.rs` now uses a transparent
   `TitlebarOptions` instead of `titlebar: None`; `None` drops
   `NSWindowStyleMask::Titled` and with it fullscreen and resize. It compiles;
   nobody has watched it run.
3. **iPhone simulator panel** — reported missing ("NO DEVICE DETECTED").
   The root cause is structural, not a missing feature:

   - `domain/mobile/ios_simulator.rs` exists and drives `xcrun simctl`
     (`list_devices`, `boot_device`, `preflight`, mirroring), so the capability
     is written.
   - But `domain/mobile/mod.rs:32` gates it `#[cfg(feature = "tauri")]`, and
     the file contains **33 `tauri::` references**. `src-native` builds the
     engine with `--no-default-features`, so the module **does not exist** in
     the shell's build. The panel cannot call it even in principle, which is
     why it only ever scans physical USB devices.
   - So this is the same extraction the rest of the port already did: move the
     tauri-free half (`SimDeviceInfo`, `list_devices`, `boot_device`) down into
     the domain layer with no `tauri::` imports — the architecture rule this
     repo already follows — leaving the Tauri command wrappers behind. Then the
     panel at `panels/mobile.rs:942` can list simulators beside the USB scan.
   - Estimate: an afternoon, not a one-liner. Do the extraction first and
     verify `cargo check --lib --no-default-features` still passes before
     touching any UI.

4. **Full-screen programs now route through `Session`** — done. `Session` has
   `Mode::Line` and `Mode::Raw`; `enter_raw(writer)` hands the screen to a
   child, `send_key` routes keystrokes by mode (unedited in raw, through the
   line editor otherwise), and `exit_raw` takes it back and reprints the
   prompt. Both modes share one emulator and one scrollback, which is the
   whole reason to unify them. A write failure means the child died, so the
   session reclaims the screen instead of swallowing input.

   `NativePtySession` owns a `Session` rather than its own `vt::Terminal`, so
   there is exactly one emulator and one scrollback per terminal — verified by
   `grep -rn "Terminal::new" src-native` returning nothing.

5. **Brace expansion** (`{1..3}`, `{a,b}`) if bash parity matters more than
   POSIX fidelity.
6. One test flake seen once in ~8 full runs, never reproduced. If it returns,
   suspect a temp-directory collision between parallel tests.

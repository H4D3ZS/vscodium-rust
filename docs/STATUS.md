# Where this stands — 2026-10-12

Current state of `vscodium-rust_ide` after the terminal + tool-resolution work.
Branch `feat/isentinel-mobhunt`, pushed through `e89a6bbf`.

Two companion documents, both still accurate:

- [`HANDOFF.md`](HANDOFF.md) — the parity port (32/32 items) and how the
  engine/shell split works.
- [`TERMINAL-HANDOFF.md`](TERMINAL-HANDOFF.md) — the bundled terminal in
  detail: module map, the eight traps, performance, open items.

## Verify in one minute

```bash
cd src-tauri  && cargo test --lib --no-default-features   # 1077 pass, 2 ignored
cd src-native && cargo test --tests                       # 165 pass, 2 ignored
cd src-tauri  && cargo check --lib --no-default-features   # clean
cd src-native && cargo check --all-targets                 # clean, 1 known warning
```

The warning is pre-existing (`panels/logcat.rs:85`, unused `mut`). The ignored
tests assert facts about the machine, not the code: a bundled `ios.exe`, a
`.gguf` on disk, a host port scan.

**See the terminal actually run** — the fastest way to understand the stack:

```bash
cd src-tauri && cargo test --lib --no-default-features demo::a_real_session \
  -- --ignored --nocapture
```

## What was built

### A terminal that ships with the IDE

Previously the terminal needed a POSIX shell to already exist on the machine.
On Windows that meant portable Git-for-Windows, or falling back to PowerShell —
a different language, where `ls | grep`, `rm -rf build` and `export FOO=1` mean
something else or nothing. So the shell is ours now.

`src-tauri/src/domain/terminal/` — in the engine crate, so it has no gpui
dependency and its tests run in about a second:

| | |
|---|---|
| `vt.rs` | Emulator: escape sequences → cell grid. SGR 16/256/truecolour, cursor addressing, erase, insert/delete, scroll regions, alternate screen, OSC titles |
| `shell/` | POSIX `sh`: lexer, parser, expansion, execution, builtins, patterns, arithmetic — plus arrays, `[[ ]]`, `local`, `<(cmd)` |
| `session.rs` | Shell + emulator with **no PTY**. `Mode::Line` and `Mode::Raw`, so full-screen programs share one emulator and one scrollback |
| `profile.rs` | Which shell to run, bundled first |

**Because the shell runs in-process, the default session needs no
pseudo-terminal** — and the PTY (ConPTY against `openpty`) is the OS-specific
part. That is the whole cross-platform argument.

### One tool resolver

A GUI app inherits launchd's four-entry `PATH`, so nothing installed by
Homebrew, pyenv, nvm, rustup or npm is visible. Every "works in my terminal"
report traces there.

`domain::services::runtime_env` captures the login shell's environment once and
resolves against it. All **40 `which::which` call sites across 17 files** now
route through it, and the `which` dependency is gone. Use
`runtime_env::apply_to(&mut Command)` for every spawn.

## Bugs found and fixed

Each was live before this work:

1. `mcp_resolver` joined `PATH` with a literal `;` — on macOS and Linux that
   produced `dir;/usr/bin:/bin`, so the prepended directory was never found.
2. Every mobile-security skill was in the system prompt **twice** — dedup was
   keyed on a per-root relative path while the roots deliberately overlap. Cost
   tokens on every turn.
3. Sub-agent depth was a process-global counter, so parallel siblings each read
   depth N and rejected one another as nested.
4. `ToastManager::dismiss` could wipe unrelated toasts — ids came from a clock
   reading, so two toasts in the same tick shared one.
5. Glob used `starts_with('/')` to detect an absolute path, which never matches
   `C:\foo` — Windows absolute patterns resolved against the wrong directory.
6. A quoted run and the unquoted text beside it shared one `Part::Lit`, so
   `'a'*` and `\a*` never globbed — one `quoted` flag covered the whole part
   and marked the `*` literal. Fixing the lexer then exposed the other half:
   `glob_paths` stripped the quoted-character marker before matching, so a
   quoted `a'*'` globbed live. The marker now becomes a pattern escape instead.
7. iOS simulators were invisible to the shell build: `ios_simulator` is gated
   `#[cfg(feature = "tauri")]`, so the panel could not see the 11 simulators
   installed. `sim_devices` is the tauri-free half.

Plus, in the terminal itself: pipelines were buffered rather than concurrent
(`yes | head -3` exhausted memory), builtins ignored redirections, redirect
paths resolved against the process cwd instead of the shell's, the lexer
corrupted non-ASCII text, and a wrapped input line left a stale prompt per row.

## Performance

Measured by `vt::throughput`, which compares against a baseline taken in the
same test on the same machine — an absolute MB/s threshold flipped with CI load
and told you about the machine, not the code.

| | debug | release |
|---|---|---|
| plain output | 15.4 MB/s | 27.5 MB/s |
| escape-heavy | 6.8 MB/s | 19.8 MB/s |
| 20k progress redraws | 38 ms (1.9 µs each, O(1)) | |
| full-screen read | 0.41 ms, against a 16 ms frame | |

The old reader loop locked a mutex and cloned a `String` **per character**.

## Open

1. ~~**Run it on Windows.**~~ **Done, 2026-10-13.** It builds and runs on
   Windows 10 Pro (stable-x86_64-pc-windows-msvc, MSVC 14.51): `cargo check
   --all-targets` and `cargo build` both clean in under six minutes, the shell
   starts, and the iOS Studio panel comes up live. Two things had to be fixed
   to get there, both recorded below. All four targets also type-check from
   macOS —

   ```bash
   cd src-tauri && for t in x86_64-pc-windows-msvc aarch64-pc-windows-msvc \
       x86_64-unknown-linux-gnu; do
     cargo check --lib --no-default-features --target $t
   done
   ```

   — and the portability audit found one platform API in the whole subsystem,
   already `#[cfg(unix)]`-guarded. But a clean cross-check is not a run.
   Commands are in `TERMINAL-HANDOFF.md`; read `terminal::profile` output first.
2. One test flake seen once in roughly a dozen full runs, never reproduced.
   Suspect a temp-directory collision between parallel tests if it returns.

### Launching it on Windows

A GPU app cannot be started over SSH. OpenSSH runs in session 0, which has no
desktop and no GPU, so window creation fails with
`DXGI_ERROR_NOT_CURRENTLY_AVAILABLE (0x887A0022)` and the process exits 101.
That is the environment, not the code — the same binary runs fine once it is
launched in the logged-in user's session (a `schtasks /ru <user> /it` task, or
simply double-clicking it).

Worth knowing when checking whether it started: gpui does not create its window
on the main thread, so `Get-Process` reports an empty `MainWindowTitle` and a
zero `MainWindowHandle` even while the window is on screen. Screenshot it rather
than trusting those fields.

## Closed since the last pass

- **The window fix is confirmed.** `./src-native/target/debug/vscodium-rust`
  launches with its traffic lights drawn, which is the thing `titlebar: None`
  used to remove: dropping `NSWindowStyleMask::Titled` takes the close /
  minimise / zoom buttons, and fullscreen and resize with them. Driving
  fullscreen from a script needs an Accessibility grant this machine has not
  given `osascript`, so that part is still eyes-only.
- **Brace expansion** (`shell::brace`): `{a,b}`, `{1..9}`, `{1..9..2}`,
  `{a..e}`, nesting, descending ranges, bash's zero padding. Runs before every
  other expansion, on unquoted literal text only, so `x='{a,b}'; echo $x` and
  `echo '{a,b}'` both keep their braces. Anything that is not a group — `{a}`,
  `{}`, `{1..}`, `{ab..e}`, a zero step, an unbalanced brace — is left exactly
  as written.
- **Dead CI files.** `.github/workflows/*` removed; the repo is on GitLab.

## Housekeeping

Disk went from 986 MiB free to 15 GiB by removing regenerated build artifacts
(`target/debug/incremental` in both crates, a stale release target). Nothing in
either project's source was touched; both stay incrementally buildable.

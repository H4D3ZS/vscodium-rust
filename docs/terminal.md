# Native terminal

The terminal opens an interactive shell or coding harness in a portable PTY. The IDE paints its screen with GPUI and follows the selected IDE theme.

```text
crates/terminal/src/
  vt.rs                     Grid, cursor, alternate screen, 10,000-line history
  vt/parser.rs              vte callbacks and VT control dispatch
src-native/src/
  terminal_pty.rs           Spawn and reap PTY processes, read and write bytes
  terminal_pty/screen.rs    Apply viewport dimensions to the PTY and grid
  panels/terminal/
    screen.rs               Focusable TerminalScreenView and cursor timer
    screen/paint.rs         TerminalScreenElement, font metrics and row cache
    screen/input.rs         Selection, keyboard clipboard and scrollback search
    screen/scroll.rs        Row offset adapter for the GPUI scrollbar
    launcher.rs             Agent launcher and terminal status bar
crates/engine/src/domain/acp/
  harnesses.rs              GitHub harness commands
  registry.rs               Installed ACP presets and user configuration
```

## Rendering loop

1. The PTY reader blocks on a background thread, feeds chunks to `vte`, and advances a screen revision. The workbench checks that revision on its visible-terminal cadence and schedules a redraw when output changes.
2. `TerminalScreenElement::prepaint` measures the advance of **M** in the chosen monospace font. Row height is the ceiling of ascent plus descent plus two pixels. Subtract padding from the element bounds and divide by those metrics to get columns and rows. The grid starts at the bounds origin plus padding. The PTY and emulator receive the same dimensions. Prepaint copies only the rows in the viewport.
3. Paint groups adjacent cells with the same background into quads. It shapes foreground styles as GPUI text runs and caches the result by row content and block-cursor position. Segments start at their exact grid columns. A wide glyph occupies two columns and its continuation cell emits no glyph. Selection and cursor quads share those coordinates.
4. The terminal view holds the selection, scroll position and focus. Mouse wheel movement and the GPUI scrollbar use the grid's row offset. The workbench sends input to the active PTY. A focused visible cursor blinks on a timer and honors VT block, beam and underline shapes.

## Keyboard and agents

Use **Ctrl+Shift+T** and **Ctrl+Shift+W** to open or close a tab, **Ctrl+Shift+C/V** for clipboard actions, and **Ctrl+Shift+F** to search. Press Enter for the next match and Escape to close search. The shortcuts also recognize the platform modifier on macOS.

**Terminal → Agents** launches an installed Codex, Goose, Grok Build or Codewhale binary in its own tab. Agent Chat supports Goose, Grok Build, Codewhale, Basis and Codex over ACP. Codex ACP uses the optional Rust adapter. Each harness uses its own setup and credentials.

| Harness | Source |
|---|---|
| Codex | [OpenAI Codex](https://github.com/openai/codex) · [Rust Codex ACP adapter](https://github.com/manaflow-ai/cmux-codex-acp) |
| Goose | [Goose ACP](https://github.com/aaif-goose/goose/blob/main/documentation/docs/gdk/acp/index.md) |
| Grok Build | [Rust source](https://github.com/xai-org/grok-build) · [ACP command](https://docs.grok.com/build/cli/headless-scripting#ACP) |
| Codewhale | [Rust source and commands](https://github.com/codewhale-hq/Codewhale) |
| Basis | [Rust source and commands](https://github.com/oops-rs/basis) |

The launcher uses binaries already on the executable search path. User-installed ACP adapters can still be registered in the IDE config directory under `vscodium-rust/acp_agents.json`. The config accepts an `agents` array with `id`, `name`, `command`, `args` and optional `env` properties. This is also how to add Claude Code or Gemini ACP adapters.

The compact terminal layout draws inspiration from [Microcodex](https://github.com/paoloanzn/microcodex).

## Remaining work

Split panes, animated tab transitions, and a dedicated terminal TOML configuration are pending. The grid handles two-column CJK characters and single-code-point emoji. Combining marks and multi-code-point emoji clusters still need grapheme-aware cells. Rendering uses a 16 ms polling cadence while the terminal is visible and skips unchanged output. Frame rate and visual behavior still need measurement on a live GPUI window.

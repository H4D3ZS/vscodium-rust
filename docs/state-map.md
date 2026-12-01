# State map (`src-native/src/state/`)

`HadesNativeState` (alias `AppState`) is the root. Each feature owns a sub-struct, with
its methods in the same-named file. Cross-feature methods stay on the root as
coordinators. Fields are reached as `state.<group>.<field>`.

## Sub-states (fields owned)

| Group (`state.x`) | Struct | File | Holds |
|---|---|---|---|
| `terminal` | `TerminalState` | `terminal.rs` (+`terminal_blocks.rs`, `terminal_input.rs`) | PTY sessions, Warp blocks, history, prompt/caret, shell, cwd, filter |
| `editor` | `EditorState` | `tabs.rs` | tabs, active idx, split editor, secondary tabs |
| `find` | `FindState` | `find.rs` | find/replace bar |
| `lang` | `LanguageState` | `lsp.rs` | LSP manager, native ext host, code actions, rename, references, minimap, multi-cursor, hover |
| `chat` | `ChatState` | `chats.rs` (+`threads.rs`) | composer, messages, threads, turn buffers, edit/regenerate, proposals |
| `trajectory` | `TrajectoryState` | `chats.rs` | trajectory panel filter |
| `models` | `ModelState` | `model_routing.rs` | agent mode/model, API keys, BYOK listings, provider |
| `inference` | `InferenceState` | `inference.rs` (+`kortex_launch.rs`) | Kortex server, backend, routing |
| `settings` | `SettingsState` | `settings.rs` | prefs: theme, font, auto-save, agent knobs, settings UI |
| `workspace` | `WorkspaceState` | `workspace.rs` (+`workspace_rules.rs`) | root, file tree, recents, trust, reload |
| `layout` | `LayoutState` | `layout.rs` | sidebars, active tabs, panel sizes, focus, resizing |
| `automation` | `AutomationState` | `automations.rs` | scheduled runs + draft |
| `whiteboard` | `WhiteboardState` | `automations.rs` | board + pen |
| `devices` | `DeviceState` | `devices.rs` | Android AVDs, mobile build, vphone, CUA probe |

Already-separate panel states stay as fields of the root: `search`, `scm`, `problems`,
`output`, `debug`, `test_explorer`, `run_configs`, `ports`, `jobs`, `logcat`, `browser`,
`vector_search`, `mcp_store`, `outline`, `keybindings`, `local_ai`, `acp`, `remote`,
`build_studio`, `proposals` (in chat).

Still on the root (no owning feature yet): `services`, `theme`, `session_dir`,
`global_rules`, `agent_hooks`, `specs_*`, `usage`, `update_*`, `agent_profiles`,
`active_profile`, `canvases`, `text_capture`, `pending_tool_permission`, `status_message`,
`context_menu`, `toast_manager`, `inline_edit`, `inference_health`, `vision_chat_enabled`,
`vsx`, `extensions_category`.

## Free-standing logic (no `AppState` access)

`kortex_launch.rs` (where the llama-server and GGUF live), `ai_stream.rs` (stream chunk
handler, bounded by `append_capped`), `web_research.rs`, `text_capture.rs` (key editing),
`loaders.rs`, `types.rs` (prefs/session structs), `init.rs` (assembly).

## Methods touching several groups (coordinators on the root)

- `send_ai_prompt` (`ai_prompt.rs`): chat + models + inference + settings + workspace + editor + lang.
- `execute_terminal_command`, `run_warp_command` (`terminal.rs`): terminal + scm + layout.
- `open_workspace`, `close_workspace`, `reload_workspace` (`workspace.rs`): workspace + editor + chat + lang + terminal.
- `save_session`, `load_session_from`, `restore_session_*` (`session.rs`): editor + layout + workspace.
- `load_preferences`, `save_preferences`, `set_theme` (`settings.rs`): settings + layout + models + terminal.
- `poll_engine_events`, `poll_ai_turn`, `apply_proposal` (`engine_events.rs`): chat + editor + workspace.
- `open_file`, `close_tab` (`tabs.rs`): editor + lang + workspace + layout.
- `set_agent_model`, `resolve_ai_provider_and_url` (`model_routing.rs`): models + inference + settings.
- `start_kortex_server` (`inference.rs`): inference + models + workspace.
- `handle_text_capture` (`text_capture.rs`): routes into ~20 fields across groups.

## Memory caps (do not remove when moving code)

`STREAM_BUF_CAP`, `THOUGHT_BUF_CAP`, `STREAM_VIEW_BYTES`, `CHAT_WINDOW_MESSAGES`,
`CLASSIC_VISIBLE_LINES` live in `mod.rs`; `append_capped` is used only in `ai_stream.rs`;
terminal block caps in `terminal_blocks.rs` (`trim_blocks`) and `terminal.rs`
(`sync_classic_screen` scrollback copy).

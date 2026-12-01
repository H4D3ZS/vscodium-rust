---
name: re-electron
description: Investigate Electron apps from an app.asar with re_* tools - package.json, entry points, module map, preload/contextBridge/IPC trust boundaries, risky webPreferences.
---

# Electron / JavaScript apps

Adapted from REA's JavaScript-application guidance (MIT, morluto; see
`NOTICE.md`). Read `re-investigate` first.

Target: an `.asar` file (e.g. `Contents/Resources/app.asar`, `resources/app.asar`).
The archive is read in memory, with header, entry-count, depth and per-file
caps; nothing is extracted to disk and no code is run.

1. `re_inspect`: name, version, `entry_point` (package.json `main`),
   dependencies, external modules imported, IPC channel list.
2. `re_list what=entries filter=imports`: per-file module map
   (`imports main.js -> electron, child_process, ...`). Relative specifiers are
   internal edges; the rest are external. Unpacked members (`, unpacked`) live
   in `app.asar.unpacked` and are not read.
3. `re_findings filter=boundary`: the trust boundary, with file and offset:
   - `contextBridge.exposeInMainWorld(name)`: API the page can call. Everything
     reachable from it is attack surface for any content the window loads.
   - `ipcMain.handle/on(channel)` vs `ipcRenderer.invoke/send(channel)`: match
     channels on both sides. A main-side handler that reaches `child_process`,
     `fs` or `shell` is the high-value path; read its source evidence.
   - `preload:` lines show which window gets which preload.
4. `re_findings filter=electron`: `nodeIntegration: true`, `contextIsolation:
   false`, `webSecurity: false`, `sandbox: false`, `enableRemoteModule`,
   `shell.openExternal`, remote `loadURL`. Each is a lexical match: confirm the
   value applies to the window that loads untrusted content before concluding.
5. `re_strings filter=<theme>` for URLs, API hosts, keys, feature flags.

## Cautions

- Scanning is lexical: minified, bundled or dynamically built `require` calls
  can hide edges. Absence in the map is not absence in the app.
- Only first-party `.js/.mjs/.cjs` outside `node_modules` is scanned for
  boundaries; dependencies are listed, not analyzed.
- Native `.node` addons appear in the entry list; treat them with `re-native`
  after extracting them yourself under user approval.
- Runtime state (which URLs windows actually load, CSP applied) is unknown here.

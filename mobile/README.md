# VSCodium Rust Mobile

A standalone mobile IDE: edit projects, run code, and chat with a model that
runs on the phone. No account, subscription or API key.

## License

This app (everything under `mobile/`) is licensed under the
**GNU General Public License v3.0** (see `LICENSE`). It bundles and drives GPL
software (proot, Alpine Linux userland tools), which is why the app is GPL.
The desktop IDE elsewhere in this repository keeps its own license
(`/LICENSE`, `/COMMERCIAL-LICENSE.md`); this change does not relicense it.

## Status: what was tested

Verified on a Mac: `flutter analyze`, `flutter test`, and
`flutter build ios --simulator --debug`.

**Not run on any device or emulator** (no Android SDK or phone was available):
the Android build, the proot runtime, the PTY terminal, llama.cpp inference,
real model downloads from Hugging Face, WebView previews, file import/export
and share. Treat those code paths as written to spec but unproven.

## On-device AI

- Engine: [`llamadart`](https://pub.dev/packages/llamadart) 0.23.1 (llama.cpp
  through Dart FFI, Android + iOS, MIT, released this week). Its native
  backend runs the model on its own background isolate and streams tokens, so
  the UI thread is never blocked. Alternatives rejected: `fllama` (last release
  2024-11), `llama_sdk` (2025-05), `llama_cpp_dart` (not a plugin: you build and
  ship the native libraries yourself).
- `LlamaChatBackend` adapts any `LocalEngine` to the existing `ChatBackend`
  interface, so chat, cancel and history work unchanged. `RoutingChatBackend`
  picks it or the OpenAI-compatible backend per request.
- Model manager (Settings > On-device > Download and manage models): reads
  device RAM (`device_info_plus`), grades each model as recommended, tight or
  too large, downloads with resume (`Range`) and sha256 verification, shows
  storage use and deletes models. The catalog (Qwen2.5-Coder 1.5B/3B, Llama
  3.2 1B/3B, Gemma 3 1B, all Q4_K_M) uses repo, file name, size and sha256 read
  from the Hugging Face tree API.
- Settings: **On-device** or **Remote endpoint**.

## Run engine

### Android: proot + Alpine

Android 10+ (apps targeting API 29+) cannot `exec` a file the app itself wrote
(W^X). Termux avoids this by targeting API 28, which rules out current Play
Store distribution. So this app keeps a modern target SDK and uses the
UserLAnd-style approach:

1. `proot` ships inside the APK as `libproot.so` (plus `libproot-loader.so`,
   `libtalloc.so`, `libandroid-shmem.so`) in `jniLibs/arm64-v8a`. Files in the
   native-library dir are executable. `android:extractNativeLibs="true"` and
   `useLegacyPackaging` keep them unpacked. These are Termux's `proot`
   5.1.107.102 builds (GPLv2); `tool/fetch_proot.sh` re-downloads them and
   checks the sha256 from the Termux package index.
2. On first use the app downloads the Alpine `minirootfs` (about 4 MB; sha256
   from Alpine's `latest-releases.yaml`), unpacks it under the app's files dir
   and runs everything through `proot -0 -r <rootfs>`. The projects folder is
   mounted at `/projects`.
3. Packages are installed on demand with `apk` (python3, nodejs, clang, git).

Why not a Termux bootstrap: its binaries are built for the
`/data/data/com.termux` prefix and need exec from the data dir. Why not Debian:
the rootfs is about 10x larger; Alpine is enough for these tools. Limits: proot
is slower than native (ptrace), and Dart has no musl build, so Dart projects
cannot run here. The app is arm64 only.

### Terminal and Run

`xterm` + `flutter_pty` give multiple terminal sessions. **Run** detects the
project type from root files (python, node, web, c; dart is detected but not
runnable) and runs it in a new terminal tab. Dev servers (Vite, Express, Next,
Flask, `http.server`) get a WebView preview of `localhost:<port>`.
The manifest sets `usesCleartextTraffic` so the WebView can load `http://localhost`.

### iOS

`IosRuntime` is a stub. It previews a project's static `index.html` in a
WebView and answers "Running code is not supported on iOS yet" for everything
else; Terminal and Git show as unavailable. Plan for a real runtime: an
iSH-style x86 usermode emulator running an Alpine rootfs (GPLv3 is why the app
is GPL). iOS forbids JIT and exec of downloaded code, so the emulator must be
an interpreter; expect it to be much slower than Android. Out of scope for
this pass.

## IDE features

Editor tabs, search across files, command palette (quick open plus actions),
file delete / import / export (share sheet), chat history persisted and capped
(100 messages / 400k characters), and git (clone, status, commit, pull, push)
through the runtime's `git`. Pushes cannot prompt: use a token in the remote
URL or configure a credential helper in the terminal. `node_modules`, `.git`,
`.venv` and `__pycache__` are hidden from the file tree.

## Connect to your desktop

Choose **Remote endpoint**, enter the server's address under **Settings** and
press **Test connection**. Any OpenAI-compatible server works. The phone cannot
reach a server that only listens on `127.0.0.1`.

| Server | Port | Making it reachable from the LAN |
|---|---|---|
| LM Studio | 1234 | Enable "Serve on Local Network" |
| llama-server | 8080 by default | Start with `--host 0.0.0.0` |
| Akashic proxy | 8891 | Start with `--host 0.0.0.0` |
| Kortex retrieval (started by the IDE) | 1536 | Binds loopback only; needs your own LAN forwarder or tunnel |

Anyone who can reach an exposed server can use it. Do this only on a network
you trust, and prefer a server that requires a token or a VPN such as
WireGuard. Over plain `http`, prompts, files and tokens are not encrypted.

## Develop

```sh
flutter pub get
flutter analyze
flutter test
flutter run
sh tool/fetch_proot.sh   # only to refresh the bundled proot
```

`lib/features/<feature>/{domain,data,presentation}` plus `lib/core`. Domain
code is plain Dart; widgets reach HTTP, disk and processes only through
Riverpod providers. Features: `chat`, `editor`, `workspace`, `settings`,
`local_ai`, `runtime`, `git`.

`lib/core/theme/sdk_material_scope.dart` is a temporary bridge: the app uses
`material_ui`, while `flutter_markdown_plus` and `re_editor` still read the
theme of the deprecated SDK Material library.

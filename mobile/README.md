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
  device RAM (`device_info_plus`), grades each model against its memory
  rating, downloads with resume (`Range`), checks sha256 and the GGUF magic
  bytes, shows storage use and deletes models. Catalog sizes and hashes were
  read from the Hugging Face tree API.
- Default by memory: 8 GB+ gets **Qwen3.5-4B IQ4_XS** (2.48 GB, from
  `unsloth/Qwen3.5-4B-GGUF`); Q4_K_M (2.74 GB) is the 12 GB+ option and Q3_K_M
  (2.29 GB, lower quality) a 6 GB option that is never suggested. Smaller
  devices keep Qwen2.5-Coder 1.5B (4 GB) or 3B (6 GB), or Llama/Gemma 1B.
- Context: 8192 tokens on devices with 8 GB or more, 4096 below. The prompt
  is the GGUF's own chat template, applied by llama.cpp; the app builds none.
- Thinking: a per-model switch, off by default (slow on a phone). It sets the
  template option `enable_thinking`, which is how the Qwen3.5 card and
  Unsloth's guide switch it; llamadart exposes it as `enableThinking`.
- Vision: llamadart 0.23.1 supports a multimodal projector
  (`LlamaModel(source, projector: ...)`, `LlamaImageContent`). Qwen3.5 entries
  have a "Screenshots (vision)" switch, off by default, that also downloads
  `mmproj-F16.gguf` (0.67 GB). With it on and the model selected, chat shows
  an "Attach screenshot" button. The projector file is shared by every
  Qwen3.5-4B quantisation, so switching it off removes it for all of them.
  Screenshots are not kept in saved chat history. Not run on a device.
- Add model: a Hugging Face repo plus file (size and sha256 from the tree
  API), or a direct `https://` link to a `.gguf` (size from a HEAD request; an
  optional sha256, otherwise shown as "unverified" with the hash computed and
  stored after download). Entries persist and can be removed.
- Fine-tune slot: set `fineTuneRepo` and `fineTuneFile` in
  `lib/features/local_ai/domain/catalog_entries.dart` and the "Phone Coder"
  entry appears and becomes the 8 GB+ default. See `docs/finetune.md`.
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

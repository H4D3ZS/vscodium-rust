# VSCodium Rust — mobile companion

Chat with models running on your own hardware, and edit files on your phone.
No account, subscription or API key.

## Connect to your desktop

Enter the server's address under **Settings** and press **Test connection**.
Any OpenAI-compatible server works. The phone cannot reach a server that only
listens on `127.0.0.1`.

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
```

`lib/features/<feature>/{domain,data,presentation}` plus `lib/core`. Domain
code is plain Dart; widgets reach HTTP and disk only through Riverpod
providers.

`lib/core/theme/sdk_material_scope.dart` is a temporary bridge: the app uses
`material_ui`, while `flutter_markdown_plus` and `re_editor` still read the
theme of the deprecated SDK Material library.

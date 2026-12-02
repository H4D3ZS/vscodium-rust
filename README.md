# VSCodium-Rust

A local-first AI IDE in pure Rust on [gpui](https://www.gpui.rs/). No Electron, no WebView, no JS.
Local models run through [Lemonade](https://github.com/lemonade-sdk/lemonade) (AMD-first); no account or subscription needed.

- **Editor:** LSP (native Rust JSON/YAML/CSS/HTML servers, plus Open VSX servers), debugger (DAP), git, terminal, tab completion.
- **Agents:** built-in agent loop on local models; external agents (Claude Code, Codex, Gemini) over ACP.
- **Extensions:** `.rs-vsix`, Rust extensions built locally and run sandboxed. See [docs/extensions.md](docs/extensions.md).
- **Security:** bug-bounty and pentest tooling, reverse-engineering workbench, offline bug-bounty knowledge base. Authorized targets only, see [SECURITY.md](SECURITY.md).
- **Mobile dev:** Flutter / React Native build and run, iOS device tools. See [docs/mobile.md](docs/mobile.md).

## Build

```bash
git clone --recursive https://github.com/H4D3ZS/vscodium-rust.git
cd vscodium-rust
cargo xtask setup      # pinned third-party tools, built from source
cargo run              # the IDE (release: cargo build --release)
```

Optional local AI: `lemonade serve` (port 13305). Avoid 2-bit quants; they fail at tool calling.
Details: [docs/third-party.md](docs/third-party.md) · [docs/build-macos.md](docs/build-macos.md) · [docs/release.md](docs/release.md).

## Contributing

Publish topic branches with `sh scripts/push-branch.sh` and open pull requests to `main`.
Rules and layout: [CONTRIBUTING.md](CONTRIBUTING.md), [docs/architecture-v2.md](docs/architecture-v2.md).

## License

MIT ([LICENSE](LICENSE)); `mobile/` is GPLv3. Third-party licenses: [docs/third-party.md](docs/third-party.md).

Built on [gpui](https://www.gpui.rs/), [VSCodium](https://vscodium.com/), [Lemonade](https://github.com/lemonade-sdk/lemonade), [go-ios](https://github.com/danielpaulus/go-ios) and [ldid](https://github.com/ProcursusTeam/ldid).
Mobile builds reimplement ideas from [ios-builder](https://github.com/MobAI-App/ios-builder) (MIT, no code vendored).
iPhone emulation builds on [vphone-cli](https://github.com/Lakr233/vphone-cli) by Lakr233 and [darwin-vm](https://github.com/jprx/darwin-vm) by jprx (both MIT).

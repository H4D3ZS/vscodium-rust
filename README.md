<p align="center">
  <img src="./crates/engine/icons/vscodium-rust-velocity-shard-prism.svg" width="96" height="96" alt="vscodium-rust Velocity Shard logo" />
</p>
<h1 align="center">vscodium-rust</h1>
<p align="center">A pure-Rust, local-first IDE for offensive security research, bug-bounty hunting, and CTF — with a full mobile, web, and desktop dev workspace and local AI.</p>

## What you get

- **Mobile-first.** Build and run Flutter and React Native projects, work with Android emulators and iOS devices, and mirror the iOS Simulator on macOS. [Mobile guide](docs/mobile.md)
- **Web and backend.** Run Laravel for Rust development tasks for the server, queue, and Vite. Work on React and TypeScript frontends with native language servers for HTML, CSS, JSON, and YAML. [Rust and Laravel guide](docs/rust-projects.md)
- **Desktop and native.** Build, test, and debug native projects with Cargo tasks, language servers, a debugger, Git, and the integrated terminal. [Project tasks](docs/rust-projects.md)
- **Local AI and extensions.** Run local models with Lemonade without a subscription, connect MCP servers and coding agents, and install sandboxed Rust extensions. [Agents and terminal](docs/terminal.md) · [Extensions](docs/extensions.md)
- **Offensive security & bug bounty.** Mobile app analysis (`mobhunt`), security testing (`sentinel`), reverse engineering with IDA/Ghidra (`re`), DAST + intercept proxy, and an offline bug-bounty knowledge base — all scoped to authorized targets via built-in engagement/approval control. [For AI agents](AGENTS.md) · [Security policy](SECURITY.md)

## Build

```bash
git clone --recursive https://github.com/H4D3ZS/vscodium-rust.git
cd vscodium-rust
cargo xtask setup      # pinned third-party tools, built from source
cargo run              # the IDE (release: cargo build --release)
```

Start local AI with `lemonade serve` (port 13305). [macOS build guide](docs/build-macos.md) · [Packaging](docs/release.md)

## Contributing

`sh scripts/push-main.sh` runs the repository checks. [Contribution guide](CONTRIBUTING.md) · [Architecture](docs/architecture-v2.md)

## License

The IDE uses the [MIT license](LICENSE). The `mobile/` directory uses GPLv3. [Third-party licenses](docs/third-party.md)

Built on [GPUI](https://www.gpui.rs/), [VSCodium](https://vscodium.com/), [Lemonade](https://github.com/lemonade-sdk/lemonade), [go-ios](https://github.com/danielpaulus/go-ios), and [ldid](https://github.com/ProcursusTeam/ldid). The mobile build draws on [ios-builder](https://github.com/MobAI-App/ios-builder), and iPhone emulation builds on Lakr233’s [vphone-cli](https://github.com/Lakr233/vphone-cli) and jprx’s [darwin-vm](https://github.com/jprx/darwin-vm).

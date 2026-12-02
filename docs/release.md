# Release — Installer build, sidecar bundling, anti-RE, distribution

Produces a downloadable Windows installer with the pure-Rust browser engine
compiled in (no Python, no sidecar), optionally hardened against
reverse-engineering, ready to host on the website.

## 1. Bundle language servers (REQUIRED — zero-config IntelliSense)

```bash
cargo xtask setup            # rust-analyzer (rustup), ripgrep, go-ios, Hermes skills
```

`cargo xtask setup` replaces `fetch-lsp-binaries.ps1` and covers rust-analyzer only. Other
servers (gopls, typescript-language-server + Node, pyright, clangd, ...) are not bundled by
xtask: the IDE finds them on `PATH`; place any you want to ship in `crates/engine/binaries/lsp/<name>/`.
Copied into the release bundle by `cargo xtask package`. First launch also auto-downloads Rust/Go servers into app data if missing.

Mirror the `lsp/` folder on your DO CDN and set `LSP_BUNDLE_MIRROR` for air-gapped builds.

## 2. Browser automation (nothing to build or bundle)

Browser automation is a pure-Rust Chrome DevTools Protocol driver
(`chromiumoxide`) compiled into the binary — there is no sidecar to freeze or
bundle. At runtime it drives an installed Chromium-based browser (Chrome,
Brave, Chromium, or Edge); the first one found is used, or set
`VSCODIUM_BROWSER_BIN` to point at a specific binary.


## 3. Build the installer

```powershell
cargo xtask package
```

This runs `cargo build --release --manifest-path src-native/Cargo.toml`, stages
`release-bundle\` (the binary, `crates\engine\{binaries,bundles}`), and
runs Inno Setup (`installer.iss`). A WiX `.msi` is available via `cargo xtask msi`
(it generates `bundle_components.wxs` from `release-bundle\`). Output: `dist\`.

## 4. Code signing (avoids SmartScreen warnings)

```powershell
signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /a `
  "dist\VSCodium-Rust-Setup.exe"
```

## 5. Host + link on the website

The IDE is **free to download** (works with local Lemonade + your own API keys).
Payment unlocks **Cyber-Ifrit Cloud** managed models (enforced in-app + at the AMD
gateway). So the download link is public:

1. Upload the `-setup.exe` to **GitHub Releases** (tag e.g. `Release-Platforms-Binary`).
2. Set `PUBLIC_DOWNLOAD_URL` in the portfolio `.env` / Netlify to the direct asset URL
   (e.g. `.../releases/download/Release-Platforms-Binary/VSCodium.Rust.IDE_0.1.0_x64-setup.exe`).
   The site's `/download` page uses this; falls back to the same URL baked into `download.astro`.

## 6. macOS (M1) — same flow

`make package-macos` on the Mac → `.dmg` in `dist/`. No sidecar to freeze — the
browser driver is built in. Notarize with `xcrun notarytool`.

---

## Quick ship checklist

```powershell
cargo xtask setup                                                          # once (any OS)
cargo xtask package                                                        # cargo build src-native + Inno Setup installer
```

On Linux/macOS use `make package-deb|package-rpm|package-appimage|package-macos`.
Output lands in `dist\`.

## Bundled runtime

| Component | Location | Notes |
|-----------|----------|--------|
| LSP servers | `crates/engine/binaries/lsp/` | rust-analyzer, gopls, pyright, tsserver |
| Browser automation | built into the binary (`chromiumoxide`) | drives an installed Chrome/Brave/Chromium/Edge; `VSCODIUM_BROWSER_BIN` to override |

## Pre-ship smoke test

1. Open folder → chat → agent edits a file → accept diff
2. **+** new chat tab → close tab with **×** → History → **Restore conversation**
3. `/manus` web mission (headless Chromium launches)
4. Settings → Account → plan card layout
5. Install one Open VSX extension (ESLint or Prettier)
6. F9 breakpoint → debug panel
7. Ctrl+T ghost completion + Tab next-edit toast (if enabled in Settings)

## Optional services (user machine)

- **Lemonade** `:13305` — local models (real llama.cpp)
- **aim-proxy** `:1536` — `.aim` context injection
- Cloud keys in Settings → Providers

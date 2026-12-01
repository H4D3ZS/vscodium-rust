# Security Policy

VSCodium-Rust is a security-research IDE: it ships reverse-engineering, DAST,
proxy/interception, and mobile-audit tooling. Those capabilities are powerful by
design and intended **only for systems you own or are explicitly authorized to
test.** A vulnerability in the IDE itself (not in a target you point it at) is
what this policy covers.

## Supported versions

| Version | Supported |
|---------|-----------|
| `1.0.x` | ✅ |
| `< 1.0` | ❌ |

Fixes land on `main` first and are backported to the latest `1.0.x` as needed.

## Reporting a vulnerability

**Do not open a public issue for a security vulnerability.**

Use GitHub's private vulnerability reporting:
**https://github.com/H4D3ZS/vscodium-rust/security/advisories/new**

Please include:

- affected component (e.g. the agent loop, the intercept proxy, the LSP bridge,
  an MCP integration, the updater) and version / commit,
- a reproduction (steps, and a minimal input/project if relevant),
- impact (what an attacker gains, and whether user interaction is required),
- any logs or a crash backtrace (`RUST_BACKTRACE=1`).

### What to expect

- **Acknowledgement:** within 5 business days.
- **Triage & severity:** within 10 business days, using CVSS v3.1.
- **Fix window:** critical/high issues are prioritized; we aim to ship a fix or
  mitigation before any public disclosure and will keep you updated.
- **Credit:** we're happy to credit you in the advisory and release notes unless
  you prefer to remain anonymous.

## Scope

In scope:

- memory-safety or RCE in the native process (editor, agent harness, terminal,
  LSP, extension host (.rs-vsix processes), PTY, file watching),
- the auto-updater and signature/verification path,
- local credential / token handling (MCP keys, API tokens, SSH material),
- the local inference client and any network it initiates on the user's behalf,
- path traversal or sandbox escape when opening a workspace or extension.

Out of scope:

- findings produced *by* the security tooling against a target you aimed it at
  (that's the tool working — report those to the target's owner),
- issues requiring a malicious OS account already able to run arbitrary code,
- the `kortex/` submodule (separate repo, report there),
- hosted Cyber-Ifrit services (not part of this repository).

## Safe-harbor

We will not pursue or support legal action against researchers who act in good
faith under this policy: testing only their own installation, avoiding privacy
violations and service disruption, and giving us reasonable time to remediate
before public disclosure.

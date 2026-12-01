# MASTG Skills — Mobile App Security Testing Skills for Claude Code & VSCodium

A shareable collection of [Claude Code Agent Skills](https://code.claude.com/docs/en/skills) and IDE tooling for mobile application security testing and bug bounty hunting, built on:

- **OWASP MASVS v2** — Mobile Application Security Verification Standard
- **OWASP MASTG** — Mobile Application Security Testing Guide
- **Offensive iOS Exploitation** — Runtime instrumentation, dynamic hooks, Mach-O reversing, and API attack chains
- **NowSecure** — Secure Mobile Development best practices

---

## Skills Catalog

### 1. Offensive Attack Playbooks & Methodologies

Offensive-focused workflows, runtime attack vectors, Mach-O binary analysis, and bug bounty hunting playbooks:

| Skill | Focus | Description |
|---|---|---|
| [ios-runtime-attack](skills/ios-runtime-attack/) | Frida & ObjC/Swift Runtime | Dynamic hooking, argument/return tampering, method swizzling, memory inspection, and security control bypasses |
| [ios-binary-analysis](skills/ios-binary-analysis/) | Mach-O & IPA Static Analysis | Class-dump, entitlement review, cryptographic key hunting, string extraction, security mitigations check (PIE, ARC, Stack Canaries) |
| [frida-playbook](skills/frida-playbook/) | Ready-to-Fire Scripts | Tested Frida scripts for SSL unpinning, biometric bypass, jailbreak detection evasion, Keychain dump, and crypto tracing |
| [api-security-attack](skills/api-security-attack/) | Mobile API & Backend | BOLA / IDOR exploitation, broken object-level authorization, JWT attacks, mass assignment, GraphQL flaws, and rate limit bypasses |
| [ios-data-exfil](skills/ios-data-exfil/) | Data Exposure & Leaks | Keychain item dumping, NSUserDefaults leaks, unprotected SQLite/CoreData analysis, pasteboard exposure, and app group leaks |
| [ios-webview-attack](skills/ios-webview-attack/) | WKWebView & Bridges | JavaScript bridge abuse (`WKScriptMessageHandler`), XSS escalation, `file://` scheme escapes, and cookie theft |
| [ios-deeplink-attack](skills/ios-deeplink-attack/) | URL Schemes & Universal Links | Custom URL scheme hijacking, Universal Link validation bypass, parameter injection, OAuth token theft, and open redirects |

### 2. MASVS v2 Security Audit Skills

Static and architectural audits mapped directly to OWASP MASVS v2 control categories:

| Skill | MASVS Category | Description |
|---|---|---|
| [secure-storage-audit](skills/secure-storage-audit/) | MASVS-STORAGE | Audit data-at-rest: Keychain accessibility, sandbox storage, logs, backups, clipboard, keyboard cache |
| [crypto-review](skills/crypto-review/) | MASVS-CRYPTO | Review cryptographic algorithms, hardcoded secret keys, RNG quality, and cipher modes |
| [auth-assessment](skills/auth-assessment/) | MASVS-AUTH | Assess authentication flows, LocalAuthentication biometrics, session management, and step-up auth |
| [network-security-check](skills/network-security-check/) | MASVS-NETWORK | Check TLS configuration, certificate pinning, ATS exceptions, and cleartext HTTP transmissions |
| [platform-interaction-review](skills/platform-interaction-review/) | MASVS-PLATFORM | Review IPC, WebViews, deep links, Content Providers / Activities (Android), and UI privacy protection |
| [code-quality-scan](skills/code-quality-scan/) | MASVS-CODE | Scan dependencies, input validation, memory safety, injection flaws, and platform SDK versions |
| [resilience-assessment](skills/resilience-assessment/) | MASVS-RESILIENCE | Assess jailbreak/root detection, debugger detection (ptrace/sysctl), dynamic integrity, and symbol obfuscation |
| [privacy-audit](skills/privacy-audit/) | MASVS-PRIVACY | Audit permissions, device tracking (IDFA/GAID), tracking transparency consent, and data minimization |

### 3. Planning & Compliance Skills

High-level threat modeling, penetration testing planning, and secure development guidance:

| Skill | Description |
|---|---|
| [mobile-threat-model](skills/mobile-threat-model/) | Generate STRIDE threat models mapped to MASVS controls with NowSecure risk tiering |
| [masvs-checklist](skills/masvs-checklist/) | Generate tailored MASVS v2 compliance checklists with MASTG test mappings |
| [secure-mobile-dev-guide](skills/secure-mobile-dev-guide/) | Interactive secure development guidance with code examples for Android and iOS |
| [mobile-pentest-plan](skills/mobile-pentest-plan/) | Generate comprehensive penetration testing plans based on MASTG methodology |

---

## Installation & Integration

### Option 1: Native VSCodium IDE Integration

Skills in `mobile-security-skills/skills` are automatically recognized by the IDE's internal Agent engine, Hermes skills catalog, and APEX security panel:

1. Launch `vscodium-rust` (or the desktop IDE).
2. Open the **Devices** sidebar -> Select **Security** subtab.
3. Choose your target connected iPhone or test app bundle.
4. Execute audit scans or MASVS exploit modules directly from the GUI.
5. In the Agent Chat, query any mobile security skill directly (e.g. `/ios-runtime-attack`, `/frida-playbook`).

### Option 2: Project Plugin for Claude Code

Add to your project's `.claude/settings.json`:

```json
{
  "plugins": [
    "./mobile-security-skills"
  ]
}
```

### Option 3: Copy into Your Project

```bash
cp -r mobile-security-skills/skills/* /path/to/your-project/.claude/skills/
```

### Option 4: Personal Skills Directory

```bash
cp -r mobile-security-skills/skills/* ~/.claude/skills/
```

---

## Usage Examples

Skills are automatically triggered by the AI assistant when discussing mobile security or executing security checks, or invoked explicitly:

```bash
# Offensive iOS attack playbooks
/ios-runtime-attack "Inspect authentication logic on com.target.app using Frida"
/frida-playbook "Generate SSL pinning bypass and Keychain dump scripts for target"
/ios-binary-analysis "Analyze extracted IPA Mach-O binary for exported symbols and entitlements"
/api-security-attack "Hunt for BOLA/IDOR vulnerabilities in mobile REST/GraphQL endpoints"
/ios-deeplink-attack "Analyze registered CFBundleURLSchemes for parameter injection"
/ios-webview-attack "Test WKScriptMessageHandler bridge for remote code execution"

# MASVS Audits
/secure-storage-audit ./path/to/mobile/app
/crypto-review ./path/to/mobile/app
/network-security-check ./path/to/mobile/app
/resilience-assessment ./path/to/mobile/app

# Compliance & Planning
/masvs-checklist ./path/to/mobile/app
/mobile-threat-model ./path/to/mobile/app
/mobile-pentest-plan ./path/to/mobile/app
```

---

## References

- [OWASP MASVS v2](https://mas.owasp.org/MASVS/)
- [OWASP MASTG](https://mas.owasp.org/MASTG/)
- [OWASP MAS Checklist](https://mas.owasp.org/checklists/)
- [Frida Instrumentation Toolkit](https://frida.re/)
- [NowSecure Secure Mobile Development](https://github.com/nowsecure/secure-mobile-development)
- [Claude Code Skills Documentation](https://code.claude.com/docs/en/skills)

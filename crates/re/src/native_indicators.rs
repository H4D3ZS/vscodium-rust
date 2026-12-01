//! Suspicious-indicator heuristics for native binaries. Each result is a
//! finding with its evidence and an explicit statement of what it cannot show:
//! an API name or string is a capability hint, not proof of behaviour.

use crate::model::{Confidence, Evidence, Finding, Report, Severity};

/// (title, severity, API names). A rule fires when >= `min` of them are imported.
const API_RULES: &[(&str, Severity, usize, &[&str])] = &[
    (
        "Process injection APIs",
        Severity::High,
        2,
        &[
            "VirtualAllocEx",
            "WriteProcessMemory",
            "CreateRemoteThread",
            "NtUnmapViewOfSection",
            "SetThreadContext",
            "QueueUserAPC",
            "NtWriteVirtualMemory",
        ],
    ),
    (
        "Anti-debugging APIs",
        Severity::Medium,
        1,
        &[
            "IsDebuggerPresent",
            "CheckRemoteDebuggerPresent",
            "NtQueryInformationProcess",
            "OutputDebugStringA",
            "ptrace",
        ],
    ),
    (
        "Keystroke / input capture APIs",
        Severity::Medium,
        1,
        &[
            "SetWindowsHookExA",
            "SetWindowsHookExW",
            "GetAsyncKeyState",
            "GetKeyboardState",
            "CGEventTapCreate",
        ],
    ),
    (
        "Downloader / network APIs",
        Severity::Low,
        1,
        &[
            "URLDownloadToFileA",
            "URLDownloadToFileW",
            "InternetOpenA",
            "InternetOpenW",
            "WinHttpOpen",
            "WSASocketA",
            "WSASocketW",
            "connect",
            "getaddrinfo",
        ],
    ),
    (
        "Crypto APIs",
        Severity::Info,
        1,
        &[
            "CryptEncrypt",
            "CryptDecrypt",
            "BCryptEncrypt",
            "BCryptDecrypt",
            "CCCrypt",
            "EVP_EncryptInit_ex",
            "EVP_DecryptInit_ex",
        ],
    ),
    (
        "Dynamic code loading",
        Severity::Low,
        2,
        &[
            "LoadLibraryA",
            "LoadLibraryW",
            "GetProcAddress",
            "dlopen",
            "dlsym",
        ],
    ),
    (
        "Process / command execution",
        Severity::Medium,
        1,
        &[
            "CreateProcessA",
            "CreateProcessW",
            "ShellExecuteA",
            "ShellExecuteW",
            "WinExec",
            "system",
            "execve",
            "execl",
            "popen",
            "posix_spawn",
        ],
    ),
    (
        "Registry persistence APIs",
        Severity::Medium,
        1,
        &[
            "RegSetValueExA",
            "RegSetValueExW",
            "RegCreateKeyExA",
            "RegCreateKeyExW",
        ],
    ),
];

/// (title, severity, needle (case-insensitive substring)).
const STRING_RULES: &[(&str, Severity, &str)] = &[
    ("Embedded URL", Severity::Info, "http://"),
    ("Embedded URL", Severity::Info, "https://"),
    (
        "Autorun registry key",
        Severity::Medium,
        "CurrentVersion\\Run",
    ),
    ("Shell invocation string", Severity::Low, "cmd.exe /c"),
    ("Shell invocation string", Severity::Low, "/bin/sh -c"),
    (
        "PowerShell invocation string",
        Severity::Medium,
        "powershell",
    ),
    ("Hardcoded credential hint", Severity::Low, "password="),
    (
        "Private key material marker",
        Severity::High,
        "BEGIN RSA PRIVATE KEY",
    ),
    (
        "Private key material marker",
        Severity::High,
        "BEGIN OPENSSH PRIVATE KEY",
    ),
];

const PACKER_SECTIONS: &[&str] = &[
    "upx0", "upx1", ".upx", ".themida", ".vmp0", ".vmp1", ".aspack", ".petite", ".mpress1",
];

pub fn indicators(r: &mut Report, _data: &[u8]) {
    api_findings(r);
    string_findings(r);
    section_findings(r);
    hardening_findings(r);
}

fn api_findings(r: &mut Report) {
    for (title, sev, min, names) in API_RULES {
        let hits: Vec<String> = r
            .imports
            .iter()
            .filter(|i| {
                names.contains(&i.name.as_str()) || names.contains(&i.name.trim_start_matches('_'))
            })
            .map(|i| {
                if i.library.is_empty() {
                    i.name.clone()
                } else {
                    format!("{}!{}", i.library, i.name)
                }
            })
            .collect();
        if hits.len() >= *min {
            let mut f = Finding::new("api", *title, *sev, Confidence::Medium).limited(
                "imported APIs show capability, not that the code path is reachable or used",
            );
            for h in hits.iter().take(6) {
                f = f.with_evidence(Evidence::text("import table", h));
            }
            r.add(f);
        }
    }
}

fn string_findings(r: &mut Report) {
    let mut found: Vec<Finding> = Vec::new();
    for (title, sev, needle) in STRING_RULES {
        let hit = r
            .strings
            .iter()
            .find(|s| s.text.to_lowercase().contains(&needle.to_lowercase()));
        let Some(h) = hit else { continue };
        if found.iter().any(|f| f.title == *title) {
            continue;
        }
        let f = Finding::new("string", *title, *sev, Confidence::Low)
            .with_evidence(Evidence::at("file", h.offset, h.text.as_bytes()))
            .limited("a string in the file does not show it is used at runtime");
        found.push(f);
    }
    for f in found {
        r.add(f);
    }
}

fn section_findings(r: &mut Report) {
    let mut out = Vec::new();
    for s in &r.sections {
        let ev = || {
            Evidence::text(
                &format!("section {}", s.name),
                &format!(
                    "offset {:#x} size {} entropy {:.2} flags {}",
                    s.offset, s.size, s.entropy, s.flags
                ),
            )
        };
        if PACKER_SECTIONS.contains(&s.name.to_lowercase().as_str()) {
            out.push(
                Finding::new(
                    "packer",
                    format!("Packer section name {}", s.name),
                    Severity::Medium,
                    Confidence::High,
                )
                .with_evidence(ev()),
            );
        } else if s.entropy > 7.2 && s.size > 4096 {
            out.push(Finding::new("packer", format!("High-entropy section {}", s.name), Severity::Medium, Confidence::Medium)
                .with_evidence(ev()).limited("entropy above 7.2 suggests compressed or encrypted data; compressed resources look the same"));
        }
        if s.flags.contains('W') && s.flags.contains('X') {
            out.push(
                Finding::new(
                    "hardening",
                    format!("Writable and executable section {}", s.name),
                    Severity::Medium,
                    Confidence::High,
                )
                .with_evidence(ev()),
            );
        }
    }
    for f in out {
        r.add(f);
    }
}

fn hardening_findings(r: &mut Report) {
    let missing: Vec<&str> = ["aslr", "dep_nx", "nx_stack", "relro", "pie"]
        .into_iter()
        .filter(|k| r.overview.get(*k).is_some_and(|v| v == "false"))
        .collect();
    if !missing.is_empty() {
        let f = Finding::new(
            "hardening",
            "Exploit mitigations absent",
            Severity::Low,
            Confidence::High,
        )
        .with_evidence(Evidence::text(
            "headers",
            &format!("disabled: {}", missing.join(", ")),
        ))
        .limited("derived from header flags only");
        r.add(f);
    }
    if r.imports.is_empty()
        && r.size > 8192
        && r.overview.get("dll").is_none_or(|d| d == "false")
        && r.kind_is_pe()
    {
        let f = Finding::new(
            "packer",
            "No imports in a non-trivial PE",
            Severity::Medium,
            Confidence::Low,
        )
        .limited("also true of hand-written or statically linked binaries");
        r.add(f);
    }
}

impl Report {
    fn kind_is_pe(&self) -> bool {
        self.kind == crate::model::TargetKind::Pe
    }
}

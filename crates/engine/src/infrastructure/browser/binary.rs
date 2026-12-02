//! Cross-platform discovery of a Chromium-family browser binary for CDP.
//!
//! Resolution order: `VSCODIUM_BROWSER_BIN` override, well-known install
//! locations for the host OS, then the executable names on `PATH`.
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Env var that pins an explicit browser executable.
pub const BROWSER_BIN_ENV: &str = "VSCODIUM_BROWSER_BIN";

const MAC_APPS: &[(&str, &str)] = &[
    ("Google Chrome", "Google Chrome"),
    ("Brave Browser", "Brave Browser"),
    ("Chromium", "Chromium"),
    ("Microsoft Edge", "Microsoft Edge"),
];

const LINUX_NAMES: &[&str] = &[
    "google-chrome",
    "google-chrome-stable",
    "chromium",
    "chromium-browser",
    "brave-browser",
    "microsoft-edge",
];

const WINDOWS_NAMES: &[&str] = &["chrome.exe", "brave.exe", "chromium.exe", "msedge.exe"];

/// `.app` bundles under `/Applications` then the per-user `~/Applications`.
pub fn mac_candidates(home: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(h) = home {
        roots.push(h.join("Applications"));
    }
    let mut out = Vec::new();
    for root in roots {
        for (app, exe) in MAC_APPS {
            out.push(
                root.join(format!("{app}.app"))
                    .join("Contents/MacOS")
                    .join(exe),
            );
        }
    }
    out
}

/// Program Files / Local AppData install paths; `env` looks up a variable.
pub fn windows_candidates(env: &dyn Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    const REL: &[&str] = &[
        r"Google\Chrome\Application\chrome.exe",
        r"BraveSoftware\Brave-Browser\Application\brave.exe",
        r"Chromium\Application\chrome.exe",
        r"Microsoft\Edge\Application\msedge.exe",
    ];
    let mut out = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(base) = env(var).filter(|v| !v.is_empty()) {
            out.extend(REL.iter().map(|rel| PathBuf::from(&base).join(rel)));
        }
    }
    out
}

/// First of `names` that is a file in a `path_var` directory.
pub fn find_in_path(names: &[&str], path_var: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path_var)
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|p| p.is_file())
}

fn path_names() -> &'static [&'static str] {
    if cfg!(windows) {
        WINDOWS_NAMES
    } else {
        LINUX_NAMES
    }
}

fn os_candidates() -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        mac_candidates(dirs::home_dir().as_deref())
    } else if cfg!(windows) {
        windows_candidates(&|k| std::env::var(k).ok())
    } else {
        Vec::new()
    }
}

/// Find a browser executable for this host, or explain what to install.
pub fn resolve_browser() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var_os(BROWSER_BIN_ENV).map(PathBuf::from) {
        if p.is_file() {
            return Ok(p);
        }
        return Err(format!("{BROWSER_BIN_ENV}={} is not a file", p.display()));
    }
    if let Some(p) = os_candidates().into_iter().find(|p| p.is_file()) {
        return Ok(p);
    }
    std::env::var_os("PATH")
        .and_then(|path| find_in_path(path_names(), &path))
        .ok_or_else(|| {
            format!(
                "no Chrome/Chromium/Brave found; install one or set {BROWSER_BIN_ENV} to its executable"
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_prefers_chrome_then_brave_and_covers_user_apps() {
        let c = mac_candidates(Some(Path::new("/Users/u")));
        assert_eq!(
            c[0],
            Path::new("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
        );
        assert_eq!(
            c[1],
            Path::new("/Applications/Brave Browser.app/Contents/MacOS/Brave Browser")
        );
        assert!(c.contains(&PathBuf::from(
            "/Users/u/Applications/Chromium.app/Contents/MacOS/Chromium"
        )));
        assert_eq!(mac_candidates(None).len(), MAC_APPS.len());
    }

    #[test]
    fn windows_uses_program_files_and_localappdata() {
        let env = |k: &str| match k {
            "ProgramFiles" => Some(r"C:\Program Files".to_string()),
            "LOCALAPPDATA" => Some(r"C:\Users\u\AppData\Local".to_string()),
            _ => None,
        };
        let c = windows_candidates(&env);
        assert_eq!(c.len(), 8);
        assert!(c[0]
            .to_string_lossy()
            .contains(r"Google\Chrome\Application\chrome.exe"));
        assert!(c.iter().any(|p| p.to_string_lossy().contains("brave.exe")));
        assert!(windows_candidates(&|_| None).is_empty());
    }

    #[test]
    fn path_lookup_finds_first_name_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let hit = dir.path().join("chromium");
        std::fs::write(&hit, b"").unwrap();
        std::fs::write(dir.path().join("chromium-browser"), b"").unwrap();
        let path = std::env::join_paths([dir.path()]).unwrap();
        assert_eq!(find_in_path(LINUX_NAMES, &path), Some(hit));
        assert_eq!(find_in_path(&["nope"], &path), None);
    }

    #[test]
    fn linux_names_cover_chrome_and_chromium() {
        for n in ["google-chrome", "chromium", "chromium-browser"] {
            assert!(LINUX_NAMES.contains(&n));
        }
    }
}

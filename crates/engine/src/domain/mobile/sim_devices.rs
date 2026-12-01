//! Listing iOS simulators, without Tauri.
//!
//! `ios_simulator.rs` can already do this, but it is gated
//! `#[cfg(feature = "tauri")]` and carries 33 `tauri::` references, so it does
//! not exist in the native shell's build at all — which is why the device
//! panel could only ever scan physical USB devices and reported
//! "NO DEVICE DETECTED" on a machine with simulators installed.
//!
//! This is the tauri-free half, in the domain layer where the rest of the
//! engine lives: shell out to `xcrun simctl`, parse its JSON, return the list.
//! The mirroring and boot plumbing stays where it is.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// One simulator, as `simctl` reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimDevice {
    pub udid: String,
    pub name: String,
    /// `iOS 18.2`, derived from the runtime identifier.
    pub runtime: String,
    /// `Booted`, `Shutdown`, …
    pub state: String,
    pub booted: bool,
}

impl SimDevice {
    pub fn is_booted(&self) -> bool {
        self.booted
    }
}

/// Turn `com.apple.CoreSimulator.SimRuntime.iOS-18-2` into `iOS 18.2`.
///
/// The raw identifier is what `simctl` keys its JSON by, and showing it in a
/// device list is unreadable.
pub fn friendly_runtime(identifier: &str) -> String {
    let tail = identifier.rsplit('.').next().unwrap_or(identifier);
    // `iOS-18-2` -> (`iOS`, `18-2`)
    match tail.split_once('-') {
        Some((os, version)) => format!("{os} {}", version.replace('-', ".")),
        None => tail.to_string(),
    }
}

/// Parse `xcrun simctl list devices --json`.
///
/// Kept separate from running the command so the shape is tested against real
/// captured output rather than whatever happens to be installed.
pub fn parse_devices(json: &str) -> Vec<SimDevice> {
    let Ok(root) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(by_runtime) = root.get("devices").and_then(|d| d.as_object()) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for (runtime_id, list) in by_runtime {
        let Some(items) = list.as_array() else { continue };
        for d in items {
            // An unavailable device is one whose runtime is not installed;
            // listing it would offer the user something that cannot boot.
            if d.get("isAvailable").and_then(|v| v.as_bool()) == Some(false) {
                continue;
            }
            let (Some(udid), Some(name)) = (
                d.get("udid").and_then(|v| v.as_str()),
                d.get("name").and_then(|v| v.as_str()),
            ) else {
                continue;
            };
            let state = d
                .get("state")
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown")
                .to_string();
            out.push(SimDevice {
                udid: udid.to_string(),
                name: name.to_string(),
                runtime: friendly_runtime(runtime_id),
                booted: state == "Booted",
                state,
            });
        }
    }

    // Booted first, then by name: the one you are using should be at the top.
    out.sort_by(|a, b| {
        b.booted
            .cmp(&a.booted)
            .then(a.name.cmp(&b.name))
            .then(a.udid.cmp(&b.udid))
    });
    out
}

/// Where `xcrun` lives, if Xcode's tools are installed.
fn xcrun() -> Option<PathBuf> {
    crate::domain::services::runtime_env::resolve_tool(&["xcrun"], None)
}

/// Simulators on this machine. Empty on a non-macOS host, or when Xcode's
/// command-line tools are absent — both of which are "none available" rather
/// than an error worth showing.
pub fn list() -> Vec<SimDevice> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    let Some(xcrun) = xcrun() else {
        return Vec::new();
    };
    let out = std::process::Command::new(xcrun)
        .args(["simctl", "list", "devices", "--json"])
        .output();
    match out {
        Ok(o) if o.status.success() => parse_devices(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

/// Whether the simulator toolchain is usable at all, for the panel's empty
/// state: "no simulators" and "Xcode not installed" need different advice.
pub fn available() -> bool {
    cfg!(target_os = "macos") && xcrun().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped exactly like `simctl list devices --json`.
    const SAMPLE: &str = r#"{
      "devices": {
        "com.apple.CoreSimulator.SimRuntime.iOS-18-2": [
          {"udid":"AAA","name":"iPhone 16 Pro","state":"Shutdown","isAvailable":true},
          {"udid":"BBB","name":"iPhone 16","state":"Booted","isAvailable":true},
          {"udid":"CCC","name":"Old Phone","state":"Shutdown","isAvailable":false}
        ],
        "com.apple.CoreSimulator.SimRuntime.watchOS-11-2": [
          {"udid":"DDD","name":"Apple Watch","state":"Shutdown","isAvailable":true}
        ]
      }
    }"#;

    #[test]
    fn parses_devices_across_runtimes() {
        let got = parse_devices(SAMPLE);
        assert_eq!(got.len(), 3, "the unavailable one is excluded: {got:?}");
        assert!(got.iter().any(|d| d.name == "Apple Watch"));
    }

    #[test]
    fn a_booted_device_sorts_first() {
        // The one you are using belongs at the top of the list.
        let got = parse_devices(SAMPLE);
        assert_eq!(got[0].name, "iPhone 16");
        assert!(got[0].booted);
        assert!(!got[1].booted);
    }

    #[test]
    fn unavailable_devices_are_hidden() {
        // Their runtime is not installed, so offering them would show the user
        // something that cannot boot.
        let got = parse_devices(SAMPLE);
        assert!(!got.iter().any(|d| d.udid == "CCC"));
    }

    #[test]
    fn runtime_identifiers_become_readable() {
        assert_eq!(
            friendly_runtime("com.apple.CoreSimulator.SimRuntime.iOS-18-2"),
            "iOS 18.2"
        );
        assert_eq!(
            friendly_runtime("com.apple.CoreSimulator.SimRuntime.watchOS-11-2"),
            "watchOS 11.2"
        );
        // Anything unexpected is passed through rather than mangled.
        assert_eq!(friendly_runtime("weird"), "weird");
    }

    #[test]
    fn malformed_output_is_an_empty_list_not_a_panic() {
        // `simctl` can print a warning before the JSON, or fail outright.
        assert!(parse_devices("").is_empty());
        assert!(parse_devices("not json").is_empty());
        assert!(parse_devices(r#"{"devices":[]}"#).is_empty());
        assert!(parse_devices(r#"{"devices":{"rt":[{"name":"no udid"}]}}"#).is_empty());
    }

    /// Against the real `simctl` when it is present; skipped otherwise, so the
    /// suite passes on a machine without Xcode.
    #[test]
    fn lists_real_simulators_when_xcode_is_installed() {
        if !available() {
            return;
        }
        for d in list() {
            assert!(!d.udid.is_empty());
            assert!(!d.name.is_empty());
            assert!(!d.runtime.is_empty());
        }
    }
}

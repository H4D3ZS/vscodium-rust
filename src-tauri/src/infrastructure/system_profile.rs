//! RAM-keyed runtime profile ("potato mode").
//!
//! Machines with little RAM (4–8GB) get a *lite* profile that skips or defers
//! every non-essential background subsystem at boot: Kairos suggestion ticks,
//! the MCP listener, eager vision init, eager full-repo indexing, and
//! workspace-level LSP auto-start. All of those remain available on demand —
//! lite mode changes *when* they start, never whether the user can use them.
//!
//! Override detection with `HADES_LITE=1` (force lite) or `HADES_LITE=0`
//! (force full), regardless of detected RAM.

use serde::Serialize;
use std::sync::OnceLock;

/// Total-RAM threshold below which the lite profile activates.
/// 9 GB deliberately captures both 4GB and 8GB machines.
pub const LITE_RAM_THRESHOLD_GB: f64 = 9.0;

#[derive(Debug, Clone, Serialize)]
pub struct SystemProfile {
    pub total_ram_gb: f64,
    pub lite_mode: bool,
    /// "env" when forced via HADES_LITE, otherwise "detected".
    pub source: &'static str,
    pub threshold_gb: f64,
}

static PROFILE: OnceLock<SystemProfile> = OnceLock::new();

pub fn get() -> &'static SystemProfile {
    PROFILE.get_or_init(|| {
        let total_ram_gb = detect_total_ram_gb();
        let (lite_mode, source) = match std::env::var("HADES_LITE").ok().as_deref() {
            Some("1") | Some("true") => (true, "env"),
            Some("0") | Some("false") => (false, "env"),
            _ => (
                total_ram_gb > 0.0 && total_ram_gb < LITE_RAM_THRESHOLD_GB,
                "detected",
            ),
        };
        SystemProfile {
            total_ram_gb,
            lite_mode,
            source,
            threshold_gb: LITE_RAM_THRESHOLD_GB,
        }
    })
}

pub fn is_lite() -> bool {
    get().lite_mode
}

fn detect_total_ram_gb() -> f64 {
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0)
}

/// Frontend gate: panels and bootstraps query this once and cache it.
#[cfg(feature = "tauri")]
#[tauri::command]
pub fn get_system_profile() -> SystemProfile {
    get().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_some_ram() {
        let gb = detect_total_ram_gb();
        assert!(gb > 0.5, "expected to detect host RAM, got {gb}");
    }

    #[test]
    fn profile_is_stable() {
        let a = get();
        let b = get();
        assert_eq!(a.lite_mode, b.lite_mode);
        assert_eq!(a.threshold_gb, LITE_RAM_THRESHOLD_GB);
    }
}

/// Free space in GB on the volume that holds `path`.
///
/// Picks the mount point with the longest matching prefix, which is how a
/// nested mount (a separate `/home`, an external disk under `/Volumes/x`) is
/// attributed to the right volume instead of to `/`.
pub fn volume_free_gb(path: &std::path::Path) -> Option<u64> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut best: Option<(usize, u64)> = None;
    for disk in disks.list() {
        let mount = disk.mount_point();
        if path.starts_with(mount) {
            let depth = mount.components().count();
            if best.map(|(d, _)| depth > d).unwrap_or(true) {
                best = Some((depth, disk.available_space()));
            }
        }
    }
    best.map(|(_, bytes)| bytes / (1024 * 1024 * 1024))
}

#[cfg(test)]
mod volume_tests {
    use super::*;

    #[test]
    fn free_space_resolves_for_a_real_path_and_is_none_for_nonsense() {
        // The temp dir always exists on a mounted volume.
        let got = volume_free_gb(&std::env::temp_dir());
        assert!(got.is_some(), "no volume matched the temp dir");

        // A path under no mount point yields None rather than guessing.
        assert_eq!(volume_free_gb(std::path::Path::new("relative/not/mounted")), None);
    }
}

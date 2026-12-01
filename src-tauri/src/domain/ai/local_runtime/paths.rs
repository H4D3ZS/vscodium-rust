//! Where the local AI keeps its files: `<data dir>/vscodium-rust/...`.

use std::path::{Path, PathBuf};

pub fn data_root() -> PathBuf {
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("vscodium-rust")
}

pub fn models_dir() -> PathBuf {
    data_root().join("models")
}

pub fn runtime_dir() -> PathBuf {
    data_root().join("runtime")
}

pub fn config_path() -> PathBuf {
    data_root().join("local-ai.json")
}

/// Free bytes on the volume holding `path` (nearest existing ancestor).
pub fn free_disk_bytes(path: &Path) -> Option<u64> {
    let mut p = path;
    while !p.exists() {
        p = p.parent()?;
    }
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .filter(|d| p.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

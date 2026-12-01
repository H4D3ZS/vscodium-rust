//! `api_keys.json` lives in the OS keyring, not on disk.
//!
//! [`read_to_string`] and [`write_string`] are drop-in replacements for the
//! `std::fs` calls on that file. The whole JSON document is stored as one
//! keyring entry. On the first read, an existing plaintext file is merged into
//! the keyring, read back to verify, then deleted. When no keyring is available
//! (headless Linux without a secret service) the file is used unchanged, so the
//! app keeps working; the file just stays plaintext in that case.
//! Any other path passes through to `std::fs` untouched.

use std::io;
use std::path::Path;
use std::sync::Mutex;

use serde_json::{Map, Value};

use crate::domain::mobile::credentials::{KeyringBackend, SecretBackend};

const FILE_NAME: &str = "api_keys.json";
const ACCOUNT: &str = "api_keys.json";

static CACHE: Mutex<Option<String>> = Mutex::new(None);

fn is_keys_file(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n == FILE_NAME)
}

fn parse_obj(text: &str) -> Map<String, Value> {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// Read the logical file at `path` using `backend`, migrating a plaintext copy.
pub fn read_with(path: &Path, backend: &dyn SecretBackend) -> io::Result<String> {
    if !is_keys_file(path) {
        return std::fs::read_to_string(path);
    }
    let stored = backend
        .get(ACCOUNT)
        .map_err(|e| io::Error::other(e.to_string()))?;
    let Ok(file_text) = std::fs::read_to_string(path) else {
        return stored.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no api keys stored"));
    };
    // Plaintext file present: merge (keyring wins on conflicts), verify, delete.
    let mut merged = parse_obj(&file_text);
    merged.extend(stored.as_deref().map(parse_obj).unwrap_or_default());
    let text = serde_json::to_string_pretty(&Value::Object(merged)).unwrap_or(file_text);
    backend
        .set(ACCOUNT, &text)
        .map_err(|e| io::Error::other(e.to_string()))?;
    if backend.get(ACCOUNT).ok().flatten().as_deref() == Some(text.as_str()) {
        let _ = std::fs::remove_file(path);
    }
    Ok(text)
}

/// Write `contents` as the logical file at `path` using `backend`.
pub fn write_with(path: &Path, contents: &str, backend: &dyn SecretBackend) -> io::Result<()> {
    if !is_keys_file(path) {
        return std::fs::write(path, contents);
    }
    backend
        .set(ACCOUNT, contents)
        .map_err(|e| io::Error::other(e.to_string()))?;
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Keyring-backed `read_to_string`; falls back to the file if the keyring fails.
pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    let path = path.as_ref();
    if !is_keys_file(path) {
        return std::fs::read_to_string(path);
    }
    if let Some(c) = CACHE.lock().ok().and_then(|c| c.clone()) {
        return Ok(c);
    }
    match read_with(path, &KeyringBackend::default()) {
        Ok(text) => {
            if let Ok(mut c) = CACHE.lock() {
                *c = Some(text.clone());
            }
            Ok(text)
        }
        Err(_) => std::fs::read_to_string(path),
    }
}

/// Keyring-backed `write`; falls back to the file if the keyring fails.
pub fn write_string(path: impl AsRef<Path>, contents: &str) -> io::Result<()> {
    let path = path.as_ref();
    if let Ok(mut c) = CACHE.lock() {
        *c = None;
    }
    write_with(path, contents, &KeyringBackend::default())
        .or_else(|_| std::fs::write(path, contents))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Mem(Mutex<HashMap<String, String>>);
    impl SecretBackend for Mem {
        fn set(&self, a: &str, s: &str) -> anyhow::Result<()> {
            self.0.lock().unwrap().insert(a.into(), s.into());
            Ok(())
        }
        fn get(&self, a: &str) -> anyhow::Result<Option<String>> {
            Ok(self.0.lock().unwrap().get(a).cloned())
        }
        fn delete(&self, a: &str) -> anyhow::Result<()> {
            self.0.lock().unwrap().remove(a);
            Ok(())
        }
    }

    #[test]
    fn plaintext_file_migrates_to_keyring_and_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("api_keys.json");
        std::fs::write(&path, r#"{"openai":"sk-live-123","google":"g"}"#).unwrap();
        let kr = Mem::default();
        let text = read_with(&path, &kr).unwrap();
        assert!(text.contains("sk-live-123"));
        assert!(
            !path.exists(),
            "plaintext file must be removed after migration"
        );
        assert!(kr.get(ACCOUNT).unwrap().unwrap().contains("sk-live-123"));
        // Second read comes from the keyring alone.
        assert!(read_with(&path, &kr).unwrap().contains("\"google\""));
    }

    #[test]
    fn writes_go_to_keyring_not_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("api_keys.json");
        let kr = Mem::default();
        write_with(&path, r#"{"a":"b"}"#, &kr).unwrap();
        assert!(!path.exists());
        assert_eq!(read_with(&path, &kr).unwrap(), r#"{"a":"b"}"#);
    }

    #[test]
    fn other_files_pass_through() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("other.json");
        write_with(&path, "x", &Mem::default()).unwrap();
        assert_eq!(read_with(&path, &Mem::default()).unwrap(), "x");
    }
}

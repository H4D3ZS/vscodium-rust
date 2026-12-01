//! Secure credential storage for the mobile cloud toolchain.
//!
//! Secrets the toolchain needs — the App Store Connect API key (`.p8` + ids), a
//! GitHub token for cloud builds, signing identities — must never land in a
//! plaintext config. This stores them in the OS-native secret store (Windows
//! Credential Manager, macOS Keychain, Linux Secret Service) via the `keyring`
//! crate, behind a small trait so the typed helpers are unit-testable without
//! touching a real keychain.
//!
//! Tauri-independent: pure `keyring` + `anyhow`, no UI dependency.

use anyhow::Result;

use super::appstore::AscApiKey;

/// The service namespace all credentials are stored under.
const SERVICE: &str = "vscodium-rust";

/// Pluggable secret backend. The real one is the OS keychain; tests inject an
/// in-memory store.
pub trait SecretBackend: Send + Sync {
    fn set(&self, account: &str, secret: &str) -> Result<()>;
    /// `Ok(None)` when the account has no stored secret.
    fn get(&self, account: &str) -> Result<Option<String>>;
    fn delete(&self, account: &str) -> Result<()>;
}

/// OS-native keychain backend.
pub struct KeyringBackend {
    service: String,
}

impl Default for KeyringBackend {
    fn default() -> Self {
        Self {
            service: SERVICE.to_string(),
        }
    }
}

impl SecretBackend for KeyringBackend {
    fn set(&self, account: &str, secret: &str) -> Result<()> {
        keyring::Entry::new(&self.service, account)?.set_password(secret)?;
        Ok(())
    }

    fn get(&self, account: &str) -> Result<Option<String>> {
        match keyring::Entry::new(&self.service, account)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn delete(&self, account: &str) -> Result<()> {
        match keyring::Entry::new(&self.service, account)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

/// Account keys used within the service namespace.
mod account {
    pub const ASC_ISSUER: &str = "asc.issuer_id";
    pub const ASC_KEY_ID: &str = "asc.key_id";
    pub const ASC_PRIVATE_KEY: &str = "asc.private_key";
    pub const GITHUB_TOKEN: &str = "github.token";
}

/// High-level secret store with typed helpers for the toolchain's credentials.
pub struct SecretStore {
    backend: Box<dyn SecretBackend>,
}

impl Default for SecretStore {
    /// A store backed by the OS keychain.
    fn default() -> Self {
        Self {
            backend: Box::new(KeyringBackend::default()),
        }
    }
}

impl SecretStore {
    /// Construct with a specific backend (used by tests).
    pub fn with_backend(backend: Box<dyn SecretBackend>) -> Self {
        Self { backend }
    }

    pub fn set(&self, account: &str, secret: &str) -> Result<()> {
        self.backend.set(account, secret)
    }

    pub fn get(&self, account: &str) -> Result<Option<String>> {
        self.backend.get(account)
    }

    pub fn delete(&self, account: &str) -> Result<()> {
        self.backend.delete(account)
    }

    // ── App Store Connect ────────────────────────────────────────────────────

    /// Persist the three parts of an App Store Connect API key.
    pub fn store_asc_key(&self, key: &AscApiKey) -> Result<()> {
        self.set(account::ASC_ISSUER, &key.issuer_id)?;
        self.set(account::ASC_KEY_ID, &key.key_id)?;
        self.set(account::ASC_PRIVATE_KEY, &key.private_key_pem)?;
        Ok(())
    }

    /// Load the stored ASC key, or `None` if it isn't fully configured.
    pub fn load_asc_key(&self) -> Result<Option<AscApiKey>> {
        match (
            self.get(account::ASC_ISSUER)?,
            self.get(account::ASC_KEY_ID)?,
            self.get(account::ASC_PRIVATE_KEY)?,
        ) {
            (Some(issuer), Some(key_id), Some(pem)) => {
                Ok(Some(AscApiKey::new(issuer, key_id, pem)))
            }
            _ => Ok(None),
        }
    }

    /// Remove all ASC key material.
    pub fn clear_asc_key(&self) -> Result<()> {
        self.delete(account::ASC_ISSUER)?;
        self.delete(account::ASC_KEY_ID)?;
        self.delete(account::ASC_PRIVATE_KEY)?;
        Ok(())
    }

    // ── GitHub (cloud build) ─────────────────────────────────────────────────

    pub fn store_github_token(&self, token: &str) -> Result<()> {
        self.set(account::GITHUB_TOKEN, token)
    }

    pub fn load_github_token(&self) -> Result<Option<String>> {
        self.get(account::GITHUB_TOKEN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// In-memory backend so the typed helpers can be tested without a keychain.
    #[derive(Default)]
    struct MemoryBackend {
        map: Mutex<HashMap<String, String>>,
    }

    impl SecretBackend for MemoryBackend {
        fn set(&self, account: &str, secret: &str) -> Result<()> {
            self.map
                .lock()
                .unwrap()
                .insert(account.to_string(), secret.to_string());
            Ok(())
        }
        fn get(&self, account: &str) -> Result<Option<String>> {
            Ok(self.map.lock().unwrap().get(account).cloned())
        }
        fn delete(&self, account: &str) -> Result<()> {
            self.map.lock().unwrap().remove(account);
            Ok(())
        }
    }

    fn store() -> SecretStore {
        SecretStore::with_backend(Box::new(MemoryBackend::default()))
    }

    #[test]
    fn asc_key_round_trips() {
        let s = store();
        assert!(s.load_asc_key().unwrap().is_none(), "nothing stored yet");

        let key = AscApiKey::new("ISSUER-1", "KEYID-1", "-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----");
        s.store_asc_key(&key).unwrap();

        let loaded = s.load_asc_key().unwrap().expect("key present");
        assert_eq!(loaded.issuer_id, "ISSUER-1");
        assert_eq!(loaded.key_id, "KEYID-1");
        assert!(loaded.private_key_pem.contains("BEGIN PRIVATE KEY"));
    }

    #[test]
    fn partial_asc_key_reads_as_none() {
        let s = store();
        s.set(account::ASC_ISSUER, "only-issuer").unwrap();
        assert!(s.load_asc_key().unwrap().is_none(), "incomplete key is not usable");
    }

    #[test]
    fn clear_removes_asc_key() {
        let s = store();
        s.store_asc_key(&AscApiKey::new("i", "k", "p")).unwrap();
        s.clear_asc_key().unwrap();
        assert!(s.load_asc_key().unwrap().is_none());
    }

    #[test]
    fn github_token_round_trips() {
        let s = store();
        assert!(s.load_github_token().unwrap().is_none());
        s.store_github_token("ghp_example").unwrap();
        assert_eq!(s.load_github_token().unwrap().as_deref(), Some("ghp_example"));
    }
}

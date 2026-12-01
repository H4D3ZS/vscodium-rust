//! Approval hook shared by the exfiltration guards.
//!
//! The UI / tool-tier code registers one [`ApprovalHook`] with [`set_hook`].
//! Guards call [`request`]; with no hook registered the answer is always
//! "denied" (fail closed). Approvals are remembered for the process lifetime.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalKind {
    /// Fetching from a host that is not on the user's allowlist.
    WebHost,
    /// Reading a credential file (`.env`, keys, `.ssh`, ...).
    SecretPath,
    /// Loading a skill shipped inside the workspace.
    WorkspaceSkill,
}

#[async_trait::async_trait]
pub trait ApprovalHook: Send + Sync {
    /// `subject` is the host, path or skill hash; `detail` is human text.
    async fn approve(&self, kind: ApprovalKind, subject: &str, detail: &str) -> bool;

    /// False when nobody can answer (no UI attached): requests fail closed.
    fn available(&self) -> bool {
        true
    }
}

fn hook() -> &'static RwLock<Option<Arc<dyn ApprovalHook>>> {
    static H: OnceLock<RwLock<Option<Arc<dyn ApprovalHook>>>> = OnceLock::new();
    H.get_or_init(|| RwLock::new(None))
}

fn granted() -> &'static Mutex<HashSet<(ApprovalKind, String)>> {
    static G: OnceLock<Mutex<HashSet<(ApprovalKind, String)>>> = OnceLock::new();
    G.get_or_init(|| Mutex::new(HashSet::new()))
}

/// Install the process-wide approver (the tool tier / UI).
pub fn set_hook(h: Arc<dyn ApprovalHook>) {
    if let Ok(mut g) = hook().write() {
        *g = Some(h);
    }
}

/// Ask the registered hook. Denied when none is registered.
pub async fn request(kind: ApprovalKind, subject: &str, detail: &str) -> bool {
    let key = (kind, subject.to_string());
    if granted().lock().map(|g| g.contains(&key)).unwrap_or(false) {
        return true;
    }
    let Some(h) = hook().read().ok().and_then(|g| g.clone()) else {
        return false;
    };
    let ok = h.approve(kind, subject, detail).await;
    if ok {
        grant(kind, subject);
    }
    ok
}

/// True when `subject` was already approved for `kind`.
pub fn is_granted(kind: ApprovalKind, subject: &str) -> bool {
    granted()
        .lock()
        .map(|g| g.contains(&(kind, subject.to_string())))
        .unwrap_or(false)
}

/// Forget an approval (the settings "Approved web hosts" remove button).
pub fn revoke(kind: ApprovalKind, subject: &str) {
    if let Ok(mut g) = granted().lock() {
        g.remove(&(kind, subject.to_string()));
    }
}

/// Everything approved so far for `kind`, sorted.
pub fn granted_subjects(kind: ApprovalKind) -> Vec<String> {
    let mut v: Vec<String> = granted()
        .lock()
        .map(|g| {
            g.iter()
                .filter(|(k, _)| *k == kind)
                .map(|(_, s)| s.clone())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Why a request was refused, for the error shown to the model and the user.
pub fn why_denied() -> &'static str {
    let attached = hook()
        .read()
        .ok()
        .and_then(|g| g.clone())
        .is_some_and(|h| h.available());
    if attached {
        "the user declined"
    } else {
        "no approval UI is attached (headless/ACP run), so the request fails closed"
    }
}

/// Record an approval the UI collected out of band.
pub fn grant(kind: ApprovalKind, subject: &str) {
    if let Ok(mut g) = granted().lock() {
        g.insert((kind, subject.to_string()));
    }
}

/// Test helper: hook that answers with a fixed value and counts calls.
#[cfg(test)]
pub struct FixedHook(pub bool, pub std::sync::atomic::AtomicUsize);

#[cfg(test)]
#[async_trait::async_trait]
impl ApprovalHook for FixedHook {
    async fn approve(&self, _: ApprovalKind, _: &str, _: &str) -> bool {
        self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.0
    }
}

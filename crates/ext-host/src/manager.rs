//! Discovery and lifecycle for the extensions panel: user dir + workspace dir,
//! install, approval, build, run, enable/disable, and aggregated language
//! features. `reload` builds and starts processes, so call it from a worker thread.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use extension_protocol::package::{unpack, verify, Manifest};
use extension_protocol::{Call, Capability, CompletionItem, Reply};

use crate::approvals::Approvals;
use crate::builder::Builder;
use crate::gate::{CommandInfo, Gate, Notification, Outputs, StatusItem};
use crate::process::{ExtensionProcess, ProcConfig};
use crate::sandbox::{self, Level};
use crate::services::Services;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    Disabled,
    /// Source, capabilities and path are shown; nothing has been built or run.
    NeedsApproval,
    /// This OS cannot sandbox the process; the user must allow it explicitly.
    NeedsUnsandboxedApproval,
    /// Crashed too often; stays off until re-enabled.
    CrashDisabled,
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub manifest: Manifest,
    pub dir: PathBuf,
    pub workspace: bool,
    pub status: Status,
    /// Declared but not yet approved.
    pub pending: Vec<Capability>,
}

pub struct HostConfig {
    pub services: Services,
    pub approvals: Approvals,
    pub builder: Builder,
    pub proc: ProcConfig,
}

struct Loaded {
    proc: ExtensionProcess,
    outputs: Arc<Mutex<Outputs>>,
    allowed: BTreeSet<Capability>,
}

pub struct ExtensionManager {
    cfg: Option<HostConfig>,
    user_dir: PathBuf,
    workspace: Option<PathBuf>,
    entries: Mutex<Vec<Entry>>,
    loaded: Mutex<BTreeMap<String, Loaded>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.join("extension.toml").is_file())
        .collect();
    v.sort();
    v
}

impl ExtensionManager {
    /// `user_dir` holds installed extensions (unpacked sources, one dir per id);
    /// workspace extensions live in `<workspace>/.vscodium/extensions`.
    pub fn new(cfg: HostConfig, user_dir: PathBuf, workspace: Option<PathBuf>) -> Self {
        Self { cfg: Some(cfg), user_dir, workspace, entries: Mutex::default(), loaded: Mutex::default() }
    }

    /// A manager that never loads anything.
    pub fn disabled() -> Self {
        Self { cfg: None, user_dir: PathBuf::new(), workspace: None, entries: Mutex::default(), loaded: Mutex::default() }
    }

    pub fn entries(&self) -> Vec<Entry> {
        let loaded = lock(&self.loaded);
        let mut v = lock(&self.entries).clone();
        for e in &mut v {
            if e.status == Status::Running && loaded.get(&e.manifest.id).is_some_and(|l| l.proc.is_disabled()) {
                e.status = Status::CrashDisabled;
            }
        }
        v
    }

    /// Unpacks a `.rs-vsix` into the user dir after checking its source hash.
    /// Nothing is built or run until the user approves it.
    pub fn install(&self, archive: &Path) -> Result<Manifest, String> {
        let tmp = self.user_dir.join(format!(".incoming-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let result = unpack(archive, &tmp).and_then(|_| verify(&tmp));
        let manifest = match result {
            Ok(m) => m,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&tmp);
                return Err(e);
            }
        };
        let dest = self.user_dir.join(&manifest.id);
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::rename(&tmp, &dest).map_err(|e| e.to_string())?;
        Ok(manifest)
    }

    fn sources(&self) -> Vec<(PathBuf, Option<PathBuf>)> {
        let mut v: Vec<_> = subdirs(&self.user_dir).into_iter().map(|d| (d, None)).collect();
        if let Some(root) = &self.workspace {
            let ws = root.join(".vscodium").join("extensions");
            v.extend(subdirs(&ws).into_iter().map(|d| (d, Some(root.clone()))));
        }
        v
    }

    /// Rescans and (re)starts everything that is approved.
    pub fn reload(&self) {
        let Some(cfg) = &self.cfg else { return };
        let (mut entries, mut loaded, mut seen) = (Vec::new(), BTreeMap::new(), BTreeSet::new());
        for (dir, ws_root) in self.sources() {
            let Ok(manifest) = Manifest::load(&dir) else { continue };
            if !seen.insert(manifest.id.clone()) {
                continue; // a user-installed id wins over a workspace one
            }
            let granted = cfg.approvals.granted(&manifest.id, &manifest.sha256);
            let mut entry = Entry {
                pending: manifest.capabilities.iter().filter(|c| !granted.contains(c)).copied().collect(),
                workspace: ws_root.is_some(),
                status: Status::Running,
                manifest,
                dir,
            };
            match self.start_one(cfg, &entry, ws_root.as_deref(), &granted) {
                Ok(l) => {
                    loaded.insert(entry.manifest.id.clone(), l);
                }
                Err(s) => entry.status = s,
            }
            entries.push(entry);
        }
        *lock(&self.entries) = entries;
        *lock(&self.loaded) = loaded;
    }

    fn start_one(&self, cfg: &HostConfig, e: &Entry, ws_root: Option<&Path>, granted: &BTreeSet<Capability>) -> Result<Loaded, Status> {
        let m = &e.manifest;
        verify(&e.dir).map_err(Status::Failed)?;
        if cfg.approvals.is_disabled(&m.id) {
            return Err(Status::Disabled);
        }
        let ws_ok = ws_root.is_none_or(|r| cfg.approvals.workspace_approved(r, &m.id, &m.text_hash));
        if !(ws_ok && cfg.approvals.source_approved(&m.id, &m.sha256)) {
            return Err(Status::NeedsApproval);
        }
        let sb = sandbox::platform();
        let unsandboxed_ok = cfg.approvals.unsandboxed_allowed(&m.id);
        if sb.level() == Level::Unavailable && !unsandboxed_ok {
            return Err(Status::NeedsUnsandboxedApproval);
        }
        let bin = cfg.builder.build(&e.dir, m).map_err(Status::Failed)?;
        let outputs = Arc::new(Mutex::new(Outputs::default()));
        let allowed: BTreeSet<Capability> = m.capabilities.intersection(granted).copied().collect();
        let gate = Arc::new(Gate { allowed: allowed.clone(), services: cfg.services.clone(), outputs: outputs.clone() });
        let proc_cfg = ProcConfig { allow_unsandboxed: unsandboxed_ok, ..cfg.proc };
        let proc = ExtensionProcess::new(bin, gate, proc_cfg, sb);
        proc.start().map_err(|err| Status::Failed(format!("{err} {}", proc.stderr_tail()).trim().to_string()))?;
        Ok(Loaded { proc, outputs, allowed })
    }

    fn cfg(&self) -> Option<&HostConfig> {
        self.cfg.as_ref()
    }

    /// The user approved building and running this source with its declared capabilities.
    pub fn approve(&self, id: &str) -> std::io::Result<()> {
        let (Some(cfg), Some(e)) = (self.cfg(), self.entries().into_iter().find(|e| e.manifest.id == id)) else { return Ok(()) };
        let m = &e.manifest;
        cfg.approvals.grant(id, &m.sha256, &m.capabilities)?;
        cfg.approvals.approve_source(id, &m.sha256)?;
        if let (true, Some(root)) = (e.workspace, &self.workspace) {
            cfg.approvals.approve_workspace(root, id, &m.text_hash)?;
        }
        self.reload();
        Ok(())
    }

    pub fn allow_unsandboxed(&self, id: &str) -> std::io::Result<()> {
        if let Some(cfg) = self.cfg() {
            cfg.approvals.allow_unsandboxed(id)?;
            self.reload();
        }
        Ok(())
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> std::io::Result<()> {
        if let Some(cfg) = self.cfg() {
            cfg.approvals.set_disabled(id, !enabled)?;
            self.reload();
        }
        Ok(())
    }

    pub fn run_command(&self, ext_id: &str, command: &str) -> Result<(), String> {
        let l = lock(&self.loaded);
        let ext = l.get(ext_id).ok_or("extension is not running")?;
        if !lock(&ext.outputs).commands.iter().any(|c| c.id == command) {
            return Err(format!("unknown command `{command}`"));
        }
        match ext.proc.request(Call::RunCommand { id: command.into() })? {
            Reply::Err(e) => Err(e),
            _ => Ok(()),
        }
    }

    fn each_output<T>(&self, f: impl Fn(&str, &mut Outputs) -> Vec<T>) -> Vec<T> {
        lock(&self.loaded).iter().flat_map(|(id, l)| f(id, &mut lock(&l.outputs))).collect()
    }

    pub fn commands(&self) -> Vec<(String, CommandInfo)> {
        self.each_output(|id, o| o.commands.iter().map(|c| (id.to_string(), c.clone())).collect())
    }

    pub fn status_items(&self) -> Vec<(String, StatusItem)> {
        self.each_output(|id, o| o.status_items.iter().map(|s| (id.to_string(), s.clone())).collect())
    }

    pub fn drain_notifications(&self) -> Vec<(String, Notification)> {
        self.each_output(|id, o| o.notifications.drain(..).map(|n| (id.to_string(), n)).collect())
    }

    pub fn diagnostics(&self) -> BTreeMap<PathBuf, Vec<extension_protocol::Diagnostic>> {
        let mut out: BTreeMap<PathBuf, Vec<_>> = BTreeMap::new();
        for (_, l) in lock(&self.loaded).iter() {
            for (p, d) in &lock(&l.outputs).diagnostics {
                out.entry(p.clone()).or_default().extend(d.iter().cloned());
            }
        }
        out
    }

    pub fn complete(&self, path: &str, line: u32, column: u32) -> Vec<CompletionItem> {
        let l = lock(&self.loaded);
        let calls = l.values().filter(|x| x.allowed.contains(&Capability::LanguageFeatures));
        calls
            .filter_map(|x| match x.proc.request(Call::Complete { path: path.into(), line, column }) {
                Ok(Reply::Completions(c)) => Some(c),
                _ => None,
            })
            .flatten()
            .collect()
    }

    pub fn hover(&self, path: &str, line: u32, column: u32) -> Option<String> {
        let l = lock(&self.loaded);
        l.values().filter(|x| x.allowed.contains(&Capability::LanguageFeatures)).find_map(|x| {
            match x.proc.request(Call::Hover { path: path.into(), line, column }) {
                Ok(Reply::Hover(h)) => h,
                _ => None,
            }
        })
    }
}

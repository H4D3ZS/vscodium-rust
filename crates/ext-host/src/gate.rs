//! Handles calls an extension makes into the IDE. This is the capability
//! gate: a call works only if the capability is declared AND user-approved.
//! Everything it stores is capped.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use extension_protocol::{Call, Capability, Diagnostic, Level, Reply, MAX_PAYLOAD};

use crate::services::{sandbox_path, Services};

const MAX_COMMANDS: usize = 256;
const MAX_STATUS_ITEMS: usize = 16;
const MAX_NOTIFICATIONS: usize = 64;
const MAX_DIAG_FILES: usize = 256;
const MAX_DIAGS_PER_FILE: usize = 1000;
const MAX_TEXT: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandInfo {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusItem {
    pub id: String,
    pub text: String,
    pub tooltip: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub level: Level,
    pub message: String,
}

#[derive(Default)]
pub struct Outputs {
    pub commands: Vec<CommandInfo>,
    pub status_items: Vec<StatusItem>,
    pub notifications: VecDeque<Notification>,
    pub diagnostics: BTreeMap<PathBuf, Vec<Diagnostic>>,
}

pub struct Gate {
    pub allowed: BTreeSet<Capability>,
    pub services: Services,
    pub outputs: Arc<Mutex<Outputs>>,
}

fn clip(mut s: String) -> String {
    if s.len() > MAX_TEXT {
        let mut end = MAX_TEXT;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

fn err(e: impl ToString) -> Reply {
    Reply::Err(e.to_string())
}

impl Gate {
    fn require(&self, cap: Capability) -> Result<(), Reply> {
        if self.allowed.contains(&cap) {
            Ok(())
        } else {
            Err(err(format!("capability `{}` is not granted", cap.as_str())))
        }
    }

    pub fn handle(&self, call: Call) -> Reply {
        match self.dispatch(call) {
            Ok(r) | Err(r) => r,
        }
    }

    fn dispatch(&self, call: Call) -> Result<Reply, Reply> {
        let mut out = self.outputs.lock().unwrap_or_else(|e| e.into_inner());
        match call {
            Call::RegisterCommand { id, title } => {
                if out.commands.len() < MAX_COMMANDS && !out.commands.iter().any(|c| c.id == id) {
                    out.commands.push(CommandInfo { id: clip(id), title: clip(title) });
                }
            }
            Call::SetStatusItem { id, text, tooltip } => {
                let item = StatusItem { id: clip(id), text: clip(text), tooltip: tooltip.map(clip) };
                match out.status_items.iter().position(|s| s.id == item.id) {
                    Some(i) => out.status_items[i] = item,
                    None if out.status_items.len() < MAX_STATUS_ITEMS => out.status_items.push(item),
                    None => {}
                }
            }
            Call::Notify { level, message } => {
                if out.notifications.len() >= MAX_NOTIFICATIONS {
                    out.notifications.pop_front();
                }
                out.notifications.push_back(Notification { level, message: clip(message) });
            }
            Call::PublishDiagnostics { path, mut diagnostics } => {
                self.require(Capability::LanguageFeatures)?;
                let root = self.services.workspace_root.as_deref().ok_or_else(|| err("no workspace is open"))?;
                let full = sandbox_path(root, &path, false).map_err(err)?;
                diagnostics.truncate(MAX_DIAGS_PER_FILE);
                for d in &mut diagnostics {
                    d.message = clip(std::mem::take(&mut d.message));
                }
                if out.diagnostics.contains_key(&full) || out.diagnostics.len() < MAX_DIAG_FILES {
                    out.diagnostics.insert(full, diagnostics);
                }
            }
            other => {
                drop(out);
                return self.dispatch_io(other);
            }
        }
        Ok(Reply::Ok)
    }

    /// Calls that touch the disk, settings or network (no locks held).
    fn dispatch_io(&self, call: Call) -> Result<Reply, Reply> {
        let root = || self.services.workspace_root.as_deref().ok_or_else(|| err("no workspace is open"));
        match call {
            Call::ReadFile { path } => {
                self.require(Capability::WorkspaceRead)?;
                let full = sandbox_path(root()?, &path, false).map_err(err)?;
                if std::fs::metadata(&full).map_err(err)?.len() > MAX_PAYLOAD as u64 {
                    return Err(err("file too large"));
                }
                Ok(Reply::Bytes(std::fs::read(full).map_err(err)?))
            }
            Call::WriteFile { path, data } => {
                self.require(Capability::WorkspaceWrite)?;
                if data.len() > MAX_PAYLOAD {
                    return Err(err("data too large"));
                }
                let full = sandbox_path(root()?, &path, true).map_err(err)?;
                if let Some(parent) = full.parent() {
                    std::fs::create_dir_all(parent).map_err(err)?;
                }
                std::fs::write(full, data).map_err(err)?;
                Ok(Reply::Ok)
            }
            Call::GetSetting { key } => {
                self.require(Capability::SettingsRead)?;
                Ok(Reply::Setting(self.services.settings.as_ref().and_then(|s| s.get(&key))))
            }
            Call::HttpGet { url } => {
                self.require(Capability::Http)?;
                let fetcher = self.services.http.clone().ok_or_else(|| err("network is disabled"))?;
                Ok(Reply::Bytes(fetcher.get(&url, MAX_PAYLOAD).map_err(err)?))
            }
            _ => Err(err("not a call an extension may make")),
        }
    }
}

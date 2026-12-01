//! Choosing what to run, and the trust gate in front of it.
//!
//! Opening a workspace never starts a debuggee. A run needs a click, the
//! workspace must be trusted, and a `launch.json` entry additionally needs the
//! user to approve that exact entry (see `dap::trust`).

use super::state::DebugState;
use dap::launch_json::LaunchConfig;
use dap::trust::Approvals;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct LaunchRequest {
    pub workspace: PathBuf,
    pub config: LaunchConfig,
    pub active_file: Option<PathBuf>,
    pub breakpoints: Vec<(String, Vec<dap::SourceBreakpoint>)>,
}

#[derive(Debug)]
pub enum Prepared {
    Go(Box<LaunchRequest>),
    /// First click on an unapproved launch.json entry: show what it runs, wait for a second click.
    NeedsApproval {
        name: String,
        summary: String,
    },
    Refused(String),
}

pub fn approvals() -> Approvals {
    let dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("vscodium-rust")
        .join("debug");
    Approvals::new(dir.join("launch_approvals.json"))
}

/// Decide what a Run click does. `selected` is the launch config picked in the panel.
pub fn prepare(
    dbg: &DebugState,
    workspace: &Path,
    trusted: bool,
    selected: Option<&str>,
    active_file: Option<&Path>,
    approvals: &Approvals,
) -> Prepared {
    if !trusted {
        return Prepared::Refused(
            "Workspace is not trusted: trust it to run or debug its code.".into(),
        );
    }
    let configs = dap::launch_json::load(workspace).unwrap_or_default();
    let config = if configs.is_empty() {
        match active_file.and_then(|f| dap::defaults::default_config(f, workspace)) {
            Some(c) => c,
            None => {
                return Prepared::Refused(
                    "Nothing to debug: open a .rs/.py/.js/.go file or add .vscode/launch.json."
                        .into(),
                )
            }
        }
    } else {
        let Some(c) = pick(configs, selected) else {
            return Prepared::Refused(
                "Selected launch configuration is not in launch.json.".into(),
            );
        };
        if !approvals.is_approved(workspace, &c) {
            let pending = dbg.pending_approval.as_deref() == Some(c.name.as_str());
            if !pending || approvals.approve(workspace, &c).is_err() {
                return Prepared::NeedsApproval {
                    summary: dap::trust::summary(&c),
                    name: c.name,
                };
            }
        }
        c
    };
    Prepared::Go(Box::new(LaunchRequest {
        workspace: workspace.to_path_buf(),
        config,
        active_file: active_file.map(Path::to_path_buf),
        breakpoints: files_with_breakpoints(dbg),
    }))
}

fn pick(configs: Vec<LaunchConfig>, selected: Option<&str>) -> Option<LaunchConfig> {
    match selected {
        Some(n) => configs.into_iter().find(|c| c.name == n),
        None => configs.into_iter().next(),
    }
}

fn files_with_breakpoints(dbg: &DebugState) -> Vec<(String, Vec<dap::SourceBreakpoint>)> {
    let mut files: Vec<&str> = dbg
        .breakpoints
        .iter()
        .filter(|b| b.enabled)
        .map(|b| b.file.as_str())
        .collect();
    files.sort_unstable();
    files.dedup();
    files
        .into_iter()
        .map(|f| (f.to_string(), dbg.dap_breakpoints(f)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws(tag: &str, launch: Option<&str>) -> (PathBuf, Approvals) {
        let dir = std::env::temp_dir().join(format!("dbg-launch-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".vscode")).unwrap();
        if let Some(l) = launch {
            std::fs::write(dir.join(".vscode/launch.json"), l).unwrap();
        }
        let ap = Approvals::new(dir.join("approvals.json"));
        (dir, ap)
    }

    const LAUNCH: &str = r#"{"configurations":[{"name":"run","type":"lldb","request":"launch","program":"/bin/true"}]}"#;

    #[test]
    fn untrusted_workspace_never_runs() {
        let (dir, ap) = ws("untrusted", Some(LAUNCH));
        let p = prepare(&DebugState::default(), &dir, false, None, None, &ap);
        assert!(matches!(p, Prepared::Refused(_)));
    }

    #[test]
    fn launch_json_needs_click_then_approval() {
        let (dir, ap) = ws("approve", Some(LAUNCH));
        let mut dbg = DebugState::default();
        let first = prepare(&dbg, &dir, true, Some("run"), None, &ap);
        let Prepared::NeedsApproval { name, summary } = first else {
            panic!("expected approval prompt: {first:?}")
        };
        assert!(summary.contains("/bin/true"));
        dbg.pending_approval = Some(name);
        assert!(matches!(
            prepare(&dbg, &dir, true, Some("run"), None, &ap),
            Prepared::Go(_)
        ));
        // Approved now, even without the pending flag.
        dbg.pending_approval = None;
        assert!(matches!(
            prepare(&dbg, &dir, true, Some("run"), None, &ap),
            Prepared::Go(_)
        ));
    }

    #[test]
    fn no_launch_json_uses_default_for_active_file() {
        let (dir, ap) = ws("default", None);
        let f = dir.join("a.py");
        let p = prepare(&DebugState::default(), &dir, true, None, Some(&f), &ap);
        let Prepared::Go(r) = p else {
            panic!("expected go: {p:?}")
        };
        assert_eq!(r.config.kind, "python");
        assert!(matches!(
            prepare(&DebugState::default(), &dir, true, None, None, &ap),
            Prepared::Refused(_)
        ));
    }
}

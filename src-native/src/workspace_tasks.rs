//! Run workspace tasks through the existing terminal backends.

use crate::app_state::HadesNativeState;
use crate::panels::run_configs::{build_task_command, substitute_vars, VarContext, VsCodeTask};
use crate::HadesAppView;
use std::path::{Path, PathBuf};

impl HadesAppView {
    pub(crate) fn run_default_workspace_task(&mut self) {
        if let Some(task) = self.state.run_configs.default_task().cloned() {
            self.run_workspace_task(&task);
        } else {
            self.state
                .toast_manager
                .push_info("Open Run & Debug to configure tasks");
        }
    }

    pub(crate) fn run_workspace_task(&mut self, task: &VsCodeTask) {
        let result = self.state.start_workspace_task(task);
        let success = result.is_ok();
        let message = match result {
            Ok(()) => "See the Terminal for task output".into(),
            Err(error) => {
                self.state.toast_manager.push_warning(&error);
                error
            }
        };
        self.state.run_configs.last_status = Some((task.label.clone(), success, message));
    }
}

impl HadesNativeState {
    fn start_workspace_task(&mut self, task: &VsCodeTask) -> Result<(), String> {
        if !self.workspace.is_open {
            return Err("Open a workspace before running a task".into());
        }
        let root = self
            .workspace
            .root
            .canonicalize()
            .map_err(|error| format!("Workspace directory is unavailable: {error}"))?;
        let ctx = VarContext {
            workspace_folder: Some(root.to_string_lossy().into_owned()),
            file: self.active_tab().map(|tab| tab.path.clone()),
            line_number: self.active_tab().map(|tab| tab.cursor_row + 1),
            selected_text: self.active_tab().and_then(|tab| tab.selected_text()),
            exec_path: std::env::current_exe()
                .ok()
                .map(|path| path.to_string_lossy().into_owned()),
        };
        let command = build_task_command(task, &ctx);
        if command.trim().is_empty() {
            return Err("This task has no command".into());
        }
        let cwd = task_directory(&root, task, &ctx)?;
        if task.task_type.as_deref() == Some("process") {
            let program = substitute_vars(task.command.as_deref().unwrap_or(""), &ctx);
            let args: Vec<String> = task
                .args
                .iter()
                .map(|arg| substitute_vars(arg, &ctx))
                .collect();
            return match resolve_program(&program, &cwd) {
                Ok(executable) => self.start_task_terminal(command, cwd, executable, args),
                Err(_)
                    if program == "laravel"
                        && args == ["dev"]
                        && crate::domain::project_tasks::has_laravel_npm_dev(&cwd) =>
                {
                    let npm = resolve_program("npm", &cwd)?;
                    self.start_task_terminal(
                        "npm run dev".into(),
                        cwd,
                        npm,
                        vec!["run".into(), "dev".into()],
                    )
                }
                Err(error) => Err(error),
            };
        }

        if task.cwd.is_some() {
            let (executable, args) = crate::terminal_sh::HadesShell::translate_external(
                &command,
                &self.terminal.preferred_shell,
                &cwd,
            );
            return self.start_task_terminal(command, cwd, executable, args);
        }

        self.execute_terminal_command(&command);
        Ok(())
    }
}

fn task_directory(root: &Path, task: &VsCodeTask, ctx: &VarContext) -> Result<PathBuf, String> {
    let cwd = task
        .cwd
        .as_deref()
        .map(|path| root.join(substitute_vars(path, ctx)))
        .unwrap_or_else(|| root.to_owned());
    if cwd.is_dir() {
        Ok(cwd)
    } else {
        Err(format!("Task directory is unavailable: {}", cwd.display()))
    }
}

fn resolve_program(program: &str, cwd: &Path) -> Result<String, String> {
    let path = Path::new(program);
    let result = if path.components().count() > 1 {
        core_kit::runtime_env::resolve_tool(&[cwd.join(path).to_string_lossy().as_ref()], None)
    } else {
        laravel_cli(program).or_else(|| core_kit::runtime_env::resolve_tool(&[program], None))
    };
    result
        .map(|path| path.to_string_lossy().into_owned())
        .ok_or_else(|| {
            if program == "laravel" {
                "Laravel CLI unavailable. Install it from laravel.com/rust/docs and try again."
                    .into()
            } else {
                format!("Task executable unavailable: {program}")
            }
        })
}

fn laravel_cli(program: &str) -> Option<PathBuf> {
    if program != "laravel" {
        return None;
    }
    let dir = dirs::home_dir()?.join(".laravel").join("bin");
    core_kit::runtime_env::command_filenames(program, std::env::var("PATHEXT").ok().as_deref())
        .iter()
        .find_map(|name| {
            core_kit::runtime_env::resolve_tool(&[dir.join(name).to_string_lossy().as_ref()], None)
        })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn generated_cargo_check_runs_in_project_and_reports_exit_status() {
        let project = tempfile::tempdir().unwrap();
        let unrelated = tempfile::tempdir().unwrap();
        std::fs::create_dir(project.path().join("src")).unwrap();
        std::fs::write(
            project.path().join("src/lib.rs"),
            "pub fn demo() -> u8 { 3 }",
        )
        .unwrap();
        std::fs::write(
            project.path().join("Cargo.toml"),
            "[package]\nname = \"task_fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"",
        )
        .unwrap();

        let mut state = HadesNativeState::new();
        state.workspace.root = project.path().to_path_buf();
        state.workspace.is_open = true;
        state.terminal.cwd = unrelated.path().to_path_buf();
        let task = crate::domain::project_tasks::discovered_tasks(project.path()).remove(0);
        state.start_workspace_task(&task).unwrap();

        let start = Instant::now();
        loop {
            state.terminal.apply_warp_events();
            let block = state.terminal.blocks.last().unwrap();
            if let Some(exit) = block.exit_code {
                assert_eq!(exit, 0, "{:?}", block.lines);
                assert_eq!(block.cwd, project.path().canonicalize().unwrap());
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "Cargo task timed out"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

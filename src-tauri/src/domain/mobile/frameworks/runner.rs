//! Process-exec layer: turn a [`CommandSpec`] into a real build/run.
//!
//! Spawns the framework CLI in the project directory, streams stdout+stderr line
//! by line to a callback, and resolves the Windows shims these tools ship as
//! (`npx.cmd`, `flutter.bat`, `gradlew.bat`). One-shot builds use
//! [`run_streaming`] (blocking — call it on a background thread). Long-running
//! bundlers (Metro/Expo) use [`DevServer`], which reads in its own thread and
//! exposes the output via [`DevServer::poll_lines`], mirroring the terminal.
//!
//! Tauri-independent: pure `std::process` + `which`, no UI dependency.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};

use super::commands::CommandSpec;

/// Windows flag to spawn without flashing a console window (`CREATE_NO_WINDOW`).
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Resolve a [`CommandSpec`] program to an executable path.
///
/// - the Gradle wrapper lives in the project (`./gradlew` → `<cwd>/gradlew.bat`
///   on Windows, `<cwd>/gradlew` elsewhere);
/// - everything else is resolved on `PATH`, which picks up the `.cmd`/`.bat`
///   shims Node/Dart/Flutter install on Windows (plain `Command::new("npx")`
///   fails there because it doesn't apply `PATHEXT`).
///
/// Falls back to the raw name so the caller still gets a useful "not found"
/// error from the spawn.
pub fn resolve_program(program: &str, cwd: &Path) -> PathBuf {
    if program == "./gradlew" || program == "gradlew" {
        let name = if cfg!(windows) { "gradlew.bat" } else { "gradlew" };
        return cwd.join(name);
    }
    crate::domain::services::runtime_env::which(program).unwrap_or_else(|_| PathBuf::from(program))
}

fn command_for(spec: &CommandSpec, cwd: &Path) -> Command {
    let mut cmd = Command::new(resolve_program(&spec.program, cwd));
    cmd.args(&spec.args).current_dir(cwd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Run `spec` to completion in `cwd`, invoking `on_line(text, is_stderr)` for
/// each output line. Blocking — intended to run on a background thread so the UI
/// stays responsive.
pub fn run_streaming(
    spec: &CommandSpec,
    cwd: &Path,
    mut on_line: impl FnMut(&str, bool),
) -> std::io::Result<std::process::ExitStatus> {
    let mut child = command_for(spec, cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");

    let (tx, rx) = channel::<(String, bool)>();
    let tx_err = tx.clone();
    let h_err = std::thread::spawn(move || pump(stderr, true, &tx_err));
    let h_out = std::thread::spawn(move || pump(stdout, false, &tx));

    // Senders drop when both pump threads finish, ending this loop.
    for (line, is_err) in rx {
        on_line(&line, is_err);
    }
    let _ = h_out.join();
    let _ = h_err.join();
    child.wait()
}

/// Read a child stream line by line into the channel until EOF or the receiver
/// is gone.
fn pump<R: std::io::Read>(reader: R, is_stderr: bool, tx: &Sender<(String, bool)>) {
    for line in BufReader::new(reader).lines().map_while(Result::ok) {
        if tx.send((line, is_stderr)).is_err() {
            break;
        }
    }
}

/// A long-running dev server (Metro / Expo). Output is collected in a background
/// thread; the UI drains it with [`poll_lines`](DevServer::poll_lines). Dropping
/// or [`stop`](DevServer::stop)ping the handle kills the process.
pub struct DevServer {
    child: Child,
    lines: Receiver<(String, bool)>,
    label: String,
}

impl DevServer {
    /// Start `spec` in `cwd` as a background server.
    pub fn start(spec: &CommandSpec, cwd: &Path) -> std::io::Result<Self> {
        let label = spec.display();
        let mut child = command_for(spec, cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        let stdout = child.stdout.take().expect("stdout piped");
        let stderr = child.stderr.take().expect("stderr piped");
        let (tx, rx) = channel::<(String, bool)>();
        let tx_err = tx.clone();
        std::thread::spawn(move || pump(stderr, true, &tx_err));
        std::thread::spawn(move || pump(stdout, false, &tx));

        Ok(Self { child, lines: rx, label })
    }

    /// Drain all output produced since the last poll. Each item is
    /// `(line, is_stderr)`. Non-blocking.
    pub fn poll_lines(&self) -> Vec<(String, bool)> {
        self.lines.try_iter().collect()
    }

    /// Whether the server process is still running.
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// The command line this server was started with (for the UI).
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Terminate the server.
    pub fn stop(&mut self) -> std::io::Result<()> {
        self.child.kill()
    }
}

impl Drop for DevServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn echo_spec(text: &str) -> CommandSpec {
        if cfg!(windows) {
            CommandSpec {
                program: "cmd".into(),
                args: vec!["/C".into(), "echo".into(), text.into()],
            }
        } else {
            CommandSpec {
                program: "sh".into(),
                args: vec!["-c".into(), format!("echo {text}")],
            }
        }
    }

    #[test]
    fn gradlew_resolves_into_the_project_dir() {
        let cwd = Path::new("/tmp/proj");
        let resolved = resolve_program("./gradlew", cwd);
        let name = resolved.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with("gradlew"));
        assert!(resolved.starts_with(cwd));
    }

    #[test]
    fn unknown_program_falls_back_to_raw_name() {
        let resolved =
            resolve_program("definitely-not-a-real-tool-xyz", Path::new("."));
        assert_eq!(resolved, PathBuf::from("definitely-not-a-real-tool-xyz"));
    }

    #[test]
    fn streams_command_output_to_completion() {
        let cwd = std::env::current_dir().unwrap();
        let mut captured = Vec::new();
        let status = run_streaming(&echo_spec("hello-from-runner"), &cwd, |line, _is_err| {
            captured.push(line.to_string());
        })
        .expect("spawns");
        assert!(status.success());
        assert!(
            captured.iter().any(|l| l.contains("hello-from-runner")),
            "expected echoed line, got {captured:?}"
        );
    }
}

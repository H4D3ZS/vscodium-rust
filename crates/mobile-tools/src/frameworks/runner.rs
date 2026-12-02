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

use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, sync_channel, Receiver};

use super::commands::CommandSpec;

const PENDING_OUTPUT_LINES: usize = 256;
const MAX_OUTPUT_LINE_BYTES: usize = 8 * 1024;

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
        let name = if cfg!(windows) {
            "gradlew.bat"
        } else {
            "gradlew"
        };
        return cwd.join(name);
    }
    core_kit::runtime_env::which(program).unwrap_or_else(|_| PathBuf::from(program))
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

    let (tx, rx) = sync_channel(PENDING_OUTPUT_LINES);
    let tx_err = tx.clone();
    let h_err = std::thread::spawn(move || pump(stderr, |line| tx_err.send((line, true)).is_ok()));
    let h_out = std::thread::spawn(move || pump(stdout, |line| tx.send((line, false)).is_ok()));

    // Senders drop when both pump threads finish, ending this loop.
    for (line, is_err) in rx {
        on_line(&line, is_err);
    }
    let _ = h_out.join();
    let _ = h_err.join();
    child.wait()
}

/// Bound the memory used by a single line, including output with no newlines.
/// Decode lossily so one undecodable byte cannot end the stream.
fn pump(reader: impl Read, mut send: impl FnMut(String) -> bool) {
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    let mut truncated = false;
    loop {
        let buf = match reader.fill_buf() {
            Ok(buf) => buf,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        if buf.is_empty() {
            if !line.is_empty() {
                send(format_output_line(&line, truncated));
            }
            break;
        }

        let newline = buf.iter().position(|&byte| byte == b'\n');
        let len = newline.unwrap_or(buf.len());
        let retained = len.min(MAX_OUTPUT_LINE_BYTES - line.len());
        line.extend_from_slice(&buf[..retained]);
        truncated |= retained < len;
        reader.consume(len + usize::from(newline.is_some()));

        if newline.is_some() {
            if !send(format_output_line(&line, truncated)) {
                break;
            }
            line.clear();
            truncated = false;
        }
    }
}

fn format_output_line(bytes: &[u8], truncated: bool) -> String {
    let mut line = String::from_utf8_lossy(bytes.strip_suffix(b"\r").unwrap_or(bytes)).into_owned();
    if truncated {
        line.push_str(" … [line truncated]");
    }
    line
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
        std::thread::spawn(move || pump(stderr, |line| tx_err.send((line, true)).is_ok()));
        std::thread::spawn(move || pump(stdout, |line| tx.send((line, false)).is_ok()));

        Ok(Self {
            child,
            lines: rx,
            label,
        })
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
        let resolved = resolve_program("definitely-not-a-real-tool-xyz", Path::new("."));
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

    #[test]
    fn output_preserves_later_lines_after_invalid_bytes_and_oversized_lines() {
        let mut input = b"first\r\ninvalid \xff\n\n".to_vec();
        input.extend(std::iter::repeat_n(b'x', MAX_OUTPUT_LINE_BYTES * 2));
        input.extend_from_slice(b"\nafter\npartial");
        let mut lines = Vec::new();
        pump(input.as_slice(), |line| {
            lines.push(line);
            true
        });

        assert_eq!(lines.len(), 6);
        assert_eq!(&lines[..3], &["first", "invalid �", ""]);
        assert_eq!(
            lines[3],
            format!("{} … [line truncated]", "x".repeat(MAX_OUTPUT_LINE_BYTES))
        );
        assert_eq!(&lines[4..], &["after", "partial"]);
    }
}

use anyhow::{anyhow, Result};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc, Arc, Mutex,
};
use terminal::vt::Terminal;

pub(crate) struct Shell {
    child: Box<dyn Child + Send + Sync>,
    master: Box<dyn MasterPty + Send>,
    input: mpsc::SyncSender<Vec<u8>>,
    screen: Arc<Mutex<Terminal>>,
    revision: Arc<AtomicU64>,
    cols: u16,
}

impl Shell {
    pub fn start(cwd: &Path, cols: u16) -> Result<Self> {
        let pair = native_pty_system().openpty(size(cols))?;
        let mut builder = CommandBuilder::new("/bin/bash");
        builder.args(["--noprofile", "--norc", "-i"]);
        builder.cwd(cwd);
        builder.env("TERM", "xterm-256color");
        builder.env("PS1", "vscodium> ");
        builder.env("HISTFILE", "/dev/null");
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let child = pair.slave.spawn_command(builder)?;
        drop(pair.slave);
        let screen = Arc::new(Mutex::new(Terminal::new(9, usize::from(cols))));
        let revision = Arc::new(AtomicU64::new(1));
        let (grid, frame) = (screen.clone(), revision.clone());
        std::thread::spawn(move || {
            let mut bytes = [0; 8_192];
            while let Ok(n) = reader.read(&mut bytes) {
                let Ok(mut grid) = grid.lock() else { break };
                if n == 0 {
                    break;
                }
                grid.feed(&bytes[..n]);
                frame.fetch_add(1, Ordering::Release);
            }
        });
        let (input, queued) = mpsc::sync_channel::<Vec<u8>>(32);
        std::thread::spawn(move || {
            for bytes in queued {
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            master: pair.master,
            input,
            screen,
            revision,
            cols,
        })
    }

    pub fn write(&self, bytes: Vec<u8>) -> Result<()> {
        self.input
            .try_send(bytes)
            .map_err(|_| anyhow!("Shell input is busy or the shell has exited"))
    }

    pub fn resize(&mut self, cols: u16) {
        if self.cols != cols && self.master.resize(size(cols)).is_ok() {
            if let Ok(mut screen) = self.screen.lock() {
                screen.resize(9, usize::from(cols));
                self.revision.fetch_add(1, Ordering::Release);
                self.cols = cols;
            }
        }
    }

    pub fn snapshot(&self, seen: &mut u64) -> Option<String> {
        let revision = self.revision.load(Ordering::Acquire);
        if *seen == revision {
            return None;
        }
        let grid = self.screen.lock().ok()?;
        let mut lines = grid.scrollback_tail_text(120);
        lines.extend(grid.screen_text());
        *seen = revision;
        Some(lines.join("\n").trim_end().to_owned())
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn size(cols: u16) -> PtySize {
    PtySize {
        rows: 9,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_real_shell_accepts_input_and_returns_unicode() {
        let dir = tempfile::tempdir().unwrap();
        let mut shell = Shell::start(dir.path(), 80).unwrap();
        shell.resize(64);
        shell
            .write("printf '%s-%s\\n' vsc 月🙂\n".as_bytes().to_vec())
            .unwrap();
        let mut revision = 0;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if shell
                .snapshot(&mut revision)
                .is_some_and(|text| text.lines().any(|line| line == "vsc-月🙂"))
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "PTY did not return the expected output"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

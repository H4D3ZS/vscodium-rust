//! Adapter launchers: stdio child process, or a child that serves DAP over TCP.

use crate::error::{DapError, Result};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// A connected byte stream pair plus the adapter process, if we own one.
pub struct Transport {
    pub reader: Box<dyn BufRead + Send>,
    pub writer: Box<dyn Write + Send>,
    pub child: Option<Child>,
}

/// Starts (or connects to) a debug adapter. One value describes one adapter
/// kind; `connect` may be called once per debug session.
pub trait Adapter: Send {
    fn name(&self) -> String;
    fn connect(&self) -> Result<Transport>;
}

/// Spawn command shared by both launchers.
#[derive(Clone, Debug, Default)]
pub struct Spawn {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
}

impl Spawn {
    fn command(&self) -> Command {
        let mut c = Command::new(&self.program);
        c.args(&self.args);
        if let Some(d) = &self.cwd {
            c.current_dir(d);
        }
        core_kit::runtime_env::apply_to(&mut c);
        c
    }
}

/// Adapter speaking DAP on its stdin/stdout (lldb-dap, debugpy.adapter).
pub struct StdioAdapter {
    pub label: String,
    pub spawn: Spawn,
}

impl Adapter for StdioAdapter {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn connect(&self) -> Result<Transport> {
        let mut child = self
            .spawn
            .command()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let io = (child.stdin.take(), child.stdout.take());
        let (Some(stdin), Some(stdout)) = io else {
            return Err(DapError::Protocol("adapter stdio unavailable".into()));
        };
        Ok(Transport { reader: Box::new(BufReader::new(stdout)), writer: Box::new(stdin), child: Some(child) })
    }
}

/// Adapter run as a TCP server (codelldb, dlv dap, js-debug). `{port}` in
/// `spawn.args` is replaced by a free local port.
pub struct TcpAdapter {
    pub label: String,
    pub spawn: Spawn,
}

impl Adapter for TcpAdapter {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn connect(&self) -> Result<Transport> {
        let port = free_port()?;
        let mut spawn = self.spawn.clone();
        for a in &mut spawn.args {
            *a = a.replace("{port}", &port.to_string());
        }
        let mut child = spawn.command().stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        match connect_retry(port, &mut child) {
            Ok(s) => {
                let r = s.try_clone()?;
                Ok(Transport { reader: Box::new(BufReader::new(r)), writer: Box::new(s), child: Some(child) })
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    }
}

fn free_port() -> Result<u16> {
    Ok(TcpListener::bind(("127.0.0.1", 0))?.local_addr()?.port())
}

fn connect_retry(port: u16, child: &mut Child) -> Result<TcpStream> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Ok(s) = TcpStream::connect(("127.0.0.1", port)) {
            let _ = s.set_nodelay(true);
            return Ok(s);
        }
        if let Ok(Some(st)) = child.try_wait() {
            return Err(DapError::Protocol(format!("adapter exited early ({st})")));
        }
        if Instant::now() > deadline {
            return Err(DapError::Timeout("connecting to adapter".into()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Connect to an already-running adapter server (attach-to-server setups).
pub struct TcpConnect {
    pub label: String,
    pub addr: String,
}

impl Adapter for TcpConnect {
    fn name(&self) -> String {
        self.label.clone()
    }

    fn connect(&self) -> Result<Transport> {
        let s = TcpStream::connect(&self.addr)?;
        let r = s.try_clone()?;
        Ok(Transport { reader: Box::new(BufReader::new(r)), writer: Box::new(s), child: None })
    }
}

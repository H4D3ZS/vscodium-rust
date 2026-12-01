//! Typed wrappers over the IPC calls, plus handler registration.

use std::collections::HashMap;
use std::io::{BufReader, Stdin, Stdout};
use std::ops::{Deref, DerefMut};

use extension_protocol::{read_frame, write_frame, Call, CompletionItem, Diagnostic, Frame, Level, Reply};

type Handler = Box<dyn FnMut(&mut Api) -> Result<(), String>>;
type Complete = Box<dyn FnMut(&mut Api, &str, u32, u32) -> Vec<CompletionItem>>;
type Hover = Box<dyn FnMut(&mut Api, &str, u32, u32) -> Option<String>>;

/// Calls into the IDE. Capability-gated calls return `Err` unless the
/// manifest declares the capability and the user approved it.
pub struct Api {
    pub(crate) reader: BufReader<Stdin>,
    pub(crate) writer: Stdout,
    next_id: u64,
}

impl Api {
    pub(crate) fn new() -> Self {
        Self { reader: BufReader::new(std::io::stdin()), writer: std::io::stdout(), next_id: 1 }
    }

    fn call(&mut self, call: Call) -> Result<Reply, String> {
        let id = self.next_id;
        self.next_id += 1;
        write_frame(&mut self.writer, &Frame::Req { id, call }).map_err(|e| e.to_string())?;
        loop {
            match read_frame(&mut self.reader).map_err(|e| e.to_string())? {
                Frame::Res { id: got, reply } if got == id => {
                    return match reply {
                        Reply::Err(e) => Err(e),
                        r => Ok(r),
                    }
                }
                Frame::Res { .. } => {}
                _ => return Err("unexpected frame while waiting for a reply".into()),
            }
        }
    }

    fn ok(&mut self, call: Call) -> Result<(), String> {
        self.call(call).map(|_| ())
    }

    pub fn notify(&mut self, level: Level, message: &str) -> Result<(), String> {
        self.ok(Call::Notify { level, message: message.into() })
    }

    pub fn status_item(&mut self, id: &str, text: &str, tooltip: Option<&str>) -> Result<(), String> {
        self.ok(Call::SetStatusItem { id: id.into(), text: text.into(), tooltip: tooltip.map(Into::into) })
    }

    /// Capability `workspace-read`. `path` is relative to the workspace root.
    pub fn read_file(&mut self, path: &str) -> Result<Vec<u8>, String> {
        match self.call(Call::ReadFile { path: path.into() })? {
            Reply::Bytes(b) => Ok(b),
            _ => Err("bad reply".into()),
        }
    }

    /// Capability `workspace-write`.
    pub fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), String> {
        self.ok(Call::WriteFile { path: path.into(), data: data.to_vec() })
    }

    /// Capability `settings-read`.
    pub fn setting(&mut self, key: &str) -> Result<Option<String>, String> {
        match self.call(Call::GetSetting { key: key.into() })? {
            Reply::Setting(s) => Ok(s),
            _ => Err("bad reply".into()),
        }
    }

    /// Capability `language-features`.
    pub fn publish_diagnostics(&mut self, path: &str, diagnostics: Vec<Diagnostic>) -> Result<(), String> {
        self.ok(Call::PublishDiagnostics { path: path.into(), diagnostics })
    }

    /// Capability `http`. The IDE fetches on your behalf (SSRF-guarded); the
    /// process itself has no network access when sandboxed.
    pub fn http_get(&mut self, url: &str) -> Result<Vec<u8>, String> {
        match self.call(Call::HttpGet { url: url.into() })? {
            Reply::Bytes(b) => Ok(b),
            _ => Err("bad reply".into()),
        }
    }
}

/// Passed to `activate`: an [`Api`] plus handler registration.
pub struct Context {
    pub(crate) api: Api,
    pub(crate) commands: HashMap<String, Handler>,
    pub(crate) complete: Option<Complete>,
    pub(crate) hover: Option<Hover>,
}

impl Deref for Context {
    type Target = Api;
    fn deref(&self) -> &Api {
        &self.api
    }
}

impl DerefMut for Context {
    fn deref_mut(&mut self) -> &mut Api {
        &mut self.api
    }
}

impl Context {
    pub(crate) fn new(api: Api) -> Self {
        Self { api, commands: HashMap::new(), complete: None, hover: None }
    }

    /// Registers a command shown in the palette and runs `handler` when invoked.
    pub fn command(
        &mut self,
        id: &str,
        title: &str,
        handler: impl FnMut(&mut Api) -> Result<(), String> + 'static,
    ) -> Result<(), String> {
        self.api.ok(Call::RegisterCommand { id: id.into(), title: title.into() })?;
        self.commands.insert(id.into(), Box::new(handler));
        Ok(())
    }

    /// Capability `language-features`. `(path, line, column)`, zero-based.
    pub fn on_complete(&mut self, f: impl FnMut(&mut Api, &str, u32, u32) -> Vec<CompletionItem> + 'static) {
        self.complete = Some(Box::new(f));
    }

    /// Capability `language-features`.
    pub fn on_hover(&mut self, f: impl FnMut(&mut Api, &str, u32, u32) -> Option<String> + 'static) {
        self.hover = Some(Box::new(f));
    }
}

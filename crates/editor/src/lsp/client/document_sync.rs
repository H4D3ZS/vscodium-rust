use super::*;

#[derive(Clone, Copy)]
pub(super) struct DocumentVersion {
    version: i32,
    hash: u64,
    end: (usize, usize),
    pending_change: Option<u64>,
}

impl DocumentVersion {
    fn new(version: i32, text: &str) -> Self {
        let (mut line, mut col, mut previous_cr) = (0, 0, false);
        for ch in text.chars() {
            match ch {
                '\r' => {
                    line += 1;
                    col = 0;
                }
                '\n' if previous_cr => {}
                '\n' => {
                    line += 1;
                    col = 0;
                }
                _ => col += ch.len_utf16(),
            }
            previous_cr = ch == '\r';
        }
        Self {
            version,
            hash: text_hash(text),
            end: (line, col),
            pending_change: None,
        }
    }
}

pub(super) struct ServerFeatures {
    change_kind: u64,
    open_close: bool,
    save_text: Option<bool>,
    pub(super) pull_diagnostics: bool,
    pub(super) signature_help: bool,
}

impl ServerFeatures {
    pub(super) fn from_initialize(response: &Value) -> Self {
        let capabilities = &response["result"]["capabilities"];
        let sync = &capabilities["textDocumentSync"];
        Self {
            change_kind: sync
                .as_u64()
                .or_else(|| sync["change"].as_u64())
                .unwrap_or(0),
            // Servers that use the shorthand sync kind expect open/close notifications.
            open_close: sync["openClose"]
                .as_bool()
                .unwrap_or_else(|| sync.as_u64().is_some_and(|kind| kind != 0)),
            save_text: match &sync["save"] {
                Value::Bool(true) => Some(false),
                Value::Object(options) => Some(
                    options
                        .get("includeText")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                ),
                _ => None,
            },
            pull_diagnostics: capabilities
                .get("diagnosticProvider")
                .is_some_and(Value::is_object),
            signature_help: capabilities["signatureHelpProvider"].is_object(),
        }
    }

    pub(super) fn write_notification(
        &self,
        writer: &SharedWriter,
        mut message: Value,
    ) -> Result<()> {
        match message["method"].as_str() {
            Some("textDocument/didOpen" | "textDocument/didClose") if !self.open_close => {
                return Ok(())
            }
            Some("textDocument/didChange") => match self.change_kind {
                0 => return Ok(()),
                2 => {}
                _ => {
                    if let Some(change) = message["params"]["contentChanges"][0].as_object_mut() {
                        change.remove("range");
                    }
                }
            },
            Some("textDocument/didSave") => match self.save_text {
                None => return Ok(()),
                Some(false) => {
                    if let Some(params) = message["params"].as_object_mut() {
                        params.remove("text");
                    }
                }
                Some(true) => {}
            },
            _ => {}
        }
        write_frame_to(writer, &message)
    }
}

impl NativeLspClient {
    /// Open a document, or update the already-open copy.
    pub fn did_open(&self, path: &Path, language_id: &str, text: &str) -> Result<()> {
        let mut docs = self
            .docs
            .lock()
            .map_err(|_| anyhow!("LSP documents poisoned"))?;
        if let Some(previous) = docs.get_mut(path) {
            return self.send_change(path, text, previous);
        }
        self.send_notification("textDocument/didOpen", json!({
            "textDocument": {"uri": path_to_uri(path), "languageId": language_id, "version": 1, "text": text}
        }))?;
        docs.insert(path.to_path_buf(), DocumentVersion::new(1, text));
        Ok(())
    }

    pub fn did_change(&self, path: &Path, text: &str) -> Result<()> {
        let mut docs = self
            .docs
            .lock()
            .map_err(|_| anyhow!("LSP documents poisoned"))?;
        let previous = docs
            .get_mut(path)
            .ok_or_else(|| anyhow!("Document was never opened"))?;
        self.send_change(path, text, previous)
    }

    /// Reserve an edit before handing its snapshot to a background worker.
    pub fn reserve_change(&self, path: &Path) -> Option<u64> {
        let mut docs = self.docs.lock().ok()?;
        let doc = docs.get_mut(path)?;
        let ticket = self.next_document_change.fetch_add(1, Ordering::Relaxed);
        doc.pending_change = Some(ticket);
        Some(ticket)
    }

    /// A later edit, save, or close supersedes a queued snapshot.
    pub fn did_change_if_current(&self, path: &Path, text: &str, ticket: u64) -> Result<()> {
        let mut docs = self
            .docs
            .lock()
            .map_err(|_| anyhow!("LSP documents poisoned"))?;
        if let Some(doc) = docs
            .get_mut(path)
            .filter(|doc| doc.pending_change == Some(ticket))
        {
            self.send_change(path, text, doc)?;
        }
        Ok(())
    }

    fn send_change(&self, path: &Path, text: &str, previous: &mut DocumentVersion) -> Result<()> {
        previous.pending_change = None;
        let next = DocumentVersion::new(previous.version + 1, text);
        if next.hash == previous.hash {
            return Ok(());
        }
        let (line, character) = previous.end;
        self.send_notification(
            "textDocument/didChange",
            json!({
                "textDocument": {"uri": path_to_uri(path), "version": next.version},
                "contentChanges": [{
                    "range": {
                        "start": {"line": 0, "character": 0},
                        "end": {"line": line, "character": character}
                    },
                    "text": text
                }]
            }),
        )?;
        *previous = next;
        Ok(())
    }

    /// Flush the saved text before notifying servers that subscribe to saves.
    pub fn did_save(&self, path: &Path, text: &str) -> Result<()> {
        let mut docs = self
            .docs
            .lock()
            .map_err(|_| anyhow!("LSP documents poisoned"))?;
        if let Some(previous) = docs.get_mut(path) {
            self.send_change(path, text, previous)?;
            self.send_notification(
                "textDocument/didSave",
                json!({
                    "textDocument": {"uri": path_to_uri(path)},
                    "text": text,
                }),
            )?;
        }
        Ok(())
    }

    pub fn did_close(&self, path: &Path) -> Result<()> {
        let mut docs = self
            .docs
            .lock()
            .map_err(|_| anyhow!("LSP documents poisoned"))?;
        if docs.contains_key(path) {
            self.send_notification(
                "textDocument/didClose",
                json!({
                    "textDocument": {"uri": path_to_uri(path)}
                }),
            )?;
            docs.remove(path);
            if let Ok(mut diagnostics) = self.diagnostics.write() {
                diagnostics.remove(&absolute_path(path));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_utf16_end_for_incremental_replacement() {
        assert_eq!(DocumentVersion::new(1, "😀\r\n👩x").end, (1, 3));
        assert_eq!(DocumentVersion::new(1, "line\n").end, (1, 0));
        assert_eq!(DocumentVersion::new(1, "a\rb").end, (1, 1));
    }
}

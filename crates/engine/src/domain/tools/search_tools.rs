//! Search and analysis tools: search_codebase, grep, find_by_name, analyze_symbols, etc.
use super::registry::AiTools;
use crate::domain::safe_io;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};

impl AiTools {
    pub(crate) async fn search_codebase(&self, args: Value) -> Result<Value> {
        let query = args
            .get("query")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing query"))?
            .to_string();
        let max_results = args
            .get("max_results")
            .and_then(|v| v.as_u64())
            .unwrap_or(30) as usize;
        let q_lower = query.to_lowercase();
        let root = self.root_path.lock().await.clone();
        let ignore_set = crate::cursor_compat::CursorIgnoreSet::load(
            &root,
            crate::cursor_compat::IgnoreScope::AiAccess,
        );
        let mut text_matches = Vec::new();
        for entry in walkdir::WalkDir::new(&root)
            .max_depth(10)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
        {
            let path = entry.path();
            if ignore_set.is_ignored(path) {
                continue;
            }
            if safe_io::should_skip_path(path) {
                continue;
            }

            // Use central safety limit for file size
            if let Ok(meta) = std::fs::metadata(path) {
                if meta.len() > safe_io::MAX_TEXT_FILE_SIZE / 2 {
                    continue;
                }
            } else {
                continue;
            }

            if let Ok(content) = std::fs::read_to_string(path) {
                for (i, line) in content.lines().enumerate() {
                    if line.to_lowercase().contains(&q_lower) {
                        let rel = path
                            .strip_prefix(&root)
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_else(|_| path.to_string_lossy().to_string());
                        text_matches
                            .push(json!({ "file": rel, "line": i + 1, "preview": line.trim() }));
                        if text_matches.len() >= max_results {
                            break;
                        }
                    }
                }
            }
            if text_matches.len() >= max_results {
                break;
            }
        }
        let sym_defs = self.memory_store.query_symbols(&q_lower, 20).await;
        let symbol_matches: Vec<Value> = sym_defs
            .iter()
            .map(|s| {
                json!({
                    "symbol": s.name, "kind": s.kind, "file": s.path, "line_start": s.line_range.0
                })
            })
            .collect();
        Ok(
            json!({ "status": "success", "text_matches": text_matches, "symbol_matches": symbol_matches }),
        )
    }

    pub(crate) async fn get_lsp_diagnostics(&self, args: Value) -> Result<Value> {
        let path_str = args
            .get("path")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing path"))?;
        let root = self.root_path.lock().await.clone();
        let full_path = self.validate_path(&root, path_str)?;
        let uri = format!("file:///{}", full_path.to_string_lossy().replace('\\', "/"));
        if let Some(state) = self.editor_state() {
            let router = state.editor.lsp_router.lock().await;
            if let Some(client_arc) = router.client_for_uri(&uri).await {
                let mut client = client_arc.lock().await;
                if let Ok(result) = client
                    .request_with_response(
                        "textDocument/diagnostic",
                        json!({
                            "textDocument": { "uri": uri }
                        }),
                    )
                    .await
                {
                    return Ok(json!({ "status": "success", "diagnostics": result }));
                }
            }
        }
        Ok(json!({ "status": "success", "diagnostics": [] }))
    }

    /// The `grep` tool. Was a hand-rolled `rg` subprocess with its own
    /// `--json` parsing loop, which meant it never benefited from the
    /// tgrep-first engine order or the shared JSON parser wired into
    /// `ripgrep_search` — the *only* other caller of that hardcoded path was
    /// `search_files` (`fs_tools.rs`), so `grep` (the more commonly reached
    /// tool name) was quietly the slow, tgrep-blind path. Routed through the
    /// shared engine now; `fixed_string: true` and case-sensitive are kept
    /// exactly as before (the old code passed `--fixed-string`, no `-i`) —
    /// only the engine underneath changed, not the search semantics.
    ///
    /// Note: the tool's own schema calls `query` a "regex pattern", which
    /// this fixed-string behavior has never actually matched — a real
    /// mismatch, left alone here since fixing it changes what existing
    /// regex-metacharacter queries do, which is a separate, deliberate call
    /// to make, not a silent side effect of a routing fix.
    pub(crate) async fn grep(&self, args: Value) -> Result<Value> {
        let query = args
            .get("query")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing query"))?;
        let path = args.get("path").and_then(|v| v.as_str());
        let root = self.root_path.lock().await.clone();
        let search_path = path.map(|p| root.join(p)).unwrap_or(root.clone());

        let hits =
            crate::domain::indexing::safe_search::search(crate::ripgrep_search::RipgrepQuery {
                pattern: query,
                root: &search_path,
                include: None,
                max_results: 200,
                case_insensitive: false,
                fixed_string: true,
                file: None,
            });
        let results: Vec<Value> = match hits {
            Ok(hits) => hits
                .into_iter()
                .map(|h| json!({ "file": h.path, "line": h.line, "content": h.content }))
                .collect(),
            Err(_) => Vec::new(),
        };
        Ok(json!({ "status": "success", "results": results }))
    }

    pub(crate) async fn find_by_name(&self, args: Value) -> Result<Value> {
        let query = args
            .get("query")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing query"))?;
        let path = args.get("path").and_then(|v| v.as_str());
        let root = self.root_path.lock().await.clone();
        let search_root = path.map(|p| root.join(p)).unwrap_or(root.clone());
        let mut matches = Vec::new();
        for entry in walkdir::WalkDir::new(&search_root)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.contains(&query.to_lowercase()) {
                let rel = entry
                    .path()
                    .strip_prefix(&root)
                    .unwrap_or(entry.path())
                    .to_string_lossy()
                    .to_string();
                matches.push(rel);
                if matches.len() >= 50 {
                    break;
                }
            }
        }
        Ok(json!({ "status": "success", "matches": matches }))
    }

    pub(crate) async fn get_directory_structure(&self, args: Value) -> Result<Value> {
        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or(".");
        let root = self.root_path.lock().await.clone();
        let target = root.join(path);
        let mut entries = Vec::new();
        if let Ok(read_dir) = std::fs::read_dir(&target) {
            for entry in read_dir.filter_map(|e| e.ok()) {
                let name = entry.file_name().to_string_lossy().to_string();
                let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                entries.push(json!({ "name": name, "type": if is_dir { "dir" } else { "file" } }));
            }
        }
        Ok(json!({ "status": "success", "path": path, "entries": entries }))
    }

    pub async fn analyze_file_symbols(&self, args: Value) -> Result<Value> {
        let path_str = args
            .get("path")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing path"))?;
        let root = self.root_path.lock().await.clone();
        let full_path = self.validate_read_path(&root, path_str).await?;
        let content = safe_io::safe_read(&full_path)?;
        let ext = full_path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let symbols = crate::context_indexer::ContextIndexer::extract_symbols(&content, ext);
        Ok(json!({ "status": "success", "path": path_str, "symbols": symbols }))
    }

    pub async fn get_symbol_graph(&self, _args: Value) -> Result<Value> {
        Ok(json!({ "status": "success", "symbol_count": 0 }))
    }
}

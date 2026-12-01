use super::*;

/// Append `p` unless it is `None` or already present (keeps search order stable).
fn add_unique(roots: &mut Vec<PathBuf>, p: Option<PathBuf>) {
    if let Some(p) = p {
        if !roots.contains(&p) {
            roots.push(p);
        }
    }
}

/// An app data folder: its `kortex` and `models` subfolders, then (optionally) itself.
fn add_app_dir(roots: &mut Vec<PathBuf>, base: PathBuf, include_base: bool) {
    for sub in ["kortex", "models"] {
        add_unique(roots, Some(base.join(sub)));
    }
    if include_base {
        add_unique(roots, Some(base));
    }
}

/// `start` and up to four of its ancestors.
fn add_ancestors(roots: &mut Vec<PathBuf>, start: Option<&Path>) {
    let mut curr = start;
    for _ in 0..5 {
        let Some(d) = curr else { break };
        add_unique(roots, Some(d.to_path_buf()));
        curr = d.parent();
    }
}

impl HadesNativeState {
    pub fn scan_dir_for_gguf(dir: &Path, models: &mut Vec<String>, depth: usize, max_depth: usize) {
        if depth > max_depth || !dir.is_dir() {
            return;
        }
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    Self::scan_dir_for_gguf(&path, models, depth + 1, max_depth);
                } else if let Some(ext) = path.extension() {
                    if ext.to_string_lossy().eq_ignore_ascii_case("gguf") {
                        if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                            // Filter out non-model vocab files
                            if file_name.starts_with("ggml-vocab")
                                || file_name.starts_with("vocab-")
                            {
                                continue;
                            }
                            if !models.contains(&file_name.to_string()) {
                                models.push(file_name.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    /// Cross-platform search roots where local LLM models (GGUF weights)
    /// may reside on Linux, macOS, or Windows.
    pub fn local_model_search_roots(workspace_root: &Path) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = Vec::new();
        let home = dirs::home_dir();
        let data_local = dirs::data_local_dir();
        let env_path = |k: &str| std::env::var(k).ok().map(PathBuf::from);
        let hub = |base: PathBuf| base.join("huggingface").join("hub");

        // 1. Hugging Face cache across Linux, macOS, and Windows
        add_unique(&mut roots, env_path("HF_HOME").map(|p| p.join("hub")));
        add_unique(&mut roots, dirs::cache_dir().map(hub));
        add_unique(&mut roots, home.as_ref().map(|h| hub(h.join(".cache"))));
        add_unique(
            &mut roots,
            env_path("USERPROFILE").map(|p| hub(p.join(".cache"))),
        );

        // 2. Lemonade Server models
        add_unique(
            &mut roots,
            home.as_ref().map(|h| h.join(".lemonade").join("models")),
        );
        add_unique(
            &mut roots,
            data_local
                .as_ref()
                .map(|d| d.join("lemonade_server").join("models")),
        );
        // The macOS installer is system-wide, not per-user: it sets HF_HOME to
        // `/Library/Application Support/lemonade` for its own daemon only, so a
        // model pulled through Lemonade lands in a root nothing else knows
        // about. Without this the picker reports "none found on disk" while the
        // machine's only GGUF sits right there.
        #[cfg(target_os = "macos")]
        add_unique(
            &mut roots,
            Some(PathBuf::from("/Library/Application Support/lemonade").join("hub")),
        );

        // 3. LM Studio models
        add_unique(
            &mut roots,
            home.as_ref()
                .map(|h| h.join(".cache").join("lm-studio").join("models")),
        );
        add_unique(
            &mut roots,
            data_local
                .as_ref()
                .map(|d| d.join("lm-studio").join("models")),
        );

        // 4. Ollama models
        add_unique(&mut roots, env_path("OLLAMA_MODELS"));
        add_unique(
            &mut roots,
            home.as_ref().map(|h| h.join(".ollama").join("models")),
        );

        // 5. App Data / User Data directories (VSCodium Rust & vscodium-rust)
        if let Some(data_local) = &data_local {
            for name in ["VSCodium Rust", "vscodium-rust"] {
                add_app_dir(&mut roots, data_local.join(name), true);
            }
        }
        if let Some(local_app) = env_path("LOCALAPPDATA") {
            add_app_dir(&mut roots, local_app.join("VSCodium Rust"), true);
        }
        if let Some(home) = &home {
            add_app_dir(&mut roots, home.join(".vscodium-rust"), false);
        }

        // 6. Application Executable directory and parent roots
        if let Ok(exe) = std::env::current_exe() {
            add_ancestors(&mut roots, exe.parent());
        }

        // 7. Workspace root and ancestor directories
        if workspace_root.is_dir() {
            add_unique(&mut roots, Some(workspace_root.to_path_buf()));
        }
        if let Ok(cwd) = std::env::current_dir() {
            add_ancestors(&mut roots, Some(cwd.as_path()));
        }
        roots
    }

    /// Find a scanned GGUF's real file on disk, so the UI can say "on disk"
    /// or "missing" instead of guessing. Checks all cross-platform roots.
    pub fn locate_local_model_file(&self, file_name: &str) -> Option<PathBuf> {
        if file_name.is_empty() {
            return None;
        }
        let target = Path::new(file_name);
        if target.is_absolute() && target.is_file() {
            return Some(target.to_path_buf());
        }

        let roots = Self::local_model_search_roots(&self.workspace.root);

        // Dedicated resolution for Tartarus Reflex model
        if file_name.to_lowercase().contains("tartarus") {
            for root in &roots {
                for cand in [
                    root.join("models")
                        .join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("training")
                        .join("output")
                        .join("tartarus_0.5b_reflex_merged")
                        .join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("training")
                        .join("output")
                        .join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("kortex")
                        .join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                    root.join("tartarus_0.5b_reflex_merged-Q8_0.gguf"),
                ] {
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }

        // General directory search across roots
        for root in &roots {
            for dir in [
                root.clone(),
                root.join("kortex"),
                root.join("models"),
                root.join("training").join("output"),
            ] {
                let direct = dir.join(file_name);
                if direct.is_file() {
                    return Some(direct);
                }
                if direct.is_dir()
                    && (direct.join("config.json").is_file()
                        || direct.join("model.safetensors").is_file())
                {
                    return Some(direct);
                }
                // Check 1-level subdirectories for the target file
                if let Ok(entries) = std::fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let sub = entry.path();
                        if sub.is_dir() {
                            let sub_file = sub.join(file_name);
                            if sub_file.is_file() {
                                return Some(sub_file);
                            }
                        }
                    }
                }
            }
        }

        // Hugging Face snapshot search across any hub directory
        for root in &roots {
            if root.file_name().map(|n| n == "hub").unwrap_or(false) && root.is_dir() {
                if let Ok(repos) = std::fs::read_dir(root) {
                    for repo in repos.flatten() {
                        let snaps = repo.path().join("snapshots");
                        let Ok(snapshot_dirs) = std::fs::read_dir(&snaps) else {
                            continue;
                        };
                        for snap in snapshot_dirs.flatten() {
                            let cand = snap.path().join(file_name);
                            if cand.is_file() {
                                return Some(cand);
                            }
                            if let Ok(files) = std::fs::read_dir(snap.path()) {
                                for f in files.flatten() {
                                    let fname = f.file_name().to_string_lossy().to_string();
                                    if fname.eq_ignore_ascii_case(file_name)
                                        || (file_name.to_lowercase().contains("escha")
                                            && fname.to_lowercase().contains("escha")
                                            && fname.to_lowercase().ends_with(".gguf"))
                                    {
                                        return Some(f.path());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        None
    }

    /// Models actually present on disk across Linux, macOS, and Windows.
    /// Nothing is seeded: an empty result means no local GGUF was found.
    pub fn scan_local_gguf_models(workspace_root: &Path) -> Vec<String> {
        let mut models: Vec<String> = Vec::new();
        let roots = Self::local_model_search_roots(workspace_root);

        for root in &roots {
            if !root.is_dir() {
                continue;
            }
            if root.file_name().map(|n| n == "hub").unwrap_or(false) {
                // Hugging Face Hub directory: deep scan for snapshots/*.gguf
                Self::scan_dir_for_gguf(root, &mut models, 0, 5);
            } else {
                Self::scan_dir_for_gguf(root, &mut models, 0, 2);
                for sub in ["kortex", "models", "training/output"] {
                    let p = root.join(sub);
                    if p.is_dir() {
                        Self::scan_dir_for_gguf(&p, &mut models, 0, 2);
                    }
                }
            }
        }

        // Fallback check for Tartarus Reflex model if present in training outputs
        if workspace_root.is_dir() {
            let has_tartarus = models
                .iter()
                .any(|m| m.contains("tartarus") && m.ends_with(".gguf"));
            if !has_tartarus {
                let cand = workspace_root
                    .join("training")
                    .join("output")
                    .join("tartarus_0.5b_reflex_merged")
                    .join("tartarus_0.5b_reflex_merged-Q8_0.gguf");
                if cand.is_file() {
                    models.push("tartarus_0.5b_reflex_merged-Q8_0.gguf".to_string());
                }
            }
        }

        // Deduplicate and filter out non-models
        models.retain(|m| !m.starts_with("ggml-vocab") && !m.starts_with("vocab-"));
        if models
            .iter()
            .any(|m| m.contains("tartarus") && m.ends_with(".gguf"))
        {
            models.retain(|m| m != "tartarus_0.5b_reflex_merged");
        }
        models.dedup();
        models
    }

    /// Cloud models this machine can actually reach: one entry per provider
    /// whose API key is present. No key, no model.
    pub fn credentialed_cloud_models(&self) -> Vec<String> {
        let mut out = Vec::new();
        let has = |k: &str| !k.trim().is_empty();
        if has(&self.models.anthropic_key) {
            out.push("Claude (Anthropic API)".to_string());
        }
        if has(&self.models.openai_key) {
            out.push("GPT (OpenAI API)".to_string());
        }
        if has(&self.models.gemini_key) {
            out.push("Gemini (Google AI API)".to_string());
        }
        if has(&self.models.deepseek_key) {
            out.push("DeepSeek V3 (DeepSeek API)".to_string());
        }
        if has(&self.models.modelscope_key) {
            out.push("Qwen (ModelScope API)".to_string());
        }
        out
    }
}

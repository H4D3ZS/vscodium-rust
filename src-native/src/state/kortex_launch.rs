//! Pure lookups used to start the local Kortex (llama-server) engine: where to
//! search, which GGUF to load and which binary to run. No `AppState` access.

use ::engine::domain::ai::local_runtime::llamacpp::install::{installed_server, SERVER_BIN};
use std::path::{Path, PathBuf};

const BONSAI_FILE: &str = "Ternary-Bonsai-27B-Abliterated-LowDeg-Q2_0.gguf";
const BONSAI_REPO: &str = "models--Hikari07jp--Ternary-Bonsai-27B-Abliterated-LowDeg-GGUF";
const TARTARUS_FILE: &str = "tartarus_0.5b_reflex_merged-Q8_0.gguf";

fn is_gguf(p: &Path) -> bool {
    p.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"))
}

/// Directories to look in: the executable's ancestors (installed app), the
/// workspace, the working directory and the Windows local install path.
pub(crate) fn search_roots(workspace: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        let mut curr = exe.parent();
        for _ in 0..5 {
            let Some(dir) = curr else { break };
            roots.push(dir.to_path_buf());
            curr = dir.parent();
        }
    }
    if let Some(ws) = workspace.filter(|w| w.is_dir()) {
        roots.push(ws.to_path_buf());
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        roots.push(PathBuf::from(local_app).join("VSCodium Rust"));
    }
    roots
}

/// A located path is either the model file itself or a folder holding one.
pub(crate) fn gguf_in(p: PathBuf) -> Option<PathBuf> {
    if p.is_file() {
        return Some(p);
    }
    if p.is_dir() {
        let entries = std::fs::read_dir(&p).ok()?;
        return entries.flatten().map(|e| e.path()).find(|ep| is_gguf(ep));
    }
    None
}

fn first_file(cands: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    cands.into_iter().find(|c| c.is_file())
}

pub(crate) fn find_tartarus(roots: &[PathBuf]) -> Option<PathBuf> {
    roots.iter().find_map(|root| {
        first_file([
            root.join("models").join(TARTARUS_FILE),
            root.join("training")
                .join("output")
                .join("tartarus_0.5b_reflex_merged")
                .join(TARTARUS_FILE),
            root.join("training").join("output").join(TARTARUS_FILE),
            root.join("kortex").join(TARTARUS_FILE),
            root.join(TARTARUS_FILE),
        ])
    })
}

fn hub_dirs() -> Vec<PathBuf> {
    let mut dirs_ = Vec::new();
    for var in ["USERPROFILE", "HOME"] {
        if let Ok(h) = std::env::var(var) {
            dirs_.push(
                PathBuf::from(&h)
                    .join(".cache")
                    .join("huggingface")
                    .join("hub"),
            );
        }
    }
    if let Some(h) = dirs::home_dir() {
        let p = h.join(".cache").join("huggingface").join("hub");
        if !dirs_.contains(&p) {
            dirs_.push(p);
        }
    }
    dirs_
}

/// The Ternary Bonsai repo: registry-pinned snapshot first, then any snapshot.
fn bonsai_repo_model(hf_hub: &Path) -> Option<PathBuf> {
    let repo = hf_hub.join(BONSAI_REPO);
    if !repo.is_dir() {
        return None;
    }
    let pinned = std::fs::read_to_string(repo.join(".lemonade_registry.json"))
        .ok()
        .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok())
        .and_then(|v| {
            v.get("snapshot_id")
                .and_then(|s| s.as_str())
                .map(str::to_string)
        });
    if let Some(id) = pinned {
        if let Some(c) = first_file([repo.join("snapshots").join(id).join(BONSAI_FILE)]) {
            return Some(c);
        }
    }
    let snaps = std::fs::read_dir(repo.join("snapshots")).ok()?;
    snaps
        .flatten()
        .map(|s| s.path())
        .filter(|p| p.is_dir())
        .find_map(|snap| {
            first_file([snap.join(BONSAI_FILE)]).or_else(|| {
                std::fs::read_dir(&snap)
                    .ok()?
                    .flatten()
                    .map(|f| f.path())
                    .find(|p| is_gguf(p))
            })
        })
}

/// Any snapshot in any hub repo holding `model_name` (or a Bonsai file).
fn hub_scan(hf_hub: &Path, model_name: &str, is_bonsai: bool) -> Option<PathBuf> {
    for repo in std::fs::read_dir(hf_hub).ok()?.flatten() {
        let repo_name = repo.file_name().to_string_lossy().to_lowercase();
        let repo_is_bonsai =
            is_bonsai && (repo_name.contains("bonsai") || repo_name.contains("hikari"));
        let Ok(snaps) = std::fs::read_dir(repo.path().join("snapshots")) else {
            continue;
        };
        for snap in snaps.flatten() {
            let sp = snap.path();
            if repo_is_bonsai {
                if let Some(c) = first_file([sp.join(BONSAI_FILE)]) {
                    return Some(c);
                }
            }
            if let Some(c) = first_file([sp.join(model_name)]) {
                return Some(c);
            }
            let Ok(files) = std::fs::read_dir(&sp) else {
                continue;
            };
            for f in files.flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                if name.eq_ignore_ascii_case(model_name)
                    || (is_bonsai
                        && name.to_lowercase().contains("bonsai")
                        && name.to_lowercase().ends_with(".gguf"))
                {
                    return Some(f.path());
                }
            }
        }
    }
    None
}

pub(crate) fn find_in_hf_hub(model_name: &str, is_bonsai: bool) -> Option<PathBuf> {
    hub_dirs()
        .into_iter()
        .filter(|h| h.is_dir())
        .find_map(|hub| {
            let bonsai = if is_bonsai {
                bonsai_repo_model(&hub)
            } else {
                None
            };
            bonsai.or_else(|| hub_scan(&hub, model_name, is_bonsai))
        })
}

pub(crate) fn find_in_roots(
    roots: &[PathBuf],
    model_name: &str,
    is_bonsai: bool,
) -> Option<PathBuf> {
    roots.iter().find_map(|root| {
        let mut cands = vec![
            root.join("kortex").join(model_name),
            root.join("models").join(model_name),
            root.join(model_name),
        ];
        if is_bonsai {
            cands.push(root.join("models").join(BONSAI_FILE));
            cands.push(root.join("kortex").join(BONSAI_FILE));
            cands.push(root.join(BONSAI_FILE));
        }
        first_file(cands)
    })
}

/// The Kortex / Prism llama-server binary. The bundled AMD/Windows builds are
/// tried first (via the platform-correct [`SERVER_BIN`] name — no `.exe` on
/// Unix), then any `llama-server` found through `LLAMA_SERVER_PATH`, the managed
/// install, or `PATH` — which is how it resolves on macOS/Linux, where the
/// bundled Windows directories are absent (e.g. a Homebrew `llama-server`).
pub(crate) fn find_server_bin(roots: &[PathBuf]) -> Option<PathBuf> {
    roots
        .iter()
        .find_map(|root| {
            first_file([
                root.join("kortex").join("prism-b9596").join(SERVER_BIN),
                root.join("kortex")
                    .join("prism-vulkan-win")
                    .join(SERVER_BIN),
                root.join("kortex")
                    .join("ROCmFPX")
                    .join("build-gfx1200-win")
                    .join("bin")
                    .join(SERVER_BIN),
                root.join("binaries").join("rocmfpx").join(SERVER_BIN),
                root.join("release-bundle")
                    .join("kortex")
                    .join("prism-b9596")
                    .join(SERVER_BIN),
                root.join("release-bundle")
                    .join("binaries")
                    .join("rocmfpx")
                    .join(SERVER_BIN),
                root.join("binaries").join("kortex").join(SERVER_BIN),
                root.join(SERVER_BIN),
            ])
        })
        .or_else(installed_server)
        .or_else(common_server_dirs)
}

/// Standard Unix install locations, checked last for when the app is launched
/// from Finder / the Dock and so does not inherit the shell `PATH` (a Homebrew
/// `/opt/homebrew/bin/llama-server` is still found). On Windows these paths do
/// not exist, so this is a harmless no-op there.
fn common_server_dirs() -> Option<PathBuf> {
    [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/opt/local/bin",
    ]
    .iter()
    .map(|d| PathBuf::from(d).join(SERVER_BIN))
    .find(|p| p.is_file())
}

/// Total system RAM in GiB, best-effort, for sizing the KV cache. Defaults to a
/// conservative 16 so a detection miss never over-allocates.
fn total_ram_gib() -> u64 {
    #[cfg(target_os = "macos")]
    let bytes = std::process::Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    #[cfg(target_os = "linux")]
    let bytes = std::fs::read_to_string("/proc/meminfo").ok().and_then(|s| {
        s.lines()
            .find(|l| l.starts_with("MemTotal"))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|kb| kb.parse::<u64>().ok())
            .map(|kb| kb * 1024)
    });
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let bytes: Option<u64> = None;
    bytes.map(|b| b / (1024 * 1024 * 1024)).unwrap_or(16)
}

pub(crate) fn launch_args(model_file: &Path, is_bonsai: bool) -> Vec<String> {
    // Size the KV cache to available unified memory. A 32K context for a ~6 GB
    // 9B model needs ~5-6 GB of KV cache on top of the weights; on a 16 GB Mac
    // that OOMs the Metal GPU ("Compute error" / empty stream), the more so when
    // another model is also resident. Scale down so one server fits with headroom.
    let ctx = if is_bonsai {
        "16384"
    } else {
        match total_ram_gib() {
            gib if gib >= 48 => "32768",
            gib if gib >= 24 => "16384",
            _ => "8192",
        }
    };
    let mut args: Vec<String> = [
        "-m",
        &model_file.to_string_lossy(),
        "-ngl",
        "99",
        "--port",
        "8001",
        "--host",
        "127.0.0.1",
        "-c",
        ctx,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if is_bonsai {
        args.extend(["-fit", "off"].map(String::from));
    }
    args.extend(["--repeat-penalty", "1.15", "--presence-penalty", "0.2"].map(String::from));
    args
}

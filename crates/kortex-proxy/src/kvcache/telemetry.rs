//! `telemetry.aim` ring buffer — the durable side of the Kortex neural VFS.
//! Inference telemetry (tok/s, prefill, cache hits, bound model identity) is
//! kept in memory and flushed to `~/.kortex/telemetry.aim`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// A telemetry file larger than this is treated as corrupt rather than read into memory.
const MAX_TELEMETRY_FILE_BYTES: u64 = 64 * 1024 * 1024;

fn find_json_end(bytes: &[u8]) -> Option<usize> {
    let mut brace_count = 0;
    let mut in_string = false;
    let mut escaped = false;

    for (i, &b) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        match b {
            b'\\' => escaped = true,
            b'"' => in_string = !in_string,
            b'{' if !in_string => brace_count += 1,
            b'}' if !in_string => {
                brace_count -= 1;
                if brace_count == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

// ─────────────────────────────────────────────────────────────────────────
//  Kortex telemetry .aim VFS hookup
// ─────────────────────────────────────────────────────────────────────────
//
// The `.aim` files are the durable side of the neural VFS: gist tokens live
// there, and now so do the inference telemetry traces (tok/s, prefill ms,
// cache hit rate, model identity) that the IDE just started collecting.
//
// File format: same shape as the gist .aim → a JSON header that describes
// the stream + the raw byte payload. Here the payload is a tightly packed
// ring buffer of `TelemetrySample`s, JSON-encoded as a single array; the
// gist .aim's binary tensor payload is unrelated, so we keep them in
// separate files (`telemetry.aim`, `airi_memory.aim`).

/// One inference completion as recorded by the frontend services. Mirrors
/// `CompletionSample` in `src/kortex/throughput.ts` so the disk format is a
/// trivial 1:1 of what's already in the renderer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySample {
    pub wall_clock_ms: u64,
    #[serde(default)]
    pub prefill_ms: Option<u64>,
    pub output_tokens: u64,
    pub input_tokens: u64,
    pub backend: String,
    pub cache_hit: bool,
    pub tokens_skipped: u64,
    #[serde(default)]
    pub model_id: Option<String>,
    pub ts_unix_ms: u64,
}

/// Header for `telemetry.aim`. Includes a schema version so v1 readers can
/// gracefully degrade when v2 adds fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct TelemetryAimHeader {
    /// "kortex.telemetry/v1"
    schema: String,
    /// Max number of samples we'll keep in the ring buffer on disk. Older
    /// samples get evicted FIFO. Default 4096 ≈ days of normal use at a few
    /// requests per minute.
    capacity: usize,
    /// Lifetime tally — survives ring-buffer eviction so the UI can show
    /// "you've routed 1.4M tokens through Kortex" even after old samples
    /// roll off.
    lifetime_samples: u64,
    lifetime_output_tokens: u64,
    lifetime_input_tokens: u64,
    lifetime_tokens_skipped: u64,
    lifetime_cache_hits: u64,
    /// Tracks the most recent KDKVC model identity stamp, so the user can
    /// confirm "my .aim VFS believes the cache is bound to this model" even
    /// when the proxy isn't running right now.
    #[serde(default)]
    last_model_id: Option<String>,
    #[serde(default)]
    last_quant_signature: Option<String>,
    #[serde(default)]
    last_tokenizer_hash: Option<String>,
}

impl Default for TelemetryAimHeader {
    fn default() -> Self {
        Self {
            schema: "kortex.telemetry/v1".to_string(),
            capacity: 4096,
            lifetime_samples: 0,
            lifetime_output_tokens: 0,
            lifetime_input_tokens: 0,
            lifetime_tokens_skipped: 0,
            lifetime_cache_hits: 0,
            last_model_id: None,
            last_quant_signature: None,
            last_tokenizer_hash: None,
        }
    }
}

/// In-memory mirror of the disk file. We hold it in a global Mutex so the
/// recordCompletion path doesn't have to do disk IO on every token round —
/// instead we flush opportunistically (every N samples, on stop, on shutdown).
struct TelemetryState {
    header: TelemetryAimHeader,
    samples: VecDeque<TelemetrySample>,
    /// Number of samples appended since the last successful disk flush. Used
    /// to decide when to rewrite the file.
    dirty_count: u32,
    /// Absolute path of `telemetry.aim` once it's been resolved.
    path: Option<PathBuf>,
}

impl TelemetryState {
    fn new() -> Self {
        Self {
            header: TelemetryAimHeader::default(),
            samples: VecDeque::with_capacity(4096),
            dirty_count: 0,
            path: None,
        }
    }
}

static TELEMETRY: OnceLock<Mutex<TelemetryState>> = OnceLock::new();

fn telemetry_state() -> &'static Mutex<TelemetryState> {
    TELEMETRY.get_or_init(|| Mutex::new(TelemetryState::new()))
}

/// Resolve the default telemetry.aim path. Lives next to the gist .aim
/// (`<userprofile>/.kortex/telemetry.aim`) so a single directory contains
/// the whole neural VFS state.
fn default_telemetry_aim_path() -> PathBuf {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".kortex").join("telemetry.aim")
}

/// Serialise the header + sample ring into the .aim envelope format used
/// elsewhere (JSON header followed by payload). Payload here is a UTF-8 JSON
/// array of samples — easy to debug, and at 4096 entries × ~150 B/entry
/// (~600 KB) it's well under the file-size limits we care about.
fn write_telemetry_aim(path: &Path, state: &TelemetryState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)?;
        }
    }
    let header_bytes = serde_json::to_vec(&state.header)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let samples_vec: Vec<&TelemetrySample> = state.samples.iter().collect();
    let payload_bytes = serde_json::to_vec(&samples_vec)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

    // Two-step atomic write: write to .tmp, fsync, rename. Same pattern as
    // KDKVC's index files; protects against partial writes if the process
    // crashes mid-flush.
    let tmp = path.with_extension("aim.tmp");
    {
        use std::io::Write;
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&header_bytes)?;
        f.write_all(&payload_bytes)?;
        let _ = f.sync_all();
    }
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path)
}

fn read_telemetry_aim(path: &Path) -> Result<(TelemetryAimHeader, Vec<TelemetrySample>), String> {
    let bytes = core_kit::read_bytes_capped(path, MAX_TELEMETRY_FILE_BYTES).map_err(|e| e.to_string())?;
    let header_end = find_json_end(&bytes)
        .ok_or_else(|| "Invalid .aim format: No JSON header found".to_string())?;
    let header: TelemetryAimHeader = serde_json::from_slice(&bytes[..header_end])
        .map_err(|e| format!("Failed to parse telemetry.aim header: {}", e))?;
    let samples: Vec<TelemetrySample> = if header_end >= bytes.len() {
        Vec::new()
    } else {
        serde_json::from_slice(&bytes[header_end..])
            .map_err(|e| format!("Failed to parse telemetry.aim samples: {}", e))?
    };
    Ok((header, samples))
}

/// Load `telemetry.aim` (or the supplied path) from disk into the in-memory
/// state. Safe to call from frontend boot; missing files yield a clean empty
/// state without erroring.
pub async fn aim_load_telemetry(path: Option<String>) -> Result<Value, String> {
    let path_buf = path
        .map(PathBuf::from)
        .unwrap_or_else(default_telemetry_aim_path);
    let mut guard = telemetry_state().lock().map_err(|e| e.to_string())?;
    guard.path = Some(path_buf.clone());

    if !path_buf.exists() {
        guard.samples.clear();
        guard.header = TelemetryAimHeader::default();
        guard.dirty_count = 0;
        return Ok(serde_json::to_value(&*guard).unwrap_or_else(|_| json!({})));
    }

    let (header, samples) = read_telemetry_aim(&path_buf)?;
    guard.header = header;
    guard.samples = samples.into_iter().collect();
    guard.dirty_count = 0;
    Ok(serde_json::to_value(&*guard).unwrap_or_else(|_| json!({})))
}

/// Append a single sample. Lifetime counters are bumped unconditionally;
/// the ring buffer evicts the oldest entry once it overflows `capacity`.
/// Every 16th append triggers a disk flush so we don't lose more than that
/// many samples on a hard crash.
pub async fn aim_append_telemetry(sample: TelemetrySample) -> Result<Value, String> {
    let mut guard = telemetry_state().lock().map_err(|e| e.to_string())?;
    guard.header.lifetime_samples = guard.header.lifetime_samples.saturating_add(1);
    guard.header.lifetime_output_tokens = guard
        .header
        .lifetime_output_tokens
        .saturating_add(sample.output_tokens);
    guard.header.lifetime_input_tokens = guard
        .header
        .lifetime_input_tokens
        .saturating_add(sample.input_tokens);
    guard.header.lifetime_tokens_skipped = guard
        .header
        .lifetime_tokens_skipped
        .saturating_add(sample.tokens_skipped);
    if sample.cache_hit {
        guard.header.lifetime_cache_hits = guard.header.lifetime_cache_hits.saturating_add(1);
    }

    let cap = guard.header.capacity.max(1);
    guard.samples.push_back(sample);
    while guard.samples.len() > cap {
        guard.samples.pop_front();
    }
    guard.dirty_count = guard.dirty_count.saturating_add(1);

    if guard.dirty_count >= 16 {
        let path = guard
            .path
            .clone()
            .unwrap_or_else(default_telemetry_aim_path);
        // Best-effort flush; failures must not break the inference path
        // that called us. The next flush attempt will catch up.
        let _ = write_telemetry_aim(&path, &guard);
        guard.dirty_count = 0;
        guard.path = Some(path);
    }
    Ok(serde_json::to_value(&*guard).unwrap_or_else(|_| json!({})))
}

/// Update the cached "this is the model the KDKVC proxy is currently bound
/// to" stamp. Called by `start_with` so even when the proxy is
/// down, the IDE can read the .aim VFS and know what was last loaded.
pub async fn aim_set_bound_model(
    model_id: String,
    quant_signature: Option<String>,
    tokenizer_hash: Option<String>,
) -> Result<(), String> {
    let mut guard = telemetry_state().lock().map_err(|e| e.to_string())?;
    guard.header.last_model_id = if model_id.is_empty() {
        None
    } else {
        Some(model_id)
    };
    guard.header.last_quant_signature = quant_signature;
    guard.header.last_tokenizer_hash = tokenizer_hash;
    guard.dirty_count = guard.dirty_count.saturating_add(1);
    let path = guard
        .path
        .clone()
        .unwrap_or_else(default_telemetry_aim_path);
    let _ = write_telemetry_aim(&path, &guard);
    guard.dirty_count = 0;
    guard.path = Some(path);
    Ok(())
}

/// Read-only snapshot of the live state. Frontend uses this to render the
/// "Neural VFS state" panel in `KortexInferencePanel.tsx`.
pub async fn aim_telemetry_snapshot() -> Result<Value, String> {
    let guard = telemetry_state().lock().map_err(|e| e.to_string())?;
    Ok(serde_json::to_value(&*guard).unwrap_or_else(|_| json!({})))
}

/// Force a flush. Wired into `stop` and the IDE shutdown hook
/// so we never lose unflushed samples on a clean exit.
pub async fn aim_flush_telemetry() -> Result<(), String> {
    let guard = telemetry_state().lock().map_err(|e| e.to_string())?;
    let path = guard
        .path
        .clone()
        .unwrap_or_else(default_telemetry_aim_path);
    write_telemetry_aim(&path, &guard).map_err(|e| e.to_string())?;
    Ok(())
}

/// Wipe the ring buffer but keep lifetime counters. Useful when the user
/// wants to start a fresh measurement window without forgetting their
/// historical totals.
pub async fn aim_clear_telemetry_samples() -> Result<(), String> {
    let mut guard = telemetry_state().lock().map_err(|e| e.to_string())?;
    guard.samples.clear();
    guard.dirty_count = guard.dirty_count.saturating_add(1);
    let path = guard
        .path
        .clone()
        .unwrap_or_else(default_telemetry_aim_path);
    let _ = write_telemetry_aim(&path, &guard);
    guard.dirty_count = 0;
    guard.path = Some(path);
    Ok(())
}

// Manual Serialize impl so the snapshot includes both header fields and the
// current ring buffer in a single object the frontend can consume directly.
impl Serialize for TelemetryState {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut s = serializer.serialize_struct("TelemetryState", 11)?;
        s.serialize_field("schema", &self.header.schema)?;
        s.serialize_field("capacity", &self.header.capacity)?;
        s.serialize_field("lifetime_samples", &self.header.lifetime_samples)?;
        s.serialize_field(
            "lifetime_output_tokens",
            &self.header.lifetime_output_tokens,
        )?;
        s.serialize_field("lifetime_input_tokens", &self.header.lifetime_input_tokens)?;
        s.serialize_field(
            "lifetime_tokens_skipped",
            &self.header.lifetime_tokens_skipped,
        )?;
        s.serialize_field("lifetime_cache_hits", &self.header.lifetime_cache_hits)?;
        s.serialize_field("last_model_id", &self.header.last_model_id)?;
        s.serialize_field("last_quant_signature", &self.header.last_quant_signature)?;
        s.serialize_field("last_tokenizer_hash", &self.header.last_tokenizer_hash)?;
        let samples_vec: Vec<&TelemetrySample> = self.samples.iter().collect();
        s.serialize_field("samples", &samples_vec)?;
        s.end()
    }
}

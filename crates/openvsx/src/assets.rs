//! Files contributed by installed extensions.

use crate::{Error, Result};
use schema_engine::json_parser::{parse, Options};
use serde_json::Value;
use std::path::{Path, PathBuf};

const MAX_ASSET_BYTES: u64 = 512 * 1024;

pub(crate) fn asset_path(root: &Path, base: &Path, relative: &Path) -> Result<PathBuf> {
    if relative.is_absolute() {
        return Err(Error::Unsafe(format!(
            "absolute extension asset {}",
            relative.display()
        )));
    }
    let file = base.join(relative).canonicalize()?;
    if !file.starts_with(root) || !file.is_file() {
        return Err(Error::Unsafe(format!(
            "asset outside extension: {}",
            relative.display()
        )));
    }
    Ok(file)
}

pub(crate) fn load_json(path: &Path) -> Result<Value> {
    let text = core_kit::read_text_capped(path, MAX_ASSET_BYTES)?;
    let parsed = parse(text.trim_start_matches('\u{feff}'), Options::JSONC);
    if let Some(error) = parsed.errors.first() {
        return Err(Error::Json(format!(
            "{}: {}",
            path.display(),
            error.message
        )));
    }
    parsed
        .root
        .map(|node| node.to_value())
        .ok_or_else(|| Error::Json("missing asset data".into()))
}

use crate::panels::hidden_cmd::hidden_cmd;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

static MOBILE_TOOL_CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, bool>> {
    MOBILE_TOOL_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Whether `name` resolves on PATH; probed once per tool and remembered.
pub fn cached_tool_on_path(name: &str) -> bool {
    if let Some(&found) = cache()
        .lock()
        .ok()
        .and_then(|m| m.get(name).copied())
        .as_ref()
    {
        return found;
    }
    let finder = if cfg!(windows) { "where" } else { "which" };
    let found = hidden_cmd(finder)
        .arg(name)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if let Ok(mut map) = cache().lock() {
        map.insert(name.to_string(), found);
    }
    found
}

pub fn clear_mobile_tool_cache() {
    if let Ok(mut map) = cache().lock() {
        map.clear();
    }
}

pub(super) static MOBILE_TOOL_CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, bool>>> =
    std::sync::OnceLock::new();

pub fn cached_tool_on_path(name: &str) -> bool {
    let cache = MOBILE_TOOL_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(&found) = map.get(name) {
            return found;
        }
    }
    let found = {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            std::process::Command::new("where")
                .arg(name)
                .creation_flags(0x08000000)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        }
        #[cfg(not(windows))]
        {
            std::process::Command::new("which")
                .arg(name)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        }
    };
    if let Ok(mut map) = cache.lock() {
        map.insert(name.to_string(), found);
    }
    found
}

pub fn clear_mobile_tool_cache() {
    let cache = MOBILE_TOOL_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(mut map) = cache.lock() {
        map.clear();
    }
}


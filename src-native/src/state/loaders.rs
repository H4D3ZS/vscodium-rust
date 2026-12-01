use super::*;

pub(crate) fn resolve_workspace_root(explicit: Option<PathBuf>) -> (Option<PathBuf>, bool) {
    if let Some(path) = explicit {
        if path.is_dir() {
            return (Some(path), true);
        } else if path.is_file() {
            return (path.parent().map(|p| p.to_path_buf()), true);
        }
    }
    // Check if we are running in active repository development mode
    if let Ok(current) = std::env::current_dir() {
        if current.join("src-native").exists()
            && (current.join("crates").join("engine").exists() || current.join("package.json").exists())
        {
            return (Some(current), true);
        }
    }
    // In installed release mode or when launched without CLI folder arguments, do not mount install directory
    (None, false)
}

pub fn load_canvases(root: &Path) -> Vec<CanvasSpec> {
    let dir = root.join(".agent").join("canvases");
    let mut fresh: Vec<CanvasSpec> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("json"))
                .unwrap_or(false)
            {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    if let Ok(raw) = serde_json::from_str::<serde_json::Value>(&content) {
                        if let Some(spec) = normalize_canvas_spec(&raw) {
                            fresh.push(spec);
                        }
                    }
                }
            }
        }
    }
    fresh.sort_by(|a, b| a.title.cmp(&b.title));
    fresh
}

pub fn load_global_rules(root: &Path, has_workspace: bool) -> String {
    if !has_workspace {
        return String::new();
    }
    let mut parts: Vec<String> = Vec::new();
    if let Ok(c) = std::fs::read_to_string(root.join(".cursorrules")) {
        if !c.trim().is_empty() {
            parts.push(c);
        }
    }
    for dir in [
        root.join(".agents").join("rules"),
        root.join(".agent").join("rules"),
        root.join(".cursor").join("rules"),
    ] {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            let mut files: Vec<std::path::PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file())
                .collect();
            files.sort();
            for p in files {
                if let Ok(c) = std::fs::read_to_string(&p) {
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("rules");
                    parts.push(format!("# {}\n{}", name, c));
                }
            }
        }
    }
    parts.join("\n\n")
}

/// Decode an image file into a GPU-ready frame.
///
/// `RenderImage` wants BGRA while every decoder hands back RGBA, hence the
/// channel swap — the same one `ui::icons::get_app_icon` does.
pub(crate) fn decode_image_file(
    path: &Path,
) -> Result<(std::sync::Arc<gpui_kit::gpui::RenderImage>, u32, u32), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let decoded = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let mut rgba = decoded.into_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let img = std::sync::Arc::new(gpui_kit::gpui::RenderImage::new(
        smallvec::SmallVec::from_elem(image::Frame::new(rgba), 1),
    ));
    Ok((img, w, h))
}

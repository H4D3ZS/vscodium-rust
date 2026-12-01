//! `save_knowledge_brief`: model-written notes under `.kortex/knowledge_briefs`.
//! They are re-injected in later sessions, so the path is confined to that
//! directory and the injection side fences them as untrusted.
use super::registry::AiTools;
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Lowercase `[a-z0-9_-]` slug of a brief topic; never empty, never a path.
pub(crate) fn brief_slug(topic: &str) -> String {
    let mut slug: String = topic
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    slug.truncate(80);
    let slug = slug.trim_matches('_').to_string();
    if slug.is_empty() {
        "untitled".to_string()
    } else {
        slug
    }
}

/// File for `topic` inside `briefs_dir`, which must exist. Defence in depth on
/// top of the slug: the canonical parent has to be the briefs dir itself and
/// the target must not be a symlink.
pub(crate) fn brief_path(briefs_dir: &Path, topic: &str) -> Result<PathBuf> {
    let path = briefs_dir.join(format!("{}.md", brief_slug(topic)));
    let canon_dir = briefs_dir
        .canonicalize()
        .map_err(|e| anyhow!("Resolve dir: {e}"))?;
    let parent_ok =
        path.parent().and_then(|p| p.canonicalize().ok()).as_deref() == Some(canon_dir.as_path());
    let is_symlink = path
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink());
    if !parent_ok || is_symlink {
        return Err(anyhow!("Brief path escapes the knowledge_briefs directory"));
    }
    Ok(path)
}

impl AiTools {
    pub(crate) async fn handle_save_knowledge_brief(&self, args: Value) -> Result<Value> {
        let topic = args
            .get("topic")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing topic"))?;
        let content = args
            .get("content")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing content"))?;
        let root = self.root_path.lock().await.clone();
        let briefs_dir = root.join(".kortex").join("knowledge_briefs");
        std::fs::create_dir_all(&briefs_dir).map_err(|e| anyhow!("Create dir: {e}"))?;
        let path = brief_path(&briefs_dir, topic)?;
        std::fs::write(
            &path,
            format!("# {}\n\n{}", topic.replace(['\n', '\r'], " "), content),
        )
        .map_err(|e| anyhow!("Write: {e}"))?;
        Ok(json!({ "status": "success", "topic": topic, "path": path.to_string_lossy() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traversal_topics_are_confined_to_the_briefs_dir() {
        let dir = tempfile::tempdir().unwrap();
        let briefs = dir.path().join(".kortex").join("knowledge_briefs");
        std::fs::create_dir_all(&briefs).unwrap();
        for topic in [
            "../../x",
            "..\\..\\x",
            "/etc/passwd",
            "a/../../b",
            "../.claude/skills/evil",
        ] {
            let path = brief_path(&briefs, topic).unwrap();
            assert_eq!(path.parent().unwrap(), briefs, "{topic} escaped: {path:?}");
            std::fs::write(&path, "c").unwrap();
        }
        assert!(!dir.path().join("x.md").exists());
        assert!(!dir.path().parent().unwrap().join("x.md").exists());
    }

    #[test]
    fn a_symlinked_brief_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let briefs = dir.path().join("b");
        std::fs::create_dir_all(&briefs).unwrap();
        let target = dir.path().join("secret.md");
        std::fs::write(&target, "s").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&target, briefs.join("topic.md")).unwrap();
            assert!(brief_path(&briefs, "topic").is_err());
        }
    }

    #[test]
    fn slugs_are_plain_file_names() {
        assert_eq!(brief_slug("My Topic"), "my_topic");
        assert_eq!(brief_slug("../../x"), "x");
        assert_eq!(brief_slug("///"), "untitled");
    }

    #[test]
    fn save_knowledge_brief_is_not_safe() {
        use crate::domain::ai::tool_invoker::{classify_tool, ToolLevel};
        assert!(matches!(
            classify_tool("save_knowledge_brief"),
            ToolLevel::Caution
        ));
    }
}

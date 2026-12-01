//! Agent-facing text search: `ripgrep_search` minus credential files.
//!
//! A match in `.env`, a key file or `~/.ssh` would put the secret in the
//! model's context without the read approval, so the agent's search tools
//! (`grep`, `search_files`) go through [`search`] instead of calling
//! `ripgrep_search` directly.

use super::ripgrep_search::{ripgrep_search, RipgrepQuery, SearchResult};
use crate::domain::exfil::secret_paths::is_secret_path;
use std::path::Path;

/// Drop hits whose path (alone, or under the search root) is a credential file.
pub fn drop_secret_hits(root: &Path, hits: &mut Vec<SearchResult>) {
    hits.retain(|h| {
        let p = Path::new(&h.path);
        !is_secret_path(p) && !is_secret_path(&root.join(p))
    });
}

pub fn search(q: RipgrepQuery<'_>) -> Result<Vec<SearchResult>, String> {
    let root = q.root.to_path_buf();
    let mut hits = ripgrep_search(q)?;
    drop_secret_hits(&root, &mut hits);
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(p: &str) -> SearchResult {
        SearchResult {
            path: p.into(),
            line: 1,
            content: "x".into(),
        }
    }

    #[test]
    fn credential_hits_are_dropped_including_under_a_secret_root() {
        let mut hits = vec![
            hit("src/a.rs"),
            hit(".env"),
            hit("keys/server.pem"),
            hit("config"),
        ];
        drop_secret_hits(Path::new("/home/u/.ssh"), &mut hits);
        assert!(hits.is_empty(), "{hits:?}");
        let mut hits = vec![hit("src/a.rs"), hit(".env.local"), hit("id_rsa")];
        drop_secret_hits(Path::new("/proj"), &mut hits);
        assert_eq!(hits.len(), 1);
    }
}

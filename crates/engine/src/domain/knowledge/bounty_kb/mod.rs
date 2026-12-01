//! Offline bug-bounty knowledge base: methodologies, cheat sheets and payload
//! write-ups fetched by `cargo xtask setup --only bounty-kb` (opt-in sources:
//! `bounty-kb-optin`) and searched locally. See `docs/third-party.md`.
//!
//! It only ever reads local files. Payloads are text: nothing here runs them or
//! contacts a target, and anything that would is still gated by
//! `domain/security/scope`.

pub mod chunk;
pub mod manifest;
pub mod render;
mod store;

#[cfg(test)]
mod tests;

use manifest::{Installed, Source};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

pub const MAX_RESULTS: usize = 10;
/// Bump when chunking or the schema changes, so old indexes are rebuilt.
const INDEX_VERSION: u32 = 1;
const MAX_TERMS: usize = 12;
const MAX_TERM_BYTES: usize = 64;
const PER_FILE: usize = 2;
/// Candidate rows per requested result, so one long file cannot fill the list.
const OVERFETCH: usize = 6;

#[derive(Debug, Clone)]
pub struct Hit {
    pub id: i64,
    pub source: Source,
    pub path: String,
    pub line: usize,
    pub heading: String,
    pub body: String,
}

#[derive(Debug, Default)]
pub struct Found {
    pub hits: Vec<Hit>,
    pub terms: Vec<String>,
    /// No section had every term, so these match any of them.
    pub partial: bool,
    /// Sources that are on disk but were refused, with the reason.
    pub unavailable: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct KnowledgeBase {
    kb_dir: PathBuf,
    db: PathBuf,
    sources: Vec<Source>,
}

/// Lowercased search words; punctuation never reaches the FTS query syntax.
pub fn query_terms(query: &str) -> Vec<String> {
    let words: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| core_kit::clip(&w.to_lowercase(), MAX_TERM_BYTES).to_string())
        .collect();
    let mut terms: Vec<String> = Vec::new();
    let long_only = words.iter().any(|w| w.chars().count() > 1);
    for word in words {
        if (!long_only || word.chars().count() > 1) && !terms.contains(&word) {
            terms.push(word);
        }
    }
    terms.truncate(MAX_TERMS);
    terms
}

fn match_expr(terms: &[String], operator: &str) -> String {
    let quoted: Vec<String> = terms.iter().map(|t| format!("\"{t}\"")).collect();
    quoted.join(operator)
}

/// Changes whenever setup adds, removes, re-records or re-checks out a source.
fn fingerprint(installed: &[Installed], problems: &[String]) -> String {
    let mut parts = vec![format!("v{INDEX_VERSION}")];
    for i in installed {
        let checked_out = std::fs::metadata(i.dir.join(".git/index"))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        parts.push(format!(
            "{}:{}:{}:{checked_out}",
            i.source.name, i.source.commit, i.sha256
        ));
    }
    parts.extend_from_slice(problems);
    parts.join("|")
}

impl KnowledgeBase {
    pub fn new(kb_dir: PathBuf, db: PathBuf, sources: Vec<Source>) -> Self {
        Self {
            kb_dir,
            db,
            sources,
        }
    }

    /// The knowledge base of this install: `<repo>/third_party/bounty-kb`,
    /// indexed under the app's state directory.
    pub fn open_default() -> Option<Self> {
        let kb_dir = crate::domain::tools::tool_paths::third_party_dir()?.join("bounty-kb");
        let db = crate::ide_shell::hades_home()
            .join("bounty-kb")
            .join("index.db");
        Some(Self::new(kb_dir, db, manifest::embedded_sources()))
    }

    pub fn db_path(&self) -> &Path {
        &self.db
    }

    /// An up-to-date index and the refused sources, or `None` when nothing has
    /// been fetched.
    fn connect(&self) -> Result<Option<(Connection, Vec<String>)>, String> {
        static BUILD: Mutex<()> = Mutex::new(());
        let (installed, problems) = manifest::installed(&self.kb_dir, &self.sources);
        if installed.is_empty() && problems.is_empty() {
            return Ok(None);
        }
        let want = fingerprint(&installed, &problems);
        let _one_builder = BUILD.lock().unwrap_or_else(|p| p.into_inner());
        let current = store::open(&self.db)
            .ok()
            .is_some_and(|c| store::meta(&c, "fingerprint").as_deref() == Some(want.as_str()));
        if !current {
            store::build(&self.db, &installed, &want, &problems)?;
        }
        let conn = store::open(&self.db).map_err(|e| e.to_string())?;
        let refused = store::meta(&conn, "problems").unwrap_or_default();
        Ok(Some((conn, refused.lines().map(str::to_string).collect())))
    }

    fn hit(&self, row: store::Row) -> Option<Hit> {
        let source = self.sources.iter().find(|s| s.name == row.source)?.clone();
        Some(Hit {
            id: row.id,
            source,
            path: row.path,
            line: row.line,
            heading: row.heading,
            body: row.body,
        })
    }

    /// Names a `source` filter may use.
    pub fn source_names(&self) -> Vec<&str> {
        self.sources.iter().map(|s| s.name.as_str()).collect()
    }

    /// Ranked sections for `query`. `Ok(None)` means nothing is installed.
    pub fn search(
        &self,
        query: &str,
        source: Option<&str>,
        limit: usize,
    ) -> Result<Option<Found>, String> {
        let terms = query_terms(query);
        if terms.is_empty() {
            return Err("the query has no searchable words".into());
        }
        let Some((conn, unavailable)) = self.connect()? else {
            return Ok(None);
        };
        let limit = limit.clamp(1, MAX_RESULTS);
        let max_rows = limit * OVERFETCH;
        let mut rows = store::search(&conn, &match_expr(&terms, " "), source, max_rows)?;
        let partial = rows.is_empty() && terms.len() > 1;
        if partial {
            rows = store::search(&conn, &match_expr(&terms, " OR "), source, max_rows)?;
        }
        let mut hits: Vec<Hit> = Vec::new();
        for hit in rows.into_iter().filter_map(|r| self.hit(r)) {
            let same_file = |h: &&Hit| h.path == hit.path && h.source.name == hit.source.name;
            if hits.iter().filter(same_file).count() < PER_FILE {
                hits.push(hit);
            }
            if hits.len() == limit {
                break;
            }
        }
        Ok(Some(Found {
            hits,
            terms,
            partial,
            unavailable,
        }))
    }

    /// One whole section by the id a search returned. `Ok(None)`: not installed.
    pub fn read(&self, id: i64) -> Result<Option<Option<Hit>>, String> {
        let Some((conn, _)) = self.connect()? else {
            return Ok(None);
        };
        Ok(Some(store::get(&conn, id)?.and_then(|r| self.hit(r))))
    }
}

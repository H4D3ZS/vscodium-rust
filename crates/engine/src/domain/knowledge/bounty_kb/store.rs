//! The on-disk SQLite FTS5 index. Corpora stay on disk: building holds one
//! file at a time and a query returns a small, fixed number of sections.

use super::chunk::chunk_markdown;
use super::manifest::{verified_files, Installed, MAX_FILE_BYTES};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use std::path::Path;

const SCHEMA: &str = "
    CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
    CREATE VIRTUAL TABLE chunks USING fts5(
        heading, path, body, source UNINDEXED, line UNINDEXED,
        tokenize = 'porter unicode61');";
const COLUMNS: &str = "rowid, source, path, line, heading, body";
/// bm25 column weights: a heading hit beats a path hit beats a body hit.
const RANK: &str = "bm25(chunks, 8.0, 3.0, 1.0)";

#[derive(Debug, Clone)]
pub(super) struct Row {
    pub id: i64,
    pub source: String,
    pub path: String,
    pub line: usize,
    pub heading: String,
    pub body: String,
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        source: r.get(1)?,
        path: r.get(2)?,
        line: r.get::<_, i64>(3)?.max(0) as usize,
        heading: r.get(4)?,
        body: r.get(5)?,
    })
}

pub(super) fn open(db: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

pub(super) fn meta(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .ok()
}

fn index_source(conn: &Connection, installed: &Installed) -> Result<(), String> {
    let files = verified_files(installed)?;
    let mut insert = conn
        .prepare(
            "INSERT INTO chunks(heading, path, body, source, line) VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .map_err(|e| e.to_string())?;
    for file in files {
        let bytes =
            core_kit::read_bytes_capped(&file, MAX_FILE_BYTES).map_err(|e| e.to_string())?;
        let rel = file.strip_prefix(&installed.dir).unwrap_or(&file);
        let rel = rel.to_string_lossy().replace('\\', "/");
        for chunk in chunk_markdown(&String::from_utf8_lossy(&bytes)) {
            insert
                .execute(params![
                    chunk.heading,
                    rel,
                    chunk.body,
                    installed.source.name,
                    chunk.line as i64
                ])
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn fill(
    db: &Path,
    sources: &[Installed],
    meta: &[(&str, &str)],
    problems: &[String],
) -> Result<(), String> {
    let err = |e: rusqlite::Error| e.to_string();
    let mut conn = Connection::open(db).map_err(err)?;
    conn.execute_batch(SCHEMA).map_err(err)?;
    let tx = conn.transaction().map_err(err)?;
    let mut problems = problems.to_vec();
    for installed in sources {
        // A source that fails verification or reading contributes nothing.
        tx.execute_batch("SAVEPOINT source").map_err(err)?;
        if let Err(e) = index_source(&tx, installed) {
            tx.execute_batch("ROLLBACK TO source").map_err(err)?;
            problems.push(e);
        }
        tx.execute_batch("RELEASE source").map_err(err)?;
    }
    let problems = problems.join("\n");
    for (key, value) in meta
        .iter()
        .copied()
        .chain([("problems", problems.as_str())])
    {
        tx.execute("INSERT INTO meta(key, value) VALUES (?1, ?2)", [key, value])
            .map_err(err)?;
    }
    tx.commit().map_err(err)
}

/// Build a fresh index beside `db`, then rename it into place.
pub(super) fn build(
    db: &Path,
    sources: &[Installed],
    fingerprint: &str,
    problems: &[String],
) -> Result<(), String> {
    let parent = db.parent().ok_or("index path has no parent")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let tmp = db.with_extension(format!("tmp-{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let result = fill(&tmp, sources, &[("fingerprint", fingerprint)], problems)
        .and_then(|()| std::fs::rename(&tmp, db).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

pub(super) fn search(
    conn: &Connection,
    expr: &str,
    source: Option<&str>,
    max: usize,
) -> Result<Vec<Row>, String> {
    let sql = format!(
        "SELECT {COLUMNS} FROM chunks WHERE chunks MATCH ?1 AND (?2 IS NULL OR source = ?2) \
         ORDER BY {RANK}, rowid LIMIT ?3"
    );
    let mut statement = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = statement
        .query_map(params![expr, source, max as i64], row)
        .and_then(Iterator::collect)
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub(super) fn get(conn: &Connection, id: i64) -> Result<Option<Row>, String> {
    let sql = format!("SELECT {COLUMNS} FROM chunks WHERE rowid = ?1");
    conn.query_row(&sql, [id], row)
        .optional()
        .map_err(|e| e.to_string())
}

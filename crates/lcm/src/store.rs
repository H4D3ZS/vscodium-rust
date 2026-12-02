use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension, Row};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::schema::SCHEMA;
use crate::types::{estimate_tokens, Hit, Status, StoredMessage};

/// Scheme prefix of references returned by [`Store::externalize`].
pub const REF_PREFIX: &str = "lcm://";

const MSG_COLS: &str =
    "id, role, content, tool_name, tool_args, tool_output, token_est, created_at";

/// SQLite-backed lossless message store. Cheap to share behind an `Arc`.
pub struct Store {
    conn: Mutex<Connection>,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn row_to_message(r: &Row<'_>) -> rusqlite::Result<StoredMessage> {
    Ok(StoredMessage {
        id: r.get(0)?,
        role: r.get(1)?,
        content: r.get(2)?,
        tool_name: r.get(3)?,
        tool_args: r.get(4)?,
        tool_output: r.get(5)?,
        token_est: r.get::<_, i64>(6)?.max(0) as usize,
        created_at: r.get(7)?,
    })
}

/// Turn free text into a safe FTS5 query: each whitespace token is quoted
/// (so `-`, `:`, `"` etc. are literals) and the tokens are ANDed.
fn fts_query(q: &str) -> String {
    q.split_whitespace()
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

fn content_hash(content: &str) -> String {
    let digest = Sha256::digest(content.as_bytes());
    digest[..16].iter().map(|b| format!("{b:02x}")).collect()
}

impl Store {
    /// Open (creating if needed) the database at `path`, including parent dirs.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        Self::init(Connection::open(path)?)
    }

    /// Ephemeral in-memory store (tests, scratch sessions).
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        // `journal_mode` returns a row, so it must go through query_row.
        let _: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        conn.execute_batch("PRAGMA synchronous = NORMAL;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| Error::Poisoned)
    }

    /// Store a message verbatim; returns its row id. A zero `token_est` /
    /// `created_at` is filled in (estimate / current time).
    pub fn append(&self, msg: StoredMessage) -> Result<i64> {
        let tokens = if msg.token_est == 0 { msg.estimate() } else { msg.token_est };
        let created = if msg.created_at == 0 { now() } else { msg.created_at };
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO messages(role, content, tool_name, tool_args, tool_output, \
             token_est, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                msg.role, msg.content, msg.tool_name, msg.tool_args, msg.tool_output,
                tokens as i64, created
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Full-text search over content and tool fields, best match first.
    /// The query is treated as literal terms (all must match), not FTS syntax.
    pub fn grep(&self, query: &str, limit: usize) -> Result<Vec<Hit>> {
        let fts = fts_query(query);
        if fts.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT m.id, m.role, snippet(messages_fts, -1, '[', ']', '…', 24), m.created_at \
             FROM messages_fts JOIN messages m ON m.id = messages_fts.rowid \
             WHERE messages_fts MATCH ?1 ORDER BY rank LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![fts, limit as i64], |r| {
            Ok(Hit { id: r.get(0)?, role: r.get(1)?, snippet: r.get(2)?, created_at: r.get(3)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Exact message by id.
    pub fn recall(&self, id: i64) -> Result<Option<StoredMessage>> {
        let conn = self.lock()?;
        let sql = format!("SELECT {MSG_COLS} FROM messages WHERE id = ?1");
        Ok(conn.query_row(&sql, [id], row_to_message).optional()?)
    }

    /// Messages with `from <= id <= to`, oldest first.
    pub fn recall_range(&self, from: i64, to: i64) -> Result<Vec<StoredMessage>> {
        let conn = self.lock()?;
        let sql = format!(
            "SELECT {MSG_COLS} FROM messages WHERE id BETWEEN ?1 AND ?2 ORDER BY id ASC"
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([from, to], row_to_message)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Store an oversized blob (e.g. tool output) outside the message log and
    /// return a short stable reference `lcm://<hash>`. Idempotent per content.
    pub fn externalize(&self, content: &str) -> Result<String> {
        let hash = content_hash(content);
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR IGNORE INTO blobs(hash, content, token_est, created_at) \
             VALUES (?1, ?2, ?3, ?4)",
            params![hash, content, estimate_tokens(content) as i64, now()],
        )?;
        Ok(format!("{REF_PREFIX}{hash}"))
    }

    /// Rehydrate a reference from [`Store::externalize`]. `Ok(None)` if unknown;
    /// `Err(InvalidReference)` if it is not an `lcm://` reference at all.
    pub fn expand(&self, reference: &str) -> Result<Option<String>> {
        let hash = reference
            .trim()
            .strip_prefix(REF_PREFIX)
            .filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| Error::InvalidReference(reference.to_string()))?;
        let conn = self.lock()?;
        Ok(conn
            .query_row("SELECT content FROM blobs WHERE hash = ?1", [hash], |r| r.get(0))
            .optional()?)
    }

    /// Message count, summed token estimate, and on-disk db size.
    pub fn status(&self) -> Result<Status> {
        let conn = self.lock()?;
        let (count, tokens): (i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(token_est), 0) FROM messages",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let pages: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let page_size: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
        Ok(Status {
            message_count: count as u64,
            total_tokens: tokens as u64,
            db_bytes: (pages * page_size) as u64,
        })
    }

    /// Most recent messages whose cumulative `token_est` fits `token_budget`,
    /// newest first. Stops at the first message that would overflow, so the
    /// result is always a contiguous recent suffix of history.
    pub fn bounded_context(&self, token_budget: usize) -> Result<Vec<StoredMessage>> {
        let conn = self.lock()?;
        let sql = format!("SELECT {MSG_COLS} FROM messages ORDER BY id DESC");
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query_map([], row_to_message)?;
        let (mut used, mut out) = (0usize, Vec::new());
        while let Some(msg) = rows.next().transpose()? {
            used = used.saturating_add(msg.token_est);
            if used > token_budget {
                break;
            }
            out.push(msg);
        }
        Ok(out)
    }
}

/// DDL for the store. FTS5 is an external-content index over `messages`,
/// kept in sync by triggers.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS messages(
    id          INTEGER PRIMARY KEY,
    role        TEXT NOT NULL,
    content     TEXT NOT NULL,
    tool_name   TEXT NULL,
    tool_args   TEXT NULL,
    tool_output TEXT NULL,
    token_est   INTEGER NOT NULL,
    created_at  INTEGER NOT NULL
);

CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
    content, tool_name, tool_args, tool_output,
    content='messages', content_rowid='id'
);

CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
    INSERT INTO messages_fts(rowid, content, tool_name, tool_args, tool_output)
    VALUES (new.id, new.content, new.tool_name, new.tool_args, new.tool_output);
END;

CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, content, tool_name, tool_args, tool_output)
    VALUES ('delete', old.id, old.content, old.tool_name, old.tool_args, old.tool_output);
END;

CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE ON messages BEGIN
    INSERT INTO messages_fts(messages_fts, rowid, content, tool_name, tool_args, tool_output)
    VALUES ('delete', old.id, old.content, old.tool_name, old.tool_args, old.tool_output);
    INSERT INTO messages_fts(rowid, content, tool_name, tool_args, tool_output)
    VALUES (new.id, new.content, new.tool_name, new.tool_args, new.tool_output);
END;

CREATE TABLE IF NOT EXISTS blobs(
    hash       TEXT PRIMARY KEY,
    content    TEXT NOT NULL,
    token_est  INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
";

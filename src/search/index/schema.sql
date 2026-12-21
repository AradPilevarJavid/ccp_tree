CREATE TABLE repository (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    id TEXT NOT NULL UNIQUE,
    root BLOB NOT NULL UNIQUE,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    indexed_at TEXT,
    settings TEXT
) STRICT;

CREATE TABLE files (
    id INTEGER PRIMARY KEY,
    repository_id TEXT NOT NULL REFERENCES repository(id),
    path BLOB NOT NULL,
    display_path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    content_hash BLOB NOT NULL CHECK (length(content_hash) = 32),
    extension TEXT NOT NULL,
    language TEXT,
    parse_status TEXT NOT NULL CHECK (parse_status IN ('parsed', 'recovered', 'unsupported')),
    UNIQUE (repository_id, path)
) STRICT;

CREATE TABLE diagnostics (
    file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('unexpected', 'missing')),
    start_byte INTEGER NOT NULL,
    end_byte INTEGER NOT NULL,
    line INTEGER NOT NULL,
    node_kind TEXT NOT NULL,
    PRIMARY KEY (file_id, ordinal)
) STRICT;

CREATE TABLE chunks (
    rowid INTEGER PRIMARY KEY,
    id BLOB NOT NULL UNIQUE CHECK (length(id) = 32),
    file_id INTEGER NOT NULL REFERENCES files(id) ON DELETE CASCADE,
    display_path TEXT NOT NULL,
    language TEXT,
    symbol_kind TEXT NOT NULL,
    symbol_name TEXT,
    qualified_name TEXT,
    parent_symbol TEXT,
    is_async INTEGER NOT NULL CHECK (is_async IN (0, 1)),
    start_line INTEGER NOT NULL,
    end_line INTEGER NOT NULL,
    start_byte INTEGER NOT NULL,
    end_byte INTEGER NOT NULL,
    content TEXT NOT NULL,
    content_hash BLOB NOT NULL CHECK (length(content_hash) = 32),
    documentation_ranges TEXT NOT NULL,
    documentation TEXT NOT NULL
) STRICT;

CREATE INDEX chunks_by_file ON chunks(file_id);

CREATE VIRTUAL TABLE chunk_fts USING fts5(
    content, symbol_name, qualified_name, display_path, documentation,
    content = 'chunks', content_rowid = 'rowid', tokenize = 'unicode61'
);

CREATE TRIGGER chunks_insert AFTER INSERT ON chunks BEGIN
    INSERT INTO chunk_fts(rowid, content, symbol_name, qualified_name, display_path, documentation)
        VALUES (new.rowid, new.content, new.symbol_name, new.qualified_name, new.display_path, new.documentation);
END;

CREATE TRIGGER chunks_delete AFTER DELETE ON chunks BEGIN
    INSERT INTO chunk_fts(chunk_fts, rowid, content, symbol_name, qualified_name, display_path, documentation)
        VALUES ('delete', old.rowid, old.content, old.symbol_name, old.qualified_name, old.display_path, old.documentation);
END;

CREATE TRIGGER chunks_update AFTER UPDATE ON chunks BEGIN
    INSERT INTO chunk_fts(chunk_fts, rowid, content, symbol_name, qualified_name, display_path, documentation)
        VALUES ('delete', old.rowid, old.content, old.symbol_name, old.qualified_name, old.display_path, old.documentation);
    INSERT INTO chunk_fts(rowid, content, symbol_name, qualified_name, display_path, documentation)
        VALUES (new.rowid, new.content, new.symbol_name, new.qualified_name, new.display_path, new.documentation);
END;

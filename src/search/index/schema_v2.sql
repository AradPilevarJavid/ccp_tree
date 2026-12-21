CREATE TABLE embedding_model (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    model TEXT NOT NULL,
    revision TEXT NOT NULL,
    dimensions INTEGER NOT NULL CHECK (dimensions BETWEEN 1 AND 65536),
    input_version INTEGER NOT NULL
) STRICT;

CREATE TABLE chunk_embeddings (
    chunk_id BLOB PRIMARY KEY REFERENCES chunks(id) ON DELETE CASCADE,
    model_id INTEGER NOT NULL DEFAULT 1 REFERENCES embedding_model(singleton),
    vector BLOB NOT NULL
) STRICT;

CREATE TRIGGER chunk_embedding_invalidate
AFTER UPDATE OF display_path, symbol_name, qualified_name, parent_symbol, content ON chunks
WHEN old.display_path IS NOT new.display_path
  OR old.symbol_name IS NOT new.symbol_name
  OR old.qualified_name IS NOT new.qualified_name
  OR old.parent_symbol IS NOT new.parent_symbol
  OR old.content IS NOT new.content
BEGIN
    DELETE FROM chunk_embeddings WHERE chunk_id = new.id;
END;

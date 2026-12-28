use super::{
    lexical::{search_filter, PathFilter},
    IndexLocation, SearchOptions,
};
use crate::search::embedding::{EmbeddingModel, EmbeddingProvider};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

const BATCH_SIZE: usize = 16;
const INPUT_VERSION: u32 = 1;
const MAX_DIMENSIONS: usize = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddingUpdate {
    Incremental,
    Reembed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddingReport {
    pub generated: usize,
    pub reused: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SemanticResult {
    pub chunk_id: [u8; 32],
    pub display_path: String,
    pub path_key: Vec<u8>,
    pub symbol_kind: String,
    pub qualified_name: Option<String>,
    pub start_line: u32,
    pub end_line: u32,
    pub content: String,
    /// Cosine similarity in [-1, 1]; larger values rank first.
    pub score: f64,
}

impl IndexLocation {
    /// Embed the saved lexical corpus. Re-embedding replaces all vectors in one transaction.
    pub fn synchronize_embeddings(
        &self,
        provider: &mut impl EmbeddingProvider,
        update: EmbeddingUpdate,
    ) -> Result<EmbeddingReport> {
        self.synchronize_embeddings_checked(provider, update, || Ok(()))
    }

    pub(crate) fn synchronize_embeddings_checked(
        &self,
        provider: &mut impl EmbeddingProvider,
        update: EmbeddingUpdate,
        check: impl Fn() -> Result<()>,
    ) -> Result<EmbeddingReport> {
        check()?;
        let model = provider.model().clone();
        validate_model(&model)?;
        let mut connection = self.connect_for_embedding()?;
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .context("Cannot start embedding update")?;
        self.validate(&tx)?;
        self.prepare(&tx)?;
        let stored = stored_model(&tx)?;
        if update == EmbeddingUpdate::Incremental {
            if let Some(stored) = &stored {
                require_model(stored, &model)?;
            }
        } else {
            tx.execute("DELETE FROM chunk_embeddings", [])?;
            tx.execute("DELETE FROM embedding_model", [])?;
        }
        if stored.is_none() || update == EmbeddingUpdate::Reembed {
            tx.execute(
                "INSERT INTO embedding_model VALUES (1, ?1, ?2, ?3, ?4)",
                params![
                    model.id,
                    model.revision,
                    model.dimensions as u32,
                    INPUT_VERSION
                ],
            )?;
        }
        let reused: u32 = tx.query_row("SELECT count(*) FROM chunk_embeddings", [], |row| {
            row.get(0)
        })?;
        let mut generated = 0;
        let mut after = 0i64;
        let mut select = tx.prepare(
            "SELECT c.rowid, c.id, c.display_path, coalesce(c.qualified_name, c.symbol_name),
                    c.parent_symbol, c.content
             FROM chunks c LEFT JOIN chunk_embeddings e ON e.chunk_id = c.id
             WHERE c.rowid > ?1 AND e.chunk_id IS NULL ORDER BY c.rowid LIMIT ?2",
        )?;
        let mut insert =
            tx.prepare("INSERT INTO chunk_embeddings(chunk_id, vector) VALUES (?1, ?2)")?;
        loop {
            check()?;
            let mut ids = Vec::with_capacity(BATCH_SIZE);
            let mut inputs = Vec::with_capacity(BATCH_SIZE);
            let mut rows = select.query(params![after, BATCH_SIZE as u32])?;
            while let Some(row) = rows.next()? {
                after = row.get(0)?;
                ids.push(row.get::<_, [u8; 32]>(1)?);
                let path: String = row.get(2)?;
                let symbol: Option<String> = row.get(3)?;
                let parent: Option<String> = row.get(4)?;
                let source: String = row.get(5)?;
                inputs.push(embedding_input(
                    &path,
                    symbol.as_deref(),
                    parent.as_deref(),
                    &source,
                ));
            }
            if inputs.is_empty() {
                break;
            }
            let vectors = provider
                .embed_batch(&inputs)
                .context("Cannot embed indexed chunks")?;
            ensure!(
                vectors.len() == inputs.len(),
                "Embedding provider returned the wrong batch size"
            );
            for (id, vector) in ids.into_iter().zip(vectors) {
                insert.execute(params![id, encode_vector(&vector, model.dimensions)?])?;
                generated += 1;
            }
        }
        drop(insert);
        drop(select);
        check()?;
        tx.commit().context("Cannot commit embeddings")?;
        Ok(EmbeddingReport {
            generated,
            reused: reused as usize,
        })
    }

    /// Validate saved vector metadata and completeness without embedding a query.
    pub fn embedding_status(&self, model: &EmbeddingModel) -> Result<()> {
        let mut connection = self.connect(false)?;
        let tx = connection.transaction()?;
        let schema = self.validate(&tx)?;
        require_complete_index(&tx, schema, model)?;
        let mut statement = tx.prepare("SELECT vector FROM chunk_embeddings")?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let vector = decode_vector(row.get_ref(0)?.as_blob()?, model.dimensions)?;
            vector_norm(&vector, model.dimensions)?;
        }
        Ok(())
    }

    /// Run exact cosine search over a fully embedded index.
    pub fn search_semantic(
        &self,
        provider: &mut impl EmbeddingProvider,
        query: &str,
        options: &SearchOptions,
    ) -> Result<Vec<SemanticResult>> {
        let filter = search_filter(options)?;
        let mut connection = self.connect(false)?;
        let tx = connection.transaction()?;
        let schema = self.validate(&tx)?;
        Self::semantic_candidates(&tx, schema, provider, query, filter.as_ref(), options.limit)
    }

    pub(super) fn semantic_candidates(
        tx: &Connection,
        schema: u32,
        provider: &mut impl EmbeddingProvider,
        query: &str,
        filter: Option<&PathFilter>,
        limit: usize,
    ) -> Result<Vec<SemanticResult>> {
        let model = provider.model().clone();
        require_complete_index(tx, schema, &model)?;
        if query.trim().is_empty() {
            return Ok(Vec::new());
        }
        let mut query_vectors = provider
            .embed_batch(&[query.to_owned()])
            .context("Cannot embed search query")?;
        ensure!(
            query_vectors.len() == 1,
            "Embedding provider returned the wrong query batch size"
        );
        let query_vector = query_vectors.pop().context("Missing query vector")?;
        let query_norm = vector_norm(&query_vector, model.dimensions)?;

        let mut nearest = Vec::new();
        let mut select = tx.prepare(
            "SELECT e.chunk_id, f.path, c.start_byte, e.vector
             FROM chunk_embeddings e JOIN chunks c ON c.id = e.chunk_id
             JOIN files f ON f.id = c.file_id
             WHERE (?1 IS NULL OR f.path = ?1 OR (f.path >= ?2 AND f.path < ?3))",
        )?;
        let mut rows = select.query(params![
            filter.map(|path| path.exact.as_slice()),
            filter.map(|path| path.first_child.as_slice()),
            filter.map(|path| path.end_children.as_slice()),
        ])?;
        while let Some(row) = rows.next()? {
            let id: [u8; 32] = row.get(0)?;
            let encoded = row.get_ref(3)?.as_blob()?;
            let vector = decode_vector(encoded, model.dimensions)
                .context("Invalid stored embedding; re-embed the index")?;
            let norm = vector_norm(&vector, model.dimensions)
                .context("Invalid stored embedding; re-embed the index")?;
            let score = cosine(&query_vector, query_norm, &vector, norm);
            let key = Neighbor {
                id,
                path: row.get(1)?,
                byte: row.get(2)?,
                score,
            };
            let position = nearest.partition_point(|item: &Neighbor| item.compare(&key).is_le());
            if position < limit {
                nearest.insert(position, key);
                nearest.truncate(limit);
            }
        }
        let mut detail = tx.prepare(
            "SELECT f.display_path, c.symbol_kind, coalesce(c.qualified_name, c.symbol_name),
                    c.start_line, c.end_line, c.content
             FROM chunks c JOIN files f ON f.id = c.file_id WHERE c.id = ?1",
        )?;
        nearest
            .into_iter()
            .map(|neighbor| {
                Ok(detail.query_row([neighbor.id], |row| {
                    Ok(SemanticResult {
                        chunk_id: neighbor.id,
                        display_path: row.get(0)?,
                        path_key: neighbor.path,
                        symbol_kind: row.get(1)?,
                        qualified_name: row.get(2)?,
                        start_line: row.get(3)?,
                        end_line: row.get(4)?,
                        content: row.get(5)?,
                        score: neighbor.score,
                    })
                })?)
            })
            .collect()
    }
}

fn require_complete_index(tx: &Connection, schema: u32, model: &EmbeddingModel) -> Result<()> {
    validate_model(model)?;
    ensure!(
            schema >= 2,
            "Semantic index is unavailable; run ccp index --embeddings with the same repository and index directory"
        );
    let stored = stored_model(tx)?
            .context("Semantic index is unavailable; run ccp index --embeddings with the same repository and index directory")?;
    require_model(&stored, model)?;
    let incomplete: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM chunks c LEFT JOIN chunk_embeddings e ON e.chunk_id = c.id
                           WHERE e.chunk_id IS NULL)",
        [],
        |row| row.get(0),
    )?;
    ensure!(
            !incomplete,
            "Semantic index needs an update; run ccp index --embeddings with the same repository and index directory"
        );
    Ok(())
}

struct Neighbor {
    id: [u8; 32],
    path: Vec<u8>,
    byte: i64,
    score: f64,
}

impl Neighbor {
    fn compare(&self, other: &Self) -> std::cmp::Ordering {
        other
            .score
            .total_cmp(&self.score)
            .then_with(|| self.path.cmp(&other.path))
            .then_with(|| self.byte.cmp(&other.byte))
            .then_with(|| self.id.cmp(&other.id))
    }
}

fn stored_model(connection: &Connection) -> Result<Option<(EmbeddingModel, u32)>> {
    Ok(connection.query_row(
        "SELECT model, revision, dimensions, input_version FROM embedding_model WHERE singleton = 1",
        [],
        |row| Ok((EmbeddingModel {
            id: row.get(0)?,
            revision: row.get(1)?,
            dimensions: row.get::<_, u32>(2)? as usize,
        }, row.get(3)?)),
    ).optional()?)
}

fn validate_model(model: &EmbeddingModel) -> Result<()> {
    ensure!(
        !model.id.trim().is_empty() && !model.revision.trim().is_empty(),
        "Embedding model must have an identity and revision"
    );
    ensure!(
        (1..=MAX_DIMENSIONS).contains(&model.dimensions),
        "Invalid model dimensions"
    );
    Ok(())
}

fn require_model(stored: &(EmbeddingModel, u32), model: &EmbeddingModel) -> Result<()> {
    ensure!(
        stored.0 == *model && stored.1 == INPUT_VERSION,
        "Incompatible embedding model or input format (indexed: {}@{}, {} dimensions; requested: {}@{}, {} dimensions); re-embed the index with ccp index --reembed",
        stored.0.id, stored.0.revision, stored.0.dimensions, model.id, model.revision, model.dimensions,
    );
    Ok(())
}

fn embedding_input(path: &str, symbol: Option<&str>, parent: Option<&str>, source: &str) -> String {
    let budget = (source.chars().count() / 4).min(128);
    if budget == 0 {
        return source.to_owned();
    }
    let context = symbol
        .into_iter()
        .chain(parent)
        .chain([path])
        .collect::<Vec<_>>()
        .join(" | ");
    let metadata: String = context.chars().take(budget).collect();
    format!("{metadata}\n{source}")
}

fn vector_norm(vector: &[f32], dimensions: usize) -> Result<f64> {
    ensure!(
        !vector.is_empty() && vector.len() == dimensions,
        "Incorrect embedding dimensions: expected {dimensions}, got {}",
        vector.len()
    );
    ensure!(
        vector.iter().all(|value| value.is_finite()),
        "Embedding has non-finite values"
    );
    let norm = vector
        .iter()
        .map(|value| f64::from(*value).powi(2))
        .sum::<f64>()
        .sqrt();
    ensure!(norm > 0.0, "Embedding has zero norm");
    Ok(norm)
}

fn cosine(left: &[f32], left_norm: f64, right: &[f32], right_norm: f64) -> f64 {
    let dot: f64 = left
        .iter()
        .zip(right)
        .map(|(left, right)| f64::from(*left) * f64::from(*right))
        .sum();
    (dot / (left_norm * right_norm)).clamp(-1.0, 1.0)
}

fn encode_vector(vector: &[f32], dimensions: usize) -> Result<Vec<u8>> {
    vector_norm(vector, dimensions)?;
    Ok(vector
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect())
}

fn decode_vector(bytes: &[u8], dimensions: usize) -> Result<Vec<f32>> {
    ensure!(
        bytes.len() == dimensions * size_of::<f32>(),
        "Incorrect stored embedding size"
    );
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect())
}

#[cfg(test)]
mod tests;

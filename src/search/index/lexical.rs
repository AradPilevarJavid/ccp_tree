use super::IndexLocation;
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use std::path::{Component, Path, PathBuf, MAIN_SEPARATOR};

pub const DEFAULT_SEARCH_LIMIT: usize = 10;
pub const MAX_SEARCH_LIMIT: usize = 100;
const MAX_QUERY_BYTES: usize = 4096;
const MAX_QUERY_TERMS: usize = 64;

#[derive(Debug, Clone)]
pub struct SearchOptions {
    pub limit: usize,
    /// A file or directory relative to the repository root.
    pub path: Option<PathBuf>,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            limit: DEFAULT_SEARCH_LIMIT,
            path: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchResult {
    pub chunk_id: [u8; 32],
    /// Display path relative to the repository root. May be lossy.
    pub display_path: String,
    /// Lossless path identity in the index's native OS encoding.
    pub path_key: Vec<u8>,
    pub language: Option<String>,
    pub symbol_kind: String,
    pub symbol_name: Option<String>,
    pub qualified_name: Option<String>,
    pub parent_symbol: Option<String>,
    pub is_async: bool,
    /// One-based, inclusive source lines for the chunk.
    pub start_line: u32,
    pub end_line: u32,
    /// An excerpt of the best matching field with matches in brackets.
    pub snippet: String,
    /// Negated SQLite BM25 score. Larger values represent better matches.
    pub score: f64,
    /// One-based position after filtering and deduplication.
    pub rank: usize,
}

impl IndexLocation {
    /// Search an existing index. Words match by prefix; quoted phrases match contiguous tokens.
    pub fn search_lexical(
        &self,
        query: &str,
        options: &SearchOptions,
    ) -> Result<Vec<SearchResult>> {
        let (query, filter) = lexical_query(query, options)?;
        let Some(query) = query else {
            return Ok(Vec::new());
        };
        let mut connection = self.connect(false)?;
        let snapshot = connection.transaction()?;
        self.validate(&snapshot)?;
        self.lexical_candidates(&snapshot, &query, filter.as_ref(), options.limit)
    }

    pub(super) fn lexical_candidates(
        &self,
        snapshot: &Connection,
        query: &str,
        filter: Option<&PathFilter>,
        limit: usize,
    ) -> Result<Vec<SearchResult>> {
        let result: rusqlite::Result<Vec<SearchResult>> = (|| {
            let mut statement = snapshot.prepare(
                "SELECT c.id, f.display_path, f.path, c.language, c.symbol_kind, c.symbol_name,
                        c.qualified_name, c.parent_symbol, c.is_async, c.start_line, c.end_line,
                        snippet(chunk_fts, -1, '[', ']', ' … ', 24),
                        bm25(chunk_fts, 1.0, 5.0, 3.0, 0.5, 1.5) AS lexical_rank, c.start_byte, c.end_byte,
                        c.content_hash
                 FROM chunk_fts
                 JOIN chunks c ON c.rowid = chunk_fts.rowid
                 JOIN files f ON f.id = c.file_id
                 WHERE chunk_fts MATCH ?1
                   AND (?2 IS NULL OR f.path = ?2 OR (f.path >= ?3 AND f.path < ?4))
                 ORDER BY lexical_rank, f.path, c.start_byte, c.end_byte, c.id",
            )?;
            let mut rows = statement.query(params![
                query,
                filter.map(|path| path.exact.as_slice()),
                filter.map(|path| path.first_child.as_slice()),
                filter.map(|path| path.end_children.as_slice()),
            ])?;
            let mut kept = Vec::new();
            while kept.len() < limit {
                let Some(row) = rows.next()? else { break };
                let candidate = Candidate::read(row)?;
                if !kept.iter().any(|previous| candidate.repeats(previous)) {
                    kept.push(candidate);
                }
            }
            Ok(kept
                .into_iter()
                .enumerate()
                .map(|(index, mut candidate)| {
                    candidate.result.rank = index + 1;
                    candidate.result
                })
                .collect())
        })();
        result.with_context(|| format!("Cannot search index {}", self.database_path().display()))
    }
}

pub(super) fn search_filter(options: &SearchOptions) -> Result<Option<PathFilter>> {
    ensure!(
        (1..=MAX_SEARCH_LIMIT).contains(&options.limit),
        "Search limit must be between 1 and {MAX_SEARCH_LIMIT}"
    );
    Ok(options
        .path
        .as_deref()
        .map(PathFilter::new)
        .transpose()?
        .flatten())
}

pub(super) fn lexical_query(
    query: &str,
    options: &SearchOptions,
) -> Result<(Option<String>, Option<PathFilter>)> {
    let filter = search_filter(options)?;
    Ok((match_expression(query)?, filter))
}

struct Candidate {
    result: SearchResult,
    start_byte: i64,
    end_byte: i64,
    hash: [u8; 32],
}

impl Candidate {
    fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            result: SearchResult {
                chunk_id: row.get(0)?,
                display_path: row.get(1)?,
                path_key: row.get(2)?,
                language: row.get(3)?,
                symbol_kind: row.get(4)?,
                symbol_name: row.get(5)?,
                qualified_name: row.get(6)?,
                parent_symbol: row.get(7)?,
                is_async: row.get(8)?,
                start_line: row.get(9)?,
                end_line: row.get(10)?,
                snippet: row.get(11)?,
                score: -row.get::<_, f64>(12)?,
                rank: 0,
            },
            start_byte: row.get(13)?,
            end_byte: row.get(14)?,
            hash: row.get(15)?,
        })
    }

    fn repeats(&self, other: &Self) -> bool {
        self.result.path_key == other.result.path_key
            && self.result.symbol_kind == other.result.symbol_kind
            && self.result.qualified_name == other.result.qualified_name
            && self.result.symbol_name == other.result.symbol_name
            && self.result.parent_symbol == other.result.parent_symbol
            && (self.hash == other.hash
                || (self.start_byte < other.end_byte && other.start_byte < self.end_byte))
    }
}

pub(super) struct PathFilter {
    pub(super) exact: Vec<u8>,
    pub(super) first_child: Vec<u8>,
    pub(super) end_children: Vec<u8>,
}

impl PathFilter {
    pub(super) fn new(path: &Path) -> Result<Option<Self>> {
        ensure!(
            path.components()
                .all(|component| matches!(component, Component::Normal(_) | Component::CurDir)),
            "Search path must be repository-relative and cannot contain '..'"
        );
        let normalized: PathBuf = path
            .components()
            .filter(|part| matches!(part, Component::Normal(_)))
            .collect();
        if normalized.as_os_str().is_empty() {
            return Ok(None);
        }
        let exact = normalized.as_os_str().as_encoded_bytes().to_vec();
        let mut first_child = exact.clone();
        first_child.push(MAIN_SEPARATOR as u8);
        let mut end_children = exact.clone();
        end_children.push(MAIN_SEPARATOR as u8 + 1);
        Ok(Some(Self {
            exact,
            first_child,
            end_children,
        }))
    }
}

fn match_expression(query: &str) -> Result<Option<String>> {
    ensure!(
        query.len() <= MAX_QUERY_BYTES,
        "Search query exceeds {MAX_QUERY_BYTES} bytes"
    );
    let mut terms = Vec::new();
    let mut count = 0;
    for (index, segment) in query.split('"').enumerate() {
        let words: Vec<_> = segment
            .split(|character: char| !character.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .collect();
        count += words.len();
        ensure!(
            count <= MAX_QUERY_TERMS,
            "Search query exceeds {MAX_QUERY_TERMS} words"
        );
        if index % 2 == 1 {
            if !words.is_empty() {
                terms.push(format!("\"{}\"", words.join(" ")));
            }
        } else {
            terms.extend(words.into_iter().map(|word| format!("\"{word}\"*")));
        }
    }
    ensure!(
        query.bytes().filter(|byte| *byte == b'"').count() % 2 == 0,
        "Unclosed quoted phrase in search query"
    );
    Ok((!terms.is_empty()).then(|| terms.join(" AND ")))
}

#[cfg(test)]
mod tests;

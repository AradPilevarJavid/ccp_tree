use super::{IndexLocation, IndexStatus};
use crate::search::chunker::{
    chunk_inventory_file, ChunkOptions, ChunkedFile, CodeChunk, SymbolKind,
};
use crate::search::parser::{Language, ParseStatus, SourceParser, SyntaxIssueKind};
use crate::search::scanner::{scan_repository, FileInventory, FileRecord, ScanOptions, ScanReport};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, TransactionBehavior};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const PARSER_CHUNKER_VERSION: u32 = 1;
const SCANNER_VERSION: u32 = 1;

#[derive(Debug, Clone, Default)]
pub struct IndexOptions {
    pub scan: ScanOptions,
    pub chunk: ChunkOptions,
    pub rebuild: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexReport {
    pub status: IndexStatus,
    pub added: usize,
    pub modified: usize,
    pub removed: usize,
    pub unchanged: usize,
    pub reprocessed: usize,
}

impl IndexLocation {
    /// Scan and synchronize the whole index atomically. An incomplete scan aborts the update.
    pub fn synchronize(&self, options: &IndexOptions) -> Result<IndexReport> {
        self.synchronize_with(options, || scan_repository(self.root(), &options.scan))
            .with_context(|| format!("Cannot update index {}", self.database_path().display()))
    }

    fn synchronize_with(
        &self,
        options: &IndexOptions,
        scan: impl FnOnce() -> Result<ScanReport>,
    ) -> Result<IndexReport> {
        self.synchronize_from(
            options,
            || Ok((complete_inventory(scan()?)?, ())),
            |parser, path, inventory, ()| {
                chunk_inventory_file(
                    parser,
                    self.root(),
                    path,
                    inventory,
                    &options.scan,
                    options.chunk,
                )
            },
            || Ok(()),
        )
    }

    pub(crate) fn synchronize_from<T>(
        &self,
        options: &IndexOptions,
        inventory: impl FnOnce() -> Result<(FileInventory, T)>,
        mut chunk: impl FnMut(&mut SourceParser, &Path, &FileInventory, &T) -> Result<ChunkedFile>,
        check: impl Fn() -> Result<()>,
    ) -> Result<IndexReport> {
        check()?;
        let mut connection = self.connect(true)?;
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .context(
                "Cannot start index transaction; if locked, retry, or if corrupt, preserve the index and choose a fresh --index-dir",
            )?;
        let (inventory, captured) = inventory()?;
        self.prepare(&tx)?;
        let settings = settings(options)?;
        let previous_settings: Option<String> = tx.query_row(
            "SELECT settings FROM repository WHERE singleton = 1",
            [],
            |row| row.get(0),
        )?;
        ensure!(
            previous_settings
                .as_deref()
                .is_none_or(|previous| previous == settings)
                || options.rebuild,
            "Index settings or implementation version changed; rerun ccp index with --rebuild"
        );

        let mut previous = stored_files(&tx)?;
        let (mut added, mut modified, mut unchanged, mut reprocessed) = (0, 0, 0, 0);
        let mut parser = SourceParser::new();
        for (path, file) in &inventory {
            check()?;
            let key = path.as_os_str().as_encoded_bytes();
            let old = previous.remove(key);
            match &old {
                None => added += 1,
                Some((_, hash)) if hash != &file.content_hash => modified += 1,
                Some(_) if !options.rebuild => {
                    unchanged += 1;
                    continue;
                }
                Some(_) => {}
            }
            let chunked = chunk(&mut parser, path, &inventory, &captured).with_context(|| {
                format!(
                    "Cannot process {}; rerun indexing after the source is stable",
                    path.display()
                )
            })?;
            store_file(&tx, path, file, chunked)
                .with_context(|| format!("Cannot store {}", path.display()))?;
            reprocessed += 1;
        }
        let removed = previous.len();
        for (id, _) in previous.into_values() {
            check()?;
            tx.execute("DELETE FROM files WHERE id = ?1", [id])?;
        }
        tx.execute(
            "UPDATE repository SET settings = ?1,
                   indexed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE singleton = 1",
            [settings],
        )?;
        let status = self.read_status(&tx)?;
        check()?;
        tx.commit()
            .context("Cannot commit index update; retry if another index operation is running")?;
        Ok(IndexReport {
            status,
            added,
            modified,
            removed,
            unchanged,
            reprocessed,
        })
    }
}

fn complete_inventory(report: ScanReport) -> Result<FileInventory> {
    if report.issues.is_empty() {
        return Ok(report.inventory);
    }
    let details: Vec<_> = report
        .issues
        .into_iter()
        .map(|issue| match issue.path {
            Some(path) => format!("{}: {:#}", path.display(), issue.error),
            None => format!("{:#}", issue.error),
        })
        .collect();
    anyhow::bail!(
        "Incomplete repository scan; index was not updated:\n{}",
        details.join("\n")
    )
}

fn settings(options: &IndexOptions) -> Result<String> {
    let mut exclusions = options.scan.exclude.clone();
    exclusions.sort_unstable();
    exclusions.dedup();
    Ok(serde_json::to_string(&serde_json::json!({
        "parser_chunker_version": PARSER_CHUNKER_VERSION,
        "scanner_version": SCANNER_VERSION,
        "include_hidden": options.scan.include_hidden,
        "exclude": exclusions,
        "max_file_bytes": options.scan.max_size,
        "max_chunk_bytes": options.chunk.max_bytes(),
    }))?)
}

type StoredFiles = BTreeMap<Vec<u8>, (i64, Vec<u8>)>;

fn stored_files(connection: &Connection) -> Result<StoredFiles> {
    let mut statement = connection.prepare("SELECT path, id, content_hash FROM files")?;
    let records = statement.query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))?;
    Ok(records.collect::<rusqlite::Result<_>>()?)
}

fn store_file(
    connection: &Connection,
    path: &Path,
    file: &FileRecord,
    chunked: ChunkedFile,
) -> Result<()> {
    let (status, diagnostics) = match chunked.status {
        ParseStatus::Parsed => ("parsed", Vec::new()),
        ParseStatus::Recovered(issues) => ("recovered", issues),
        ParseStatus::Unsupported => ("unsupported", Vec::new()),
    };
    let display_path = path.to_string_lossy();
    let id: i64 = connection.query_row(
        "INSERT INTO files
             (repository_id, path, display_path, size_bytes, content_hash, extension, language, parse_status)
         VALUES ((SELECT id FROM repository WHERE singleton = 1), ?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(repository_id, path) DO UPDATE SET
             display_path = excluded.display_path, size_bytes = excluded.size_bytes,
             content_hash = excluded.content_hash, extension = excluded.extension,
             language = excluded.language, parse_status = excluded.parse_status
         RETURNING id",
        params![
            path.as_os_str().as_encoded_bytes(),
            display_path,
            i64::try_from(file.size_bytes)?,
            file.content_hash,
            file.extension,
            Language::from_path(path).map(language_name),
            status,
        ],
        |row| row.get(0),
    )?;
    connection.execute("DELETE FROM diagnostics WHERE file_id = ?1", [id])?;
    if !diagnostics.is_empty() {
        let mut insert = connection.prepare_cached(
            "INSERT INTO diagnostics (file_id, ordinal, kind, start_byte, end_byte, line, node_kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for (ordinal, issue) in diagnostics.into_iter().enumerate() {
            let kind = match issue.kind {
                SyntaxIssueKind::Missing => "missing",
                SyntaxIssueKind::Unexpected => "unexpected",
            };
            insert.execute(params![
                id,
                i64::try_from(ordinal)?,
                kind,
                i64::try_from(issue.bytes.start)?,
                i64::try_from(issue.bytes.end)?,
                i64::try_from(issue.line)?,
                issue.node_kind,
            ])?;
        }
    }
    let mut select = connection.prepare_cached("SELECT id FROM chunks WHERE file_id = ?1")?;
    let mut old: BTreeSet<[u8; 32]> = select
        .query_map([id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for chunk in chunked.chunks {
        old.remove(&chunk.id);
        store_chunk(connection, id, &display_path, chunk)?;
    }
    let mut delete = connection.prepare_cached("DELETE FROM chunks WHERE id = ?1")?;
    for stale in old {
        delete.execute([stale])?;
    }
    Ok(())
}

fn store_chunk(
    connection: &Connection,
    file_id: i64,
    display_path: &str,
    chunk: CodeChunk,
) -> Result<()> {
    let mut ranges = Vec::with_capacity(chunk.documentation.len());
    let mut documentation = Vec::with_capacity(chunk.documentation.len());
    for range in &chunk.documentation {
        let offset = chunk.range.bytes.start;
        let start = range
            .bytes
            .start
            .checked_sub(offset)
            .context("Invalid documentation start")?;
        let end = range
            .bytes
            .end
            .checked_sub(offset)
            .context("Invalid documentation end")?;
        documentation.push(
            chunk
                .content
                .get(start..end)
                .context("Documentation range is outside its chunk")?,
        );
        ranges.push(serde_json::json!({
            "start_byte": range.bytes.start,
            "end_byte": range.bytes.end,
            "start_line": range.start_line,
            "end_line": range.end_line,
        }));
    }
    connection.prepare_cached(
        "INSERT INTO chunks
             (id, file_id, display_path, language, symbol_kind, symbol_name, qualified_name, parent_symbol,
              is_async, start_line, end_line, start_byte, end_byte, content, content_hash,
              documentation_ranges, documentation)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
         ON CONFLICT(id) DO UPDATE SET
             language = excluded.language, symbol_kind = excluded.symbol_kind,
             symbol_name = excluded.symbol_name, qualified_name = excluded.qualified_name,
             parent_symbol = excluded.parent_symbol, is_async = excluded.is_async,
             start_line = excluded.start_line, end_line = excluded.end_line,
             documentation_ranges = excluded.documentation_ranges, documentation = excluded.documentation
         WHERE (chunks.language, chunks.symbol_kind, chunks.symbol_name, chunks.qualified_name,
                chunks.parent_symbol, chunks.is_async, chunks.start_line, chunks.end_line,
                chunks.documentation_ranges, chunks.documentation)
            IS NOT (excluded.language, excluded.symbol_kind, excluded.symbol_name, excluded.qualified_name,
                    excluded.parent_symbol, excluded.is_async, excluded.start_line, excluded.end_line,
                    excluded.documentation_ranges, excluded.documentation)",
    )?.execute(params![
        chunk.id, file_id, display_path, chunk.language.map(language_name),
        symbol_name(chunk.symbol_kind), chunk.symbol_name, chunk.qualified_name, chunk.parent_symbol,
        chunk.is_async, i64::try_from(chunk.range.start_line)?, i64::try_from(chunk.range.end_line)?,
        i64::try_from(chunk.range.bytes.start)?, i64::try_from(chunk.range.bytes.end)?,
        chunk.content, chunk.content_hash,
        serde_json::to_string(&ranges)?, documentation.join("\n"),
    ])?;
    Ok(())
}

fn language_name(language: Language) -> &'static str {
    match language {
        Language::Rust => "rust",
        Language::Python => "python",
        Language::TypeScript => "typescript",
        Language::Tsx => "tsx",
        Language::JavaScript => "javascript",
        Language::Jsx => "jsx",
    }
}

fn symbol_name(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::File => "file",
        SymbolKind::Function => "function",
        SymbolKind::Method => "method",
        SymbolKind::Class => "class",
        SymbolKind::Struct => "struct",
        SymbolKind::Enum => "enum",
        SymbolKind::Trait => "trait",
        SymbolKind::Impl => "impl",
        SymbolKind::Interface => "interface",
        SymbolKind::Module => "module",
        SymbolKind::TypeAlias => "type_alias",
        SymbolKind::Constant => "constant",
        SymbolKind::Static => "static",
        SymbolKind::Variable => "variable",
        SymbolKind::Macro => "macro",
    }
}

#[cfg(test)]
mod tests;

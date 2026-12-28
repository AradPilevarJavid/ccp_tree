//! Index ownership, local embedding configuration, and ranked evidence DTOs.

use super::{
    context::{filter_text, scoped_inspection, scoped_walk, MAX_CAPTURE_BYTES, MAX_FILE_BYTES},
    policy::{checked_path, denied, Workspace},
    Cancellation, ErrorKind, Prerequisite, Result, ServiceError,
};
#[cfg(feature = "semantic-fastembed")]
use crate::search::embedding::{EmbeddingModel, EmbeddingProvider, FastEmbedProvider};
use crate::{
    file::InspectedFile,
    search::{
        chunker::chunk_parsed,
        index::{
            EmbeddingReport, EmbeddingUpdate, IndexLocation, IndexOptions, IndexReport,
            IndexStatus, SearchOptions, MAX_SEARCH_LIMIT,
        },
        scanner::{FileInventory, FileRecord, SOURCE_EXTENSIONS},
    },
    tree::{collect_files, WalkOptions},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    num::NonZeroU32,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ModelPaths {
    pub directory: Option<PathBuf>,
    pub runtime: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Lexical,
    Semantic,
    Hybrid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchRequest {
    pub query: String,
    pub mode: Mode,
    pub path: Option<PathBuf>,
    pub limit: usize,
    pub rrf_k: NonZeroU32,
}

#[derive(Debug, Clone, Serialize)]
pub struct Evidence {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub symbol_kind: String,
    pub symbol: Option<String>,
    pub rank: usize,
    pub score: f64,
    pub lexical_rank: Option<usize>,
    pub semantic_rank: Option<usize>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RankedResults {
    pub schema_version: u8,
    pub mode: Mode,
    pub results: Vec<Evidence>,
}

impl SearchRequest {
    pub(crate) fn options(&self) -> SearchOptions {
        SearchOptions {
            path: self.path.clone(),
            limit: self.limit,
        }
    }
}

pub fn resolve_local(root: &Path, cache: Option<&Path>) -> anyhow::Result<IndexLocation> {
    IndexLocation::resolve(root, cache)
}

pub fn synchronize_local(
    location: &IndexLocation,
    options: &IndexOptions,
) -> anyhow::Result<IndexReport> {
    location.synchronize(options)
}

pub fn synchronize_embeddings_local(
    location: &IndexLocation,
    model: &ModelPaths,
    update: EmbeddingUpdate,
) -> anyhow::Result<EmbeddingReport> {
    #[cfg(feature = "semantic-fastembed")]
    {
        location.synchronize_embeddings(&mut LocalProvider::new(model), update)
    }
    #[cfg(not(feature = "semantic-fastembed"))]
    {
        let _ = (location, model, update);
        Err(unsupported().into())
    }
}

pub fn search_local(
    location: &IndexLocation,
    request: &SearchRequest,
    model: &ModelPaths,
) -> anyhow::Result<RankedResults> {
    let options = request.options();
    let results = match request.mode {
        Mode::Lexical => location
            .search_lexical(&request.query, &options)?
            .into_iter()
            .map(|hit| Evidence {
                path: hit.display_path,
                start_line: hit.start_line,
                end_line: hit.end_line,
                symbol_kind: hit.symbol_kind,
                symbol: hit.qualified_name.or(hit.symbol_name),
                rank: hit.rank,
                score: hit.score,
                lexical_rank: Some(hit.rank),
                semantic_rank: None,
                excerpt: hit.snippet,
            })
            .collect(),
        #[cfg(feature = "semantic-fastembed")]
        Mode::Semantic | Mode::Hybrid => {
            return search_embedded(location, request, &mut LocalProvider::new(model))
        }
        #[cfg(not(feature = "semantic-fastembed"))]
        Mode::Semantic | Mode::Hybrid => {
            let _ = model;
            return Err(unsupported().into());
        }
    };
    Ok(RankedResults {
        schema_version: 1,
        mode: request.mode,
        results,
    })
}

#[cfg(feature = "semantic-fastembed")]
pub fn search_embedded(
    location: &IndexLocation,
    request: &SearchRequest,
    provider: &mut impl EmbeddingProvider,
) -> anyhow::Result<RankedResults> {
    let options = request.options();
    let results = match request.mode {
        Mode::Lexical => return search_local(location, request, &ModelPaths::default()),
        Mode::Semantic => location
            .search_semantic(provider, &request.query, &options)?
            .into_iter()
            .enumerate()
            .map(|(index, hit)| Evidence {
                path: hit.display_path,
                start_line: hit.start_line,
                end_line: hit.end_line,
                symbol_kind: hit.symbol_kind,
                symbol: hit.qualified_name,
                rank: index + 1,
                score: hit.score,
                lexical_rank: None,
                semantic_rank: Some(index + 1),
                excerpt: hit.content,
            })
            .collect(),
        Mode::Hybrid => location
            .search_hybrid(provider, &request.query, &options, request.rrf_k)?
            .into_iter()
            .map(|hit| Evidence {
                path: hit.display_path,
                start_line: hit.start_line,
                end_line: hit.end_line,
                symbol_kind: hit.symbol_kind,
                symbol: hit.qualified_name,
                rank: hit.rank,
                score: hit.score,
                lexical_rank: hit.lexical_rank,
                semantic_rank: hit.semantic_rank,
                excerpt: hit.content,
            })
            .collect(),
    };
    Ok(RankedResults {
        schema_version: 1,
        mode: request.mode,
        results,
    })
}

#[cfg(not(feature = "semantic-fastembed"))]
pub fn unsupported() -> ServiceError {
    ServiceError::new(ErrorKind::UnsupportedFeature, "This build has no local embedding support; enable the semantic-fastembed feature, or use ccp search --lexical-only")
}

#[cfg(feature = "semantic-fastembed")]
pub struct LocalProvider<'a> {
    paths: std::borrow::Cow<'a, ModelPaths>,
    model: EmbeddingModel,
    loaded: Option<FastEmbedProvider>,
}

#[cfg(feature = "semantic-fastembed")]
impl<'a> LocalProvider<'a> {
    pub fn new(paths: &'a ModelPaths) -> Self {
        Self {
            paths: std::borrow::Cow::Borrowed(paths),
            model: FastEmbedProvider::model_info(),
            loaded: None,
        }
    }
}

#[cfg(feature = "semantic-fastembed")]
#[cfg(all(feature = "mcp", unix))]
impl LocalProvider<'static> {
    pub(crate) fn owned(paths: ModelPaths) -> Self {
        Self {
            paths: std::borrow::Cow::Owned(paths),
            model: FastEmbedProvider::model_info(),
            loaded: None,
        }
    }
}

#[cfg(feature = "semantic-fastembed")]
impl EmbeddingProvider for LocalProvider<'_> {
    fn model(&self) -> &EmbeddingModel {
        &self.model
    }

    fn embed_batch(&mut self, inputs: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
        use anyhow::Context;
        if self.loaded.is_none() {
            let directory = self
                .paths
                .directory
                .as_deref()
                .context("Specify the local embedding model directory (see README)")?;
            let runtime = self.paths.runtime.as_deref().context(
                "Pass --runtime /path/to/libonnxruntime.so to use local embeddings (see README)",
            )?;
            self.loaded = Some(
                FastEmbedProvider::load(directory, runtime).map_err(|error| {
                    ServiceError::with_cause(
                        ErrorKind::NotReady,
                        "Local embedding assets or runtime are unavailable",
                        error,
                    )
                    .requiring(Prerequisite::ModelAssets)
                })?,
            );
        }
        self.loaded
            .as_mut()
            .expect("provider initialized")
            .embed_batch(inputs)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SavedIndex {
    pub repository_id: String,
    pub files: i64,
    pub chunks: i64,
    pub schema_version: u32,
    pub last_indexed_at: Option<String>,
    /// Freshness requires inspecting the working tree independently.
    pub working_tree_current: Option<bool>,
}

impl From<IndexStatus> for SavedIndex {
    fn from(status: IndexStatus) -> Self {
        Self {
            repository_id: status.repository_id,
            files: status.file_count,
            chunks: status.chunk_count,
            schema_version: status.schema_version,
            last_indexed_at: status.last_indexed_at,
            working_tree_current: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncReport {
    pub status: SavedIndex,
    pub added: usize,
    pub modified: usize,
    pub removed: usize,
    pub unchanged: usize,
    pub reprocessed: usize,
}

impl From<IndexReport> for SyncReport {
    fn from(report: IndexReport) -> Self {
        Self {
            status: report.status.into(),
            added: report.added,
            modified: report.modified,
            removed: report.removed,
            unchanged: report.unchanged,
            reprocessed: report.reprocessed,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexRequest {
    pub include_hidden: bool,
    pub exclude: Vec<String>,
    pub max_file_bytes: u64,
    pub max_chunk_bytes: usize,
    pub rebuild: bool,
}

impl Default for IndexRequest {
    fn default() -> Self {
        let options = IndexOptions::default();
        Self {
            include_hidden: options.scan.include_hidden,
            exclude: options.scan.exclude,
            max_file_bytes: options.scan.max_size,
            max_chunk_bytes: options.chunk.max_bytes(),
            rebuild: options.rebuild,
        }
    }
}

/// Indexes created through this handle only contain sources admitted by its policy.
/// The cache directory must be trusted and controlled by the application.
pub struct WorkspaceIndex {
    workspace: Workspace,
    cache: PathBuf,
    location: IndexLocation,
    options: IndexOptions,
    walk: WalkOptions,
}

impl WorkspaceIndex {
    #[cfg(all(feature = "mcp", unix))]
    pub(crate) fn location(&self) -> &IndexLocation {
        &self.location
    }

    #[cfg(all(feature = "mcp", unix))]
    pub(crate) fn set_write_budget(&mut self, bytes: i64) {
        self.location.set_write_budget(bytes);
    }

    pub fn open(workspace: Workspace, cache: &Path, request: IndexRequest) -> Result<Self> {
        use crate::search::{chunker::ChunkOptions, scanner::ScanOptions};
        let chunk = ChunkOptions::new(request.max_chunk_bytes).map_err(|error| {
            ServiceError::with_cause(
                ErrorKind::InvalidRequest,
                "Invalid index chunk limit",
                error,
            )
        })?;
        if chunk.max_bytes() > MAX_FILE_BYTES as usize {
            return Err(ServiceError::new(
                ErrorKind::LimitExceeded,
                "Index chunk limit exceeds the workspace file limit",
            ));
        }
        let options = IndexOptions {
            scan: ScanOptions {
                include_hidden: request.include_hidden,
                exclude: request.exclude,
                max_size: request.max_file_bytes.min(MAX_FILE_BYTES),
            },
            chunk,
            rebuild: request.rebuild,
        };
        let cache = workspace.approve_cache(cache)?;
        let mut walk = WalkOptions {
            include_hidden: options.scan.include_hidden,
            no_ignore: false,
            include_useless: false,
            exclude: options.scan.exclude.clone(),
            mktree_ignore: true,
            max_size: options.scan.max_size.min(MAX_FILE_BYTES),
            file_type: None,
        };
        walk.exclude.sort_unstable();
        walk.exclude.dedup();
        let key = workspace.index_key(&walk, options.chunk.max_bytes())?;
        let location =
            IndexLocation::resolve(workspace.root(), Some(&cache.join("scoped-v1").join(key)))
                .map_err(|error| {
                    ServiceError::with_cause(ErrorKind::Io, "Cannot resolve workspace index", error)
                })?;
        let index = Self {
            workspace,
            cache,
            location,
            options,
            walk,
        };
        index.check_cache()?;
        Ok(index)
    }

    fn check_cache(&self) -> Result<()> {
        self.workspace.check_root()?;
        let db = self.location.database_path();
        if db.starts_with(self.workspace.root()) {
            return Err(denied());
        }
        let relative = db.strip_prefix(&self.cache).map_err(|_| denied())?;
        checked_path(&self.cache, relative)?;
        for suffix in ["index.db-wal", "index.db-shm", "index.db-journal"] {
            checked_path(&self.cache, &relative.with_file_name(suffix))?;
        }
        Ok(())
    }

    pub fn status(&self) -> Result<SavedIndex> {
        self.check_cache()?;
        self.location
            .status()
            .map(SavedIndex::from)
            .map_err(not_ready)
    }

    pub fn synchronize(&self, cancellation: &Cancellation) -> Result<SyncReport> {
        self.synchronize_with_progress(cancellation, |_| {})
    }

    /// Observe changed or rebuilt files before commit. Cancelling rolls back
    /// the lexical transaction, including work already reported by the observer.
    pub fn synchronize_with_progress(
        &self,
        cancellation: &Cancellation,
        mut progress: impl FnMut(&Path),
    ) -> Result<SyncReport> {
        self.check_cache()?;
        self.location
            .synchronize_from(
                &self.options,
                || Ok(self.capture(cancellation)?),
                |parser, path, _, sources| {
                    let source = &sources[path];
                    let chunked = chunk_parsed(parser.parse(path, source)?, self.options.chunk);
                    progress(path);
                    Ok(chunked)
                },
                || {
                    cancellation.check()?;
                    Ok(self.workspace.check_root()?)
                },
            )
            .map(SyncReport::from)
            .map_err(index_write_error)
    }

    fn capture(
        &self,
        cancellation: &Cancellation,
    ) -> Result<(FileInventory, BTreeMap<PathBuf, String>)> {
        let snapshot = scoped_walk(&self.workspace, &self.walk, cancellation)?;
        let mut sources = BTreeMap::new();
        let mut inventory = FileInventory::new();
        let mut total = 0;
        for path in collect_files(&snapshot.tree, Path::new("")) {
            cancellation.check()?;
            let Some(extension) = path
                .extension()
                .and_then(|extension| extension.to_str())
                .map(str::to_ascii_lowercase)
            else {
                continue;
            };
            if !SOURCE_EXTENSIONS.contains(&extension.as_str()) {
                continue;
            }
            let text = match scoped_inspection(&self.workspace, &path, self.walk.max_size) {
                Ok((InspectedFile::Text(text), _)) => text,
                Ok(_) => continue,
                Err(error)
                    if matches!(error.kind, ErrorKind::LimitExceeded | ErrorKind::DeniedPath) =>
                {
                    continue
                }
                Err(error) => return Err(error),
            };
            total += text.len() as u64;
            if total > MAX_CAPTURE_BYTES {
                return Err(ServiceError::new(
                    ErrorKind::LimitExceeded,
                    "Index input exceeds the workspace byte limit",
                ));
            }
            let (source, _) = filter_text(&path, &text, self.workspace.secret_policy());
            let Some(source) = source else {
                continue;
            };
            let mut hash = [0; 32];
            hash.copy_from_slice(
                ring::digest::digest(&ring::digest::SHA256, source.as_bytes()).as_ref(),
            );
            inventory.insert(
                path.clone(),
                FileRecord {
                    content_hash: hash,
                    extension,
                    size_bytes: source.len() as u64,
                },
            );
            sources.insert(path, source);
        }
        Ok((inventory, sources))
    }

    #[cfg(feature = "semantic-fastembed")]
    fn check_model_paths(&self, model: &ModelPaths) -> Result<()> {
        for (path, prerequisite) in [
            (&model.directory, Prerequisite::ModelAssets),
            (&model.runtime, Prerequisite::Runtime),
        ] {
            let path = path.as_ref().ok_or_else(|| {
                ServiceError::new(
                    ErrorKind::NotReady,
                    "Explicit model and runtime paths are required",
                )
                .requiring(prerequisite)
            })?;
            let resolved = path.canonicalize().map_err(|error| {
                ServiceError::with_cause(
                    ErrorKind::NotReady,
                    "Embedding model or runtime is unavailable",
                    error,
                )
                .requiring(prerequisite)
            })?;
            if resolved.starts_with(self.workspace.root()) {
                return Err(denied());
            }
        }
        Ok(())
    }

    pub fn embed(
        &self,
        model: &ModelPaths,
        update: EmbeddingUpdate,
        cancellation: &Cancellation,
    ) -> Result<EmbeddingReport> {
        cancellation.check()?;
        #[cfg(feature = "semantic-fastembed")]
        {
            self.embed_with_provider(&mut LocalProvider::new(model), update, cancellation)
        }
        #[cfg(not(feature = "semantic-fastembed"))]
        {
            self.check_cache()?;
            let _ = (model, update);
            Err(unsupported())
        }
    }

    #[cfg(feature = "semantic-fastembed")]
    pub(crate) fn embed_with_provider(
        &self,
        provider: &mut LocalProvider<'_>,
        update: EmbeddingUpdate,
        cancellation: &Cancellation,
    ) -> Result<EmbeddingReport> {
        self.check_cache()?;
        self.check_model_paths(&provider.paths)?;
        self.location
            .synchronize_embeddings_checked(provider, update, || Ok(cancellation.check()?))
            .map_err(not_ready)
    }

    pub fn search(
        &self,
        request: &SearchRequest,
        model: &ModelPaths,
        max_excerpt_bytes: usize,
        cancellation: &Cancellation,
    ) -> Result<RankedResults> {
        cancellation.check()?;
        self.check_cache()?;
        if !(1..=MAX_SEARCH_LIMIT).contains(&request.limit) || request.query.len() > 4096 {
            return Err(ServiceError::new(
                ErrorKind::InvalidRequest,
                "Invalid search query or limit",
            ));
        }
        if let Some(path) = &request.path {
            let directory = checked_path(self.workspace.root(), path)?
                .1
                .is_some_and(|metadata| metadata.is_dir());
            if !self.workspace.permits(path, directory) {
                return Err(denied());
            }
        }
        #[cfg(feature = "semantic-fastembed")]
        if !matches!(request.mode, Mode::Lexical) {
            self.check_model_paths(model)?;
        }
        crate::search::index::validate_search(
            &request.query,
            &request.options(),
            !matches!(request.mode, Mode::Semantic),
        )
        .map_err(|error| {
            ServiceError::with_cause(
                ErrorKind::InvalidRequest,
                "Invalid search query or path",
                error,
            )
        })?;
        let mut hits = search_local(&self.location, request, model).map_err(not_ready)?;
        cancellation.check()?;
        let visible = scoped_walk(&self.workspace, &self.walk, cancellation)?;
        let visible = collect_files(&visible.tree, Path::new(""))
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
        hits.results.retain(|hit| {
            let path = Path::new(&hit.path);
            self.workspace.permits(path, false)
                && visible.contains(path)
                && checked_path(self.workspace.root(), path)
                    .is_ok_and(|(_, metadata)| metadata.is_some_and(|meta| meta.is_file()))
        });
        let mut remaining = max_excerpt_bytes;
        for hit in &hits.results {
            remaining = remaining.checked_sub(hit.excerpt.len()).ok_or_else(|| {
                ServiceError::new(
                    ErrorKind::LimitExceeded,
                    "Ranked evidence exceeds the excerpt budget",
                )
            })?;
        }
        Ok(hits)
    }
}

fn not_ready(error: anyhow::Error) -> ServiceError {
    error.downcast::<ServiceError>().unwrap_or_else(|error| {
        ServiceError::with_cause(
            ErrorKind::NotReady,
            "Workspace index is unavailable or incomplete",
            error,
        )
        .requiring(Prerequisite::Index)
    })
}

fn index_write_error(error: anyhow::Error) -> ServiceError {
    error.downcast::<ServiceError>().unwrap_or_else(|error| {
        let busy = matches!(
            error.downcast_ref::<rusqlite::Error>(),
            Some(rusqlite::Error::SqliteFailure(failure, _))
                if matches!(failure.code, rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
        );
        if busy {
            ServiceError::with_cause(ErrorKind::Conflict, "Another workspace index writer is active", error)
        } else {
            ServiceError::with_cause(ErrorKind::Io, "Cannot synchronize workspace index", error)
        }
    })
}

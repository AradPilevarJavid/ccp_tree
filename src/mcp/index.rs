use super::{
    args, bounded, invalid, limit, relative, Cancellation, ErrorKind, Result, ServiceError,
};
use crate::{
    search::index::IndexLocation,
    services::{
        context::{read_visible_text, scoped_walk},
        policy::{checked_path, denied, open_regular, single_link, Workspace},
        retrieval::{self, IndexRequest, Mode, ModelPaths, SearchRequest, WorkspaceIndex},
        Prerequisite,
    },
    tree::collect_files,
};
#[cfg(feature = "semantic-fastembed")]
use crate::{
    search::{embedding::FastEmbedProvider, index::EmbeddingUpdate},
    services::retrieval::LocalProvider,
};
use serde_json::{json, Value};
#[cfg(feature = "semantic-fastembed")]
use std::sync::{Mutex, MutexGuard};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_DATABASE_BYTES: u64 = 256 * 1024 * 1024;

pub(super) struct Index {
    cache: PathBuf,
    scoped: WorkspaceIndex,
    cli: IndexLocation,
    model: ModelPaths,
    #[cfg(feature = "semantic-fastembed")]
    provider: Mutex<LocalProvider<'static>>,
}

impl Index {
    pub fn open(workspace: &Workspace, cache: &Path, model: ModelPaths) -> Result<Self> {
        let cache = workspace.approve_cache(cache)?;
        if workspace.root().starts_with(&cache) {
            return Err(denied());
        }
        let mut scoped = WorkspaceIndex::open(workspace.clone(), &cache, IndexRequest::default())?;
        scoped.set_write_budget(MAX_DATABASE_BYTES as i64);
        let cli =
            retrieval::resolve_local(workspace.root(), Some(&cache)).map_err(|_| not_ready())?;
        Ok(Self {
            cache,
            scoped,
            cli,
            #[cfg(feature = "semantic-fastembed")]
            provider: Mutex::new(LocalProvider::owned(model.clone())),
            model,
        })
    }

    fn check_cache(&self, location: &IndexLocation) -> Result<bool> {
        let relative = location
            .database_path()
            .strip_prefix(&self.cache)
            .map_err(|_| denied())?;
        let mut exists = false;
        let mut size = 0;
        for name in [
            "index.db",
            "index.db-wal",
            "index.db-shm",
            "index.db-journal",
        ] {
            if let Some(meta) = checked_path(&self.cache, &relative.with_file_name(name))?.1 {
                if !meta.is_file() || !single_link(&meta) {
                    return Err(denied());
                }
                exists |= name == "index.db";
                size += meta.len().min(MAX_DATABASE_BYTES + 1);
            }
        }
        if size > MAX_DATABASE_BYTES {
            return Err(limit("Index exceeds the approved database size limit"));
        }
        if exists {
            // SQLite can create shared-memory sidecars when reading a WAL database.
            // CCP uses rollback journals, so refuse WAL before SQLite opens the file.
            let mut header = [0; 20];
            if open_regular(&self.cache, relative)?
                .read_exact(&mut header)
                .is_ok()
                && &header[..16] == b"SQLite format 3\0"
                && (header[18] == 2 || header[19] == 2)
            {
                return Err(ServiceError::new(
                    ErrorKind::UnsupportedFeature,
                    "MCP requires a CCP index using SQLite rollback journaling",
                ));
            }
        }
        Ok(exists)
    }

    fn existing(&self) -> Result<(&IndexLocation, bool)> {
        let scoped = self.scoped.location();
        if self.check_cache(scoped)? {
            return Ok((scoped, true));
        }
        if self.check_cache(&self.cli)? {
            return Ok((&self.cli, false));
        }
        Err(not_ready())
    }

    pub fn status(&self, cancellation: &Cancellation) -> Result<Value> {
        let (location, scoped) = self.existing()?;
        let status = location.status().map_err(|_| not_ready())?;
        cancellation.check()?;
        #[cfg(feature = "semantic-fastembed")]
        let embedded = self.model.directory.is_some()
            && self.model.runtime.is_some()
            && location
                .embedding_status(&FastEmbedProvider::model_info())
                .is_ok();
        #[cfg(not(feature = "semantic-fastembed"))]
        let embedded = false;
        Ok(json!({
            "index_kind": if scoped { "workspace" } else { "cli" },
            "status": {
                "repository_id": status.repository_id, "files": status.file_count,
                "chunks": status.chunk_count, "schema_version": status.schema_version,
                "last_indexed_at": status.last_indexed_at, "working_tree_current": null
            },
            "lexical_available": true, "semantic_configured": embedded, "hybrid_configured": embedded
        }))
    }

    pub fn synchronize(&self, args: args::Index, cancellation: &Cancellation) -> Result<Value> {
        if args.embeddings {
            self.require_model()?;
        }
        self.check_cache(self.scoped.location())?;
        let report = self.scoped.synchronize(cancellation)?;
        let embeddings = self.synchronize_embeddings(args.embeddings, cancellation)?;
        Ok(json!({"index": report, "embeddings": embeddings}))
    }

    fn synchronize_embeddings(
        &self,
        requested: bool,
        cancellation: &Cancellation,
    ) -> Result<Option<Value>> {
        if !requested {
            return Ok(None);
        }
        #[cfg(feature = "semantic-fastembed")]
        {
            self.check_cache(self.scoped.location())?;
            let mut provider = self.provider()?;
            let report = self.scoped.embed_with_provider(
                &mut provider,
                EmbeddingUpdate::Incremental,
                cancellation,
            )?;
            Ok(Some(
                json!({"embedded": report.generated, "reused": report.reused}),
            ))
        }
        #[cfg(not(feature = "semantic-fastembed"))]
        {
            let _ = cancellation;
            Err(retrieval::unsupported())
        }
    }

    #[cfg(feature = "semantic-fastembed")]
    fn provider(&self) -> Result<MutexGuard<'_, LocalProvider<'static>>> {
        self.provider.try_lock().map_err(|_| {
            ServiceError::new(
                ErrorKind::Conflict,
                "The embedding model is busy. Retry shortly",
            )
        })
    }

    fn require_model(&self) -> Result<()> {
        #[cfg(feature = "semantic-fastembed")]
        {
            if self.model.directory.is_none() || self.model.runtime.is_none() {
                return Err(ServiceError::new(
                    ErrorKind::NotReady,
                    "Provision a model and runtime at startup",
                )
                .requiring(Prerequisite::ModelAssets));
            }
            Ok(())
        }
        #[cfg(not(feature = "semantic-fastembed"))]
        Err(retrieval::unsupported())
    }

    pub fn search(
        &self,
        workspace: &Workspace,
        args: args::Search,
        mode: Mode,
        cancellation: &Cancellation,
    ) -> Result<Value> {
        if args.query.trim().is_empty() || args.query.len() > 4096 {
            return Err(invalid(
                "Search query must be nonempty and at most 4096 bytes",
            ));
        }
        let (location, _) = self.existing()?;
        let path = args.path.as_deref().map(relative).transpose()?;
        let limit_count = bounded(args.limit, 5, 1, 10)?;
        let walk = super::walk(args::Filters::default())?;
        let visible = scoped_walk(workspace, &walk, cancellation)?;
        let visible = collect_files(&visible.tree, Path::new(""))
            .into_iter()
            .collect::<BTreeSet<_>>();
        if let Some(path) = path {
            if !workspace.permits(path, true)
                || !visible.iter().any(|entry| entry.starts_with(path))
            {
                return Err(denied());
            }
        }
        if !matches!(mode, Mode::Lexical) {
            self.require_model()?;
        }
        let request = SearchRequest {
            query: args.query,
            mode,
            path: path.map(Path::to_owned),
            limit: limit_count,
            rrf_k: 60.try_into().expect("nonzero rank constant"),
        };
        crate::search::index::validate_search(
            &request.query,
            &request.options(),
            !matches!(mode, Mode::Semantic),
        )
        .map_err(|_| invalid("Invalid search query or path filter"))?;
        let hits = self.search_saved(location, &request)?;
        let candidates = hits.results.len();
        let mut verified = BTreeMap::new();
        let mut results = Vec::new();
        for hit in hits.results {
            cancellation.check()?;
            let path = Path::new(&hit.path);
            if !visible.contains(path) || !workspace.permits(path, false) {
                continue;
            }
            let source = verified.entry(hit.path.clone()).or_insert_with(|| {
                let (source, _) = read_visible_text(workspace, &walk, path).ok()?;
                location
                    .matches_source(path, &source)
                    .ok()?
                    .then_some(source)
            });
            let Some(source) = source else { continue };
            if hit.start_line == 0 || hit.end_line < hit.start_line {
                continue;
            }
            let line_count = (hit.end_line - hit.start_line + 1) as usize;
            let mut lines = source
                .split_inclusive('\n')
                .skip(hit.start_line as usize - 1)
                .take(line_count);
            let mut excerpt = String::new();
            let mut end = hit.start_line - 1;
            for line in &mut lines {
                if excerpt.len() + line.len() > 2048 {
                    break;
                }
                excerpt.push_str(line);
                end += 1;
            }
            if excerpt.is_empty() {
                continue;
            }
            let id = ring::digest::digest(
                &ring::digest::SHA256,
                format!("{}\0{}\0{}\0{}", hit.path, hit.start_line, end, excerpt).as_bytes(),
            );
            let id: String = id
                .as_ref()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            results.push(json!({
                "id": id, "path": hit.path, "start_line": hit.start_line, "end_line": end,
                "excerpt": excerpt, "rank": hit.rank, "score": hit.score,
                "lexical_rank": hit.lexical_rank, "semantic_rank": hit.semantic_rank,
                "truncated": end < hit.end_line
            }));
        }
        Ok(json!({"mode": mode, "omitted_hits": candidates - results.len(), "results": results}))
    }

    fn search_saved(
        &self,
        location: &IndexLocation,
        request: &SearchRequest,
    ) -> Result<retrieval::RankedResults> {
        if matches!(request.mode, Mode::Lexical) {
            return retrieval::search_local(location, request, &self.model)
                .map_err(|_| not_ready());
        }
        #[cfg(feature = "semantic-fastembed")]
        {
            let mut provider = self.provider()?;
            retrieval::search_embedded(location, request, &mut *provider).map_err(|error| {
                error.downcast::<ServiceError>().unwrap_or_else(|_| {
                    ServiceError::new(
                        ErrorKind::NotReady,
                        "Complete local vectors are unavailable",
                    )
                    .requiring(Prerequisite::Index)
                })
            })
        }
        #[cfg(not(feature = "semantic-fastembed"))]
        Err(retrieval::unsupported())
    }
}

pub(super) fn not_ready() -> ServiceError {
    ServiceError::new(ErrorKind::NotReady, "An approved index is unavailable")
        .requiring(Prerequisite::Index)
}

pub(super) fn approved_model(
    root: &Path,
    path: Option<&Path>,
    directory: bool,
) -> anyhow::Result<Option<PathBuf>> {
    path.map(|path| {
        anyhow::ensure!(
            path.is_absolute(),
            "Model and runtime paths must be absolute"
        );
        let path = path
            .canonicalize()
            .map_err(|_| anyhow::anyhow!("Cannot resolve model or runtime path"))?;
        let metadata = fs::metadata(&path)
            .map_err(|_| anyhow::anyhow!("Cannot inspect model or runtime path"))?;
        anyhow::ensure!(
            !path.starts_with(root)
                && if directory {
                    metadata.is_dir() && !root.starts_with(&path)
                } else {
                    metadata.is_file()
                },
            "Provide a trusted model directory or runtime file outside the workspace"
        );
        Ok(path)
    })
    .transpose()
}

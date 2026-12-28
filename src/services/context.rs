use super::{
    policy::{checked_path, denied, open_regular, validate_relative, SecretPolicy, Workspace},
    Cancellation, ErrorKind, Result, ServiceError,
};
use crate::{
    compute_stats_with_cache, estimate_tokens,
    file::{
        apply_content_options, inspect_bytes, ContentOptions, FileInspectionCache, InspectedFile,
    },
    git::GitMetadata,
    render::{
        json::render_json_with_metadata,
        markdown::{render_markdown_with_metadata, render_structure_with_metadata},
        render_raw_with_cache, render_tree_definition_with_cache,
        xml::render_xml_with_metadata,
    },
    scan_snapshot_for_secrets_with_cache,
    secret::{candidate_kinds, SecretFinding},
    stats::ProjectStats,
    tree::{
        collect_files, insert_entry, normalize_file_type, repository_walk_builder, Snapshot,
        WalkOptions,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Markdown,
    Xml,
    Json,
    Raw,
    Structure,
    Tree { no_content: bool },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotOptions {
    pub walk: WalkOptions,
    pub content: ContentOptions,
    pub format: Format,
    pub include_tokens: bool,
    pub statistics: bool,
    pub scan_secrets: bool,
    pub max_output_bytes: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Artifact {
    pub text: String,
    pub stats: Option<ProjectStats>,
    pub warnings: Vec<SecretFinding>,
    pub omissions: Vec<Omission>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Omission {
    pub path: PathBuf,
    pub reason: OmissionReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OmissionReason {
    Binary,
    TooLarge,
    Transformed,
    Unreadable,
    CandidateSecret,
    OutputBudget,
    Unsupported,
}

#[derive(Debug, Clone, Serialize)]
pub struct EntryPage {
    pub files: Vec<PathBuf>,
    /// Exclusive cursor for the next page under the same policy and filter.
    pub next: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Source {
    pub path: PathBuf,
    pub start_line: usize,
    pub end_line: usize,
    pub text: String,
    pub has_more: bool,
    pub warnings: Vec<SecretFinding>,
}

const MAX_ENTRIES: usize = 20_000;
pub(crate) const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub(crate) const MAX_CAPTURE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_PATH_DEPTH: usize = 64;

fn invalid() -> ServiceError {
    ServiceError::new(ErrorKind::InvalidRequest, "Invalid snapshot options")
}

fn limit() -> ServiceError {
    ServiceError::new(
        ErrorKind::LimitExceeded,
        "Snapshot exceeds the requested budget",
    )
}

fn validate(options: &ContentOptions) -> Result<()> {
    if (options.head.is_some() && options.tail.is_some())
        || (options.from_end && options.max_chars.is_none())
    {
        return Err(invalid());
    }
    Ok(())
}

/// Compatibility traversal for an explicitly trusted local CLI root.
pub fn capture_local(root: &Path, filters: &WalkOptions) -> anyhow::Result<Snapshot> {
    crate::snapshot(root, filters)
}

/// Render an existing local snapshot. The caller supplies any Git metadata.
pub fn render_local(
    snapshot: &Snapshot,
    options: &SnapshotOptions,
    git: Option<&GitMetadata>,
) -> Result<Artifact> {
    validate(&options.content)?;
    render(
        snapshot,
        options,
        git,
        FileInspectionCache::new(),
        Vec::new(),
        Vec::new(),
        options.statistics,
    )
}

pub fn line_stats(snapshot: &Snapshot, max_size: u64, options: &ContentOptions) -> ProjectStats {
    crate::compute_stats_with_options(snapshot, max_size, options)
}

fn render(
    snapshot: &Snapshot,
    request: &SnapshotOptions,
    git: Option<&GitMetadata>,
    mut cache: FileInspectionCache,
    mut warnings: Vec<SecretFinding>,
    mut omissions: Vec<Omission>,
    collect_omissions: bool,
) -> Result<Artifact> {
    let SnapshotOptions {
        content,
        include_tokens,
        ..
    } = request;
    let max_size = request.walk.max_size;
    if request.scan_secrets {
        warnings.extend(scan_snapshot_for_secrets_with_cache(
            snapshot, max_size, content, &mut cache,
        ));
    }
    if collect_omissions {
        for path in collect_files(&snapshot.tree, &snapshot.root) {
            let reason = match cache.inspect(&path, max_size, content) {
                Ok(InspectedFile::Binary(_)) => OmissionReason::Binary,
                Ok(InspectedFile::TooLarge { .. }) => OmissionReason::TooLarge,
                Err(_) => OmissionReason::Unreadable,
                _ => continue,
            };
            omissions.push(Omission {
                path: path
                    .strip_prefix(&snapshot.root)
                    .unwrap_or(&path)
                    .to_owned(),
                reason,
            });
        }
    }
    let mut text = render_text(snapshot, request, git, &mut cache);
    let mut reduced = None;
    if let Some(max_bytes) = request
        .max_output_bytes
        .filter(|maximum| text.len() > *maximum)
    {
        let mut filtered = snapshot.clone();
        let mut files = collect_files(&snapshot.tree, Path::new(""));
        // Remove suffix batches and rerender complete documents with cached inspections.
        while text.len() > max_bytes {
            if files.is_empty() {
                return Err(limit());
            }
            let keep = files.len() / 2;
            for path in files.drain(keep..) {
                remove_entry(&mut filtered.tree, &path);
                omissions.push(Omission {
                    path,
                    reason: OmissionReason::OutputBudget,
                });
            }
            text = render_text(&filtered, request, git, &mut cache);
        }
        reduced = Some(filtered);
    }
    let snapshot = reduced.as_ref().unwrap_or(snapshot);
    let stats = request.statistics.then(|| {
        let mut stats = compute_stats_with_cache(snapshot, max_size, content, &mut cache);
        if *include_tokens {
            stats.estimated_tokens = estimate_tokens(&text);
        }
        stats
    });
    Ok(Artifact {
        text,
        stats,
        warnings,
        omissions,
    })
}

fn render_text(
    snapshot: &Snapshot,
    request: &SnapshotOptions,
    git: Option<&GitMetadata>,
    cache: &mut FileInspectionCache,
) -> String {
    let SnapshotOptions {
        content,
        format,
        include_tokens,
        ..
    } = request;
    let max_size = request.walk.max_size;
    match format {
        Format::Markdown => {
            render_markdown_with_metadata(snapshot, max_size, content, *include_tokens, cache, git)
        }
        Format::Xml => {
            render_xml_with_metadata(snapshot, max_size, content, *include_tokens, cache, git)
        }
        Format::Json => {
            render_json_with_metadata(snapshot, max_size, content, *include_tokens, cache, git)
        }
        Format::Structure => {
            render_structure_with_metadata(snapshot, max_size, content, *include_tokens, cache, git)
        }
        Format::Raw => render_raw_with_cache(snapshot, max_size, content, cache),
        Format::Tree { no_content } => {
            render_tree_definition_with_cache(snapshot, max_size, *no_content, content, cache)
        }
    }
}

fn check_ignore_files(dir: &Path, names: &[&str]) -> bool {
    names
        .iter()
        .all(|name| match fs::symlink_metadata(dir.join(name)) {
            Ok(meta) => {
                meta.is_file() && meta.len() <= MAX_FILE_BYTES && super::policy::single_link(&meta)
            }
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        })
}

pub(crate) fn scoped_walk(
    workspace: &Workspace,
    options: &WalkOptions,
    cancellation: &Cancellation,
) -> Result<Snapshot> {
    let root = workspace.root();
    cancellation.check()?;
    workspace.check_root()?;
    if !check_ignore_files(root, &[".gitignore", ".ignore", ".mktreeignore"]) {
        return Err(denied());
    }
    let filter = options
        .file_type
        .as_deref()
        .map(normalize_file_type)
        .transpose()
        .map_err(|_| invalid())?;
    use std::sync::{Arc, Mutex};
    let bad_directory = Arc::new(Mutex::new(None));
    let directory_error = Arc::clone(&bad_directory);
    let scope = workspace.clone();
    let mut builder = repository_walk_builder(root, options, filter.as_deref(), move |entry| {
        let Some(kind) = entry.file_type() else {
            return false;
        };
        let Ok(relative) = entry.path().strip_prefix(scope.root()) else {
            return false;
        };
        if !scope.permits(relative, kind.is_dir()) {
            return false;
        }
        if kind.is_dir() {
            if relative.components().count() >= MAX_PATH_DEPTH {
                *directory_error.lock().expect("walker state") = Some(limit());
                return false;
            }
            if checked_path(scope.root(), relative)
                .is_ok_and(|(_, metadata)| metadata.is_some_and(|metadata| metadata.is_dir()))
                && check_ignore_files(entry.path(), &[".gitignore", ".ignore"])
            {
                return true;
            }
            *directory_error.lock().expect("walker state") = Some(denied());
            return false;
        }
        kind.is_file()
    })
    .map_err(|error| {
        ServiceError::with_cause(
            ErrorKind::InvalidRequest,
            "Cannot initialize workspace traversal",
            error,
        )
    })?;
    builder
        .parents(false)
        .git_global(false)
        .git_exclude(false)
        .require_git(false)
        .threads(1);
    let entries = Mutex::new((0, BTreeMap::new()));
    let failure = Mutex::new(None);
    // This visitor prunes rejected directories before loading their ignore rules.
    builder.build_parallel().run(|| {
        let filter = &filter;
        let entries = &entries;
        let failure = &failure;
        Box::new(move |entry| {
            use ignore::WalkState;
            let visit = || -> Result<()> {
                cancellation.check()?;
                let entry = entry.map_err(|error| {
                    ServiceError::with_cause(ErrorKind::Io, "Cannot traverse workspace", error)
                })?;
                if let Some(error) = entry.error() {
                    return Err(ServiceError::with_cause(
                        ErrorKind::Io,
                        "Cannot load workspace ignore rules",
                        error.clone(),
                    ));
                }
                let relative = entry.path().strip_prefix(root).map_err(|_| denied())?;
                if relative.as_os_str().is_empty() {
                    return Ok(());
                }
                let mut entries = entries.lock().expect("walker state");
                entries.0 += 1;
                if entries.0 >= MAX_ENTRIES {
                    return Err(limit());
                }
                let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
                if !workspace.permits(relative, is_dir) {
                    return Ok(());
                }
                if let Some(ext) = filter {
                    if is_dir
                        || !relative
                            .extension()
                            .and_then(|suffix| suffix.to_str())
                            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(ext))
                    {
                        return Ok(());
                    }
                }
                if relative.components().count() > MAX_PATH_DEPTH {
                    return Err(limit());
                }
                let names = relative
                    .components()
                    .map(|name| name.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>();
                insert_entry(&mut entries.1, &names, is_dir);
                Ok(())
            };
            match visit() {
                Ok(()) => WalkState::Continue,
                Err(error) => {
                    *failure.lock().expect("walker state") = Some(error);
                    WalkState::Quit
                }
            }
        })
    });
    if let Some(error) = failure
        .into_inner()
        .expect("walker state")
        .or_else(|| bad_directory.lock().expect("walker state").take())
    {
        return Err(error);
    }
    workspace.check_root()?;
    let (_, tree) = entries.into_inner().expect("walker state");
    Ok(Snapshot {
        root: root.to_owned(),
        tree,
    })
}

pub(crate) fn scoped_inspection(
    workspace: &Workspace,
    relative: &Path,
    max: u64,
) -> Result<(InspectedFile, u64)> {
    workspace.check_root()?;
    let path = workspace.root().join(relative);
    let file = open_regular(workspace.root(), relative)?;
    let opened = file.metadata().map_err(|error| {
        ServiceError::with_cause(ErrorKind::Io, "Cannot inspect workspace file", error)
    })?;
    if !super::policy::single_link(&opened) {
        return Err(denied());
    }
    if opened.len() > max {
        return Err(limit());
    }
    let mut bytes = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| {
            ServiceError::with_cause(ErrorKind::Io, "Cannot read workspace file", error)
        })?;
    if bytes.len() as u64 > max {
        return Err(limit());
    }
    Ok((
        inspect_bytes(&path, bytes, opened.len(), &ContentOptions::default()),
        opened.len(),
    ))
}

pub(crate) fn filter_text(
    path: &Path,
    text: &str,
    policy: SecretPolicy,
) -> (Option<String>, Vec<SecretFinding>) {
    let mut warnings = Vec::new();
    let mut out = String::new();
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let count = warnings.len();
        warnings.extend(candidate_kinds(line).map(|kind| SecretFinding {
            path: path.to_owned(),
            line: index + 1,
            kind,
        }));
        if warnings.len() == count {
            out.push_str(line);
        } else {
            out.push_str("[redacted]");
            if line.ends_with('\n') {
                out.push('\n');
            }
        }
    }
    if warnings.iter().any(|finding| finding.kind == "private key")
        || (!warnings.is_empty() && matches!(policy, SecretPolicy::Block))
    {
        (None, warnings)
    } else {
        (Some(out), warnings)
    }
}

fn remove_entry(tree: &mut BTreeMap<String, crate::Entry>, relative: &Path) {
    let names: Vec<_> = relative.iter().filter_map(|name| name.to_str()).collect();
    let Some((file, parents)) = names.split_last() else {
        return;
    };
    let mut level = tree;
    for parent in parents {
        let Some(entry) = level.get_mut(*parent) else {
            return;
        };
        level = &mut entry.children;
    }
    level.remove(*file);
}

pub fn snapshot(
    workspace: &Workspace,
    options: &SnapshotOptions,
    cancellation: &Cancellation,
) -> Result<Artifact> {
    validate(&options.content)?;
    let mut request = options.clone();
    request.scan_secrets = false;
    request.walk.max_size = request.walk.max_size.min(MAX_FILE_BYTES);
    request.max_output_bytes = Some(
        request
            .max_output_bytes
            .unwrap_or(MAX_CAPTURE_BYTES as usize)
            .min(MAX_CAPTURE_BYTES as usize),
    );
    let Captured {
        snapshot,
        cache,
        warnings,
        omissions,
    } = capture_scoped(workspace, &request.walk, &request.content, cancellation)?;
    let artifact = render(&snapshot, &request, None, cache, warnings, omissions, false)?;
    cancellation.check()?;
    Ok(artifact)
}

pub(crate) struct Captured {
    pub snapshot: Snapshot,
    pub cache: FileInspectionCache,
    pub warnings: Vec<SecretFinding>,
    pub omissions: Vec<Omission>,
}

pub(crate) fn capture_scoped(
    workspace: &Workspace,
    walk: &WalkOptions,
    content: &ContentOptions,
    cancellation: &Cancellation,
) -> Result<Captured> {
    validate(content)?;
    let max_size = walk.max_size.min(MAX_FILE_BYTES);
    let mut snapshot = scoped_walk(workspace, walk, cancellation)?;
    let mut cache = FileInspectionCache::new();
    let mut warnings = Vec::new();
    let mut omissions = Vec::new();
    let mut total: u64 = 0;
    for path in collect_files(&snapshot.tree, &snapshot.root) {
        cancellation.check()?;
        let relative = path.strip_prefix(&snapshot.root).map_err(|_| denied())?;
        // Notebook renderers interpret JSON escapes and concatenate source fields.
        // Treat notebooks as omitted in restricted exports.
        let reason = if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ipynb"))
        {
            OmissionReason::Unsupported
        } else {
            match scoped_inspection(workspace, relative, max_size) {
                Ok((InspectedFile::Text(text), size)) => {
                    total = total.saturating_add(size.max(text.len() as u64));
                    if total > MAX_CAPTURE_BYTES {
                        return Err(limit());
                    }
                    let (text, findings) = filter_text(relative, &text, workspace.secret_policy());
                    warnings.extend(findings);
                    if let Some(text) = text {
                        let len = text.len();
                        let transformed = apply_content_options(text, content);
                        if transformed.len() != len {
                            omissions.push(Omission {
                                path: relative.to_owned(),
                                reason: OmissionReason::Transformed,
                            });
                        }
                        cache.insert_inspection(
                            &path,
                            max_size,
                            content,
                            InspectedFile::Text(transformed),
                            size,
                        );
                        continue;
                    }
                    OmissionReason::CandidateSecret
                }
                Ok(_) => OmissionReason::Binary,
                Err(error) if error.kind == ErrorKind::LimitExceeded => OmissionReason::TooLarge,
                Err(_) => OmissionReason::Unreadable,
            }
        };
        omissions.push(Omission {
            path: relative.to_owned(),
            reason,
        });
        remove_entry(&mut snapshot.tree, relative);
    }
    cancellation.check()?;
    Ok(Captured {
        snapshot,
        cache,
        warnings,
        omissions,
    })
}

pub fn list(
    workspace: &Workspace,
    options: &WalkOptions,
    directory: Option<&Path>,
    after: Option<&Path>,
    limit_count: usize,
    cancellation: &Cancellation,
) -> Result<EntryPage> {
    if !(1..=1_000).contains(&limit_count) {
        return Err(invalid());
    }
    for path in [directory, after].into_iter().flatten() {
        validate_relative(path)?;
    }
    if let Some(directory) = directory {
        if !workspace.permits(directory, true)
            || !checked_path(workspace.root(), directory)?
                .1
                .is_some_and(|metadata| metadata.is_dir())
        {
            return Err(denied());
        }
    }
    let snapshot = scoped_walk(workspace, options, cancellation)?;
    let mut files = collect_files(&snapshot.tree, Path::new(""))
        .into_iter()
        .filter(|path| directory.is_none_or(|directory| path.starts_with(directory)))
        .filter(|path| after.is_none_or(|after| path.as_path() > after))
        .collect::<Vec<_>>();
    files.sort();
    let next = (files.len() > limit_count).then(|| files[limit_count - 1].clone());
    files.truncate(limit_count);
    Ok(EntryPage { files, next })
}

pub fn read(
    workspace: &Workspace,
    options: &WalkOptions,
    path: &Path,
    start_line: usize,
    end_line: usize,
    max_bytes: usize,
    cancellation: &Cancellation,
) -> Result<Source> {
    validate_relative(path)?;
    if start_line == 0 || end_line < start_line || end_line - start_line >= 1_000 || max_bytes == 0
    {
        return Err(invalid());
    }
    if !workspace.permits(path, false)
        || path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ipynb"))
    {
        return Err(denied());
    }
    let snapshot = scoped_walk(workspace, options, cancellation)?;
    if !collect_files(&snapshot.tree, Path::new(""))
        .iter()
        .any(|file| file == path)
    {
        return Err(denied());
    }
    let (text, warnings) = read_visible_text(workspace, options, path)?;
    cancellation.check()?;
    let mut lines = text.split_inclusive('\n').skip(start_line - 1).peekable();
    if lines.peek().is_none() {
        return Err(invalid());
    }
    let mut source = String::new();
    let mut last = start_line - 1;
    while last < end_line {
        let Some(line) = lines.next() else {
            break;
        };
        if source.len() + line.len() > max_bytes {
            return Err(limit());
        }
        source.push_str(line);
        last += 1;
    }
    Ok(Source {
        path: path.to_owned(),
        start_line,
        end_line: last,
        text: source,
        has_more: lines.next().is_some(),
        warnings,
    })
}

/// Read a file already admitted by the scoped walk and inspect its full text
/// before returning any excerpt.
pub(crate) fn read_visible_text(
    workspace: &Workspace,
    options: &WalkOptions,
    path: &Path,
) -> Result<(String, Vec<SecretFinding>)> {
    let (InspectedFile::Text(text), _) =
        scoped_inspection(workspace, path, options.max_size.min(MAX_FILE_BYTES))?
    else {
        return Err(ServiceError::new(
            ErrorKind::InvalidRequest,
            "Workspace file is not text",
        ));
    };
    let (filtered, warnings) = filter_text(path, &text, workspace.secret_policy());
    let text = filtered.ok_or_else(|| {
        ServiceError::new(
            ErrorKind::DeniedPath,
            "Source contains candidates for credentials",
        )
    })?;
    Ok((text, warnings))
}

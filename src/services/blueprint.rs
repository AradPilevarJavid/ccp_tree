//! Pure blueprint validation and explicit, non-destructive scaffold plans.

use super::{
    context::{capture_scoped, scoped_walk, Omission, OmissionReason, MAX_FILE_BYTES},
    policy::{
        approved_directory, checked_path, denied, open_regular, validate_relative, Workspace,
    },
    Cancellation, ErrorKind, Result, ServiceError,
};
use crate::{
    file::{ContentOptions, InspectedFile},
    parser::{parse_with_spans, Span, TreeNode},
    secret::SecretFinding,
    tree::{Entry, WalkOptions},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_DEPTH: usize = 64;
pub(crate) const MAX_ENTRIES: usize = 10_000;
pub(crate) const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum Content {
    Directory,
    Empty,
    Text(String),
    OmittedBinary,
    OmittedOversized,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub path: PathBuf,
    pub content: Content,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blueprint {
    pub nodes: Vec<Node>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticKind {
    Syntax,
    InvalidName,
    DuplicatePath,
    CaseCollision,
    MissingParent,
    FileAsParent,
    UnsupportedPlaceholder,
    LimitExceeded,
}

#[derive(Debug, Clone, Serialize)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub line: Option<usize>,
    pub path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Validation {
    pub case_sensitive: bool,
}

impl Default for Validation {
    fn default() -> Self {
        Self {
            case_sensitive: !cfg!(any(windows, target_os = "macos")),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Parsed {
    pub model: Option<Blueprint>,
    pub diagnostics: Vec<Diagnostic>,
}

pub fn parse(text: &str, validation: Validation) -> Parsed {
    if text.len() > MAX_BYTES {
        return parse_error(DiagnosticKind::LimitExceeded, None);
    }
    let (tree, spans) = match parse_with_spans(text, MAX_DEPTH, MAX_ENTRIES) {
        Ok(result) => result,
        Err(failure) => {
            return parse_error(
                if failure.limit {
                    DiagnosticKind::LimitExceeded
                } else {
                    DiagnosticKind::Syntax
                },
                Some(failure.line),
            )
        }
    };
    let mut model = Blueprint::default();
    let mut diagnostics = Vec::new();
    let mut lines = Vec::new();
    flatten(
        &tree,
        Path::new(""),
        &mut spans.into_iter(),
        &mut model,
        &mut lines,
        &mut diagnostics,
    );
    diagnostics.extend(validate_with_lines(&model, validation, &lines));
    Parsed {
        model: diagnostics.is_empty().then_some(model),
        diagnostics,
    }
}

#[derive(Debug, Serialize)]
pub struct Reversed {
    pub blueprint: Parsed,
    pub omissions: Vec<Omission>,
    pub warnings: Vec<SecretFinding>,
}

/// Build a blueprint directly from approved, filtered source. Binary and
/// oversized entries remain identifiable, with no fabricated file contents.
pub fn reverse(
    workspace: &Workspace,
    filters: &WalkOptions,
    include_content: bool,
    validation: Validation,
    cancellation: &Cancellation,
) -> Result<Reversed> {
    let mut model = Blueprint::default();
    let mut omissions = Vec::new();
    let mut warnings = Vec::new();
    if include_content {
        let options = ContentOptions::default();
        let mut captured = capture_scoped(workspace, filters, &options, cancellation)?;
        let root = &captured.snapshot.root;
        let max_size = filters.max_size.min(MAX_FILE_BYTES);
        append_entries(
            &captured.snapshot.tree,
            Path::new(""),
            &mut model,
            &mut |path| {
                let size = max_size;
                match captured.cache.inspect(&root.join(path), size, &options) {
                    Ok(InspectedFile::Text(text)) if !text.is_empty() => {
                        Content::Text(text.replace("\r\n", "\n"))
                    }
                    _ => Content::Empty,
                }
            },
        );
        for omitted in &captured.omissions {
            let content = match omitted.reason {
                OmissionReason::Binary => Content::OmittedBinary,
                OmissionReason::TooLarge => Content::OmittedOversized,
                _ => continue,
            };
            model.nodes.push(Node {
                path: omitted.path.clone(),
                content,
            });
        }
        omissions = captured.omissions;
        warnings = captured.warnings;
    } else {
        let snapshot = scoped_walk(workspace, filters, cancellation)?;
        append_entries(&snapshot.tree, Path::new(""), &mut model, &mut |_| {
            Content::Empty
        });
    }
    cancellation.check()?;
    model
        .nodes
        .sort_by(|left, right| left.path.cmp(&right.path));
    let diagnostics = validate(&model, validation);
    let blueprint = Parsed {
        model: diagnostics.is_empty().then_some(model),
        diagnostics,
    };
    Ok(Reversed {
        blueprint,
        omissions,
        warnings,
    })
}

fn append_entries(
    entries: &BTreeMap<String, Entry>,
    parent: &Path,
    model: &mut Blueprint,
    file_content: &mut impl FnMut(&Path) -> Content,
) {
    for entry in entries.values() {
        let path = parent.join(&entry.name);
        let content = if entry.is_dir {
            Content::Directory
        } else {
            file_content(&path)
        };
        model.nodes.push(Node {
            path: path.clone(),
            content,
        });
        if entry.is_dir {
            append_entries(&entry.children, &path, model, file_content);
        }
    }
}

fn parse_error(kind: DiagnosticKind, line: Option<usize>) -> Parsed {
    Parsed {
        model: None,
        diagnostics: vec![Diagnostic {
            kind,
            line,
            path: None,
        }],
    }
}

fn flatten(
    tree: &[TreeNode],
    parent: &Path,
    spans: &mut impl Iterator<Item = Span>,
    model: &mut Blueprint,
    lines: &mut Vec<usize>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for node in tree {
        let span = spans.next().expect("parsed node has source span");
        let path = parent.join(&node.name);
        let content = match (node.is_dir, node.content.as_deref(), span.multiline) {
            (true, None, _) => Content::Directory,
            (true, Some(_), _) => {
                diagnostics.push(Diagnostic {
                    kind: DiagnosticKind::Syntax,
                    line: Some(span.line),
                    path: None,
                });
                Content::Directory
            }
            (_, None | Some(""), _) => Content::Empty,
            (_, Some(text), false) if text.starts_with("<binary file; ") && text.ends_with('>') => {
                Content::OmittedBinary
            }
            (_, Some(text), false)
                if text.starts_with("<file too large; ") && text.ends_with('>') =>
            {
                Content::OmittedOversized
            }
            (_, Some(text), false) if text.starts_with("<error: ") && text.ends_with('>') => {
                diagnostics.push(Diagnostic {
                    kind: DiagnosticKind::UnsupportedPlaceholder,
                    line: Some(span.line),
                    path: Some(path.clone()),
                });
                Content::Empty
            }
            (_, Some(text), _) => Content::Text(text.to_owned()),
        };
        if !valid_name(&node.name) {
            diagnostics.push(Diagnostic {
                kind: DiagnosticKind::InvalidName,
                line: Some(span.line),
                path: None,
            });
        }
        model.nodes.push(Node {
            path: path.clone(),
            content,
        });
        lines.push(span.line);
        flatten(&node.children, &path, spans, model, lines, diagnostics);
    }
}

fn valid_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|digit| {
                matches!(
                    digit,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
    !name.is_empty()
        && name.len() <= 255
        && name == name.trim()
        && !name.starts_with('#')
        && !name.ends_with('.')
        && !name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        && !name.chars().any(char::is_control)
        && !reserved
}

pub(crate) fn valid_path(path: &Path) -> bool {
    validate_relative(path).is_ok()
        && path.components().count() <= MAX_DEPTH
        && path
            .iter()
            .all(|name| name.to_str().is_some_and(valid_name))
}

pub fn validate(model: &Blueprint, validation: Validation) -> Vec<Diagnostic> {
    validate_with_lines(model, validation, &[])
}

fn validate_with_lines(
    model: &Blueprint,
    validation: Validation,
    lines: &[usize],
) -> Vec<Diagnostic> {
    if model.nodes.len() > MAX_ENTRIES {
        return vec![Diagnostic {
            kind: DiagnosticKind::LimitExceeded,
            line: None,
            path: None,
        }];
    }
    let mut paths = BTreeMap::new();
    let mut folded = BTreeSet::new();
    let mut bytes: usize = 0;
    let mut issues = Vec::new();
    for (index, node) in model.nodes.iter().enumerate() {
        let line = lines.get(index).copied();
        let emit = |kind| Diagnostic {
            kind,
            line,
            path: Some(node.path.clone()),
        };
        if !valid_path(&node.path) {
            issues.push(Diagnostic {
                kind: DiagnosticKind::InvalidName,
                line,
                path: None,
            });
            continue;
        }
        let directory = node.content == Content::Directory;
        if paths.insert(&node.path, directory).is_some() {
            issues.push(emit(DiagnosticKind::DuplicatePath));
        } else if !validation.case_sensitive
            && !folded.insert(node.path.to_string_lossy().to_lowercase())
        {
            issues.push(emit(DiagnosticKind::CaseCollision));
        }
        bytes = bytes.saturating_add(node.path.as_os_str().len());
        if let Content::Text(text) = &node.content {
            bytes = bytes.saturating_add(text.len());
            if text.contains('\r') || text.contains('\0') {
                issues.push(emit(DiagnosticKind::UnsupportedPlaceholder));
            }
        }
    }
    for (index, node) in model.nodes.iter().enumerate() {
        if let Some(parent) = node
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty() && valid_path(path))
        {
            let kind = match paths.get(&parent.to_owned()) {
                Some(true) => continue,
                Some(false) => DiagnosticKind::FileAsParent,
                None => DiagnosticKind::MissingParent,
            };
            issues.push(Diagnostic {
                kind,
                line: lines.get(index).copied(),
                path: Some(node.path.clone()),
            });
        }
    }
    if bytes > MAX_BYTES {
        issues.push(Diagnostic {
            kind: DiagnosticKind::LimitExceeded,
            line: None,
            path: None,
        });
    }
    issues
}

fn invalid() -> ServiceError {
    ServiceError::new(ErrorKind::InvalidRequest, "Blueprint validation failed")
}
fn stale() -> ServiceError {
    ServiceError::new(
        ErrorKind::Conflict,
        "Scaffold plan conflicts with the destination or has changed",
    )
}

pub fn serialize(model: &Blueprint, validation: Validation) -> Result<String> {
    if !validate(model, validation).is_empty() {
        return Err(invalid());
    }
    let mut nodes = model.nodes.iter().collect::<Vec<_>>();
    nodes.sort_by(|left, right| left.path.cmp(&right.path));
    let mut output = String::new();
    for node in nodes {
        let indent = "  ".repeat(node.path.components().count() - 1);
        let name = node
            .path
            .file_name()
            .expect("validated name")
            .to_string_lossy();
        output.push_str(&indent);
        output.push_str(&name);
        match &node.content {
            Content::Directory => output.push_str("/\n"),
            Content::Empty => output.push('\n'),
            Content::OmittedBinary => output.push_str(": <binary file; content omitted>\n"),
            Content::OmittedOversized => output.push_str(": <file too large; content omitted>\n"),
            Content::Text(text) => {
                // Literal blocks preserve whitespace and distinguish text from metadata.
                output.push_str(":|\n");
                for line in text.split('\n') {
                    output.push_str(&indent);
                    output.push_str("  ");
                    output.push_str(line);
                    output.push('\n');
                }
            }
        }
        if output.len() > MAX_BYTES {
            return Err(ServiceError::new(
                ErrorKind::LimitExceeded,
                "Serialized blueprint exceeds its byte limit",
            ));
        }
    }
    Ok(output)
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Overwrite {
    #[default]
    Reject,
    Skip,
    ReplaceFiles,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    CreateDirectory,
    CreateFile,
    OverwriteFile,
    KeepDirectory,
    SkipExisting,
    SkipOmitted,
    Conflict,
}

#[derive(Debug, Clone, Serialize)]
pub struct Change {
    pub path: PathBuf,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
enum State {
    Missing,
    Directory(DirectoryState),
    File([u8; 32]),
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct DirectoryState {
    #[cfg(unix)]
    inode: (u64, u64),
    modified: Option<std::time::SystemTime>,
}

impl From<&fs::Metadata> for DirectoryState {
    fn from(metadata: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Self {
            #[cfg(unix)]
            inode: (metadata.dev(), metadata.ino()),
            modified: metadata.modified().ok(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Plan {
    id: String,
    changes: Vec<Change>,
    #[serde(skip)]
    root: PathBuf,
    #[serde(skip)]
    root_state: DirectoryState,
    #[serde(skip)]
    operations: Vec<Operation>,
}

impl Plan {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes
    }
}

#[derive(Debug)]
struct Operation {
    change: Change,
    state: State,
    text: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ApplyReport {
    pub applied: Vec<Change>,
    pub remaining: Vec<Change>,
    pub error: Option<ErrorKind>,
}

fn fingerprint(root: &Path, path: &Path, budget: &mut usize) -> Result<State> {
    let (_, metadata) = match checked_path(root, path) {
        Ok(result) => result,
        Err(error) if matches!(error.kind, ErrorKind::DeniedPath | ErrorKind::Conflict) => {
            return Ok(State::Blocked)
        }
        Err(error) => return Err(error),
    };
    let Some(metadata) = metadata else {
        return Ok(State::Missing);
    };
    if metadata.is_dir() {
        return Ok(State::Directory((&metadata).into()));
    }
    let limit = (MAX_BYTES as u64).min(*budget as u64);
    if metadata.len() > limit {
        return Err(ServiceError::new(
            ErrorKind::LimitExceeded,
            "Scaffold destination inspection exceeds its byte limit",
        ));
    }
    let file = open_regular(root, path)?;
    let mut data = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut data)
        .map_err(io_error)?;
    *budget = budget.checked_sub(data.len()).ok_or_else(|| {
        ServiceError::new(
            ErrorKind::LimitExceeded,
            "Scaffold destination inspection exceeds its byte limit",
        )
    })?;
    Ok(State::File(hash(&data)))
}

fn hash(data: &[u8]) -> [u8; 32] {
    let mut bytes = [0; 32];
    bytes.copy_from_slice(ring::digest::digest(&ring::digest::SHA256, data).as_ref());
    bytes
}

fn directory_state(root: &Path) -> Result<DirectoryState> {
    let metadata = fs::symlink_metadata(root).map_err(io_error)?;
    if !metadata.is_dir() || root.canonicalize().ok().as_deref() != Some(root) {
        return Err(denied());
    }
    Ok((&metadata).into())
}

fn io_error(error: std::io::Error) -> ServiceError {
    let kind = if error.kind() == std::io::ErrorKind::PermissionDenied {
        ErrorKind::DeniedPath
    } else {
        ErrorKind::Io
    };
    ServiceError::with_cause(kind, "Scaffold filesystem operation failed", error)
}

/// Preview relative to an approved directory. A new target can be selected
/// with `prefix`. Its missing directories are part of the displayed plan.
pub fn plan(
    root: &Path,
    prefix: Option<&Path>,
    model: &Blueprint,
    overwrite: Overwrite,
    cancellation: &Cancellation,
) -> Result<Plan> {
    cancellation.check()?;
    if !validate(model, Validation::default()).is_empty() {
        return Err(invalid());
    }
    let root = approved_directory(root)?;
    let root_state = directory_state(&root)?;
    let mut nodes = BTreeMap::new();
    if let Some(prefix) = prefix {
        if !valid_path(prefix) {
            return Err(denied());
        }
        for path in prefix
            .ancestors()
            .take_while(|path| !path.as_os_str().is_empty())
        {
            nodes.insert(path.to_owned(), Content::Directory);
        }
    }
    for node in &model.nodes {
        let path = prefix.map_or_else(|| node.path.clone(), |prefix| prefix.join(&node.path));
        if !valid_path(&path) {
            return Err(invalid());
        }
        nodes.insert(path, node.content.clone());
    }
    let mut operations = Vec::new();
    let mut budget = MAX_BYTES;
    for (path, content) in nodes {
        cancellation.check()?;
        let state = fingerprint(&root, &path, &mut budget)?;
        let action = match (&content, &state) {
            (_, State::Blocked) => Action::Conflict,
            (Content::Directory, State::Missing) => Action::CreateDirectory,
            (Content::Directory, State::Directory(_)) => Action::KeepDirectory,
            (Content::Directory, State::File(_)) => Action::Conflict,
            (Content::OmittedBinary | Content::OmittedOversized, _) => Action::SkipOmitted,
            (_, State::Missing) => Action::CreateFile,
            (_, State::Directory(_)) => Action::Conflict,
            (_, State::File(_)) => match overwrite {
                Overwrite::Reject => Action::Conflict,
                Overwrite::Skip => Action::SkipExisting,
                Overwrite::ReplaceFiles => Action::OverwriteFile,
            },
        };
        let text = match content {
            Content::Text(text) => Some(text),
            Content::Empty => Some(String::new()),
            _ => None,
        };
        operations.push(Operation {
            change: Change { path, action },
            state,
            text,
        });
    }
    let changes = operations
        .iter()
        .map(|operation| operation.change.clone())
        .collect::<Vec<_>>();
    let root_bytes = root.as_os_str().as_encoded_bytes();
    let data = serde_json::to_vec(&(
        root_bytes,
        &root_state,
        operations
            .iter()
            .map(|o| (&o.change, &o.state, &o.text))
            .collect::<Vec<_>>(),
    ))
    .map_err(|error| {
        ServiceError::with_cause(
            ErrorKind::InvalidRequest,
            "Cannot encode scaffold plan",
            error,
        )
    })?;
    let id = hash(&data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(Plan {
        id,
        changes,
        root,
        root_state,
        operations,
    })
}

/// Compare the reviewed plan ID, then revalidate all targets before writing.
/// Each file is committed independently. A report records partial work if
/// the filesystem changes or an I/O error occurs during application.
pub fn apply(plan: &Plan, confirmed_id: &str, cancellation: &Cancellation) -> Result<ApplyReport> {
    apply_with_progress(plan, confirmed_id, cancellation, |_| {})
}

pub fn apply_with_progress(
    plan: &Plan,
    confirmed_id: &str,
    cancellation: &Cancellation,
    mut progress: impl FnMut(&Change),
) -> Result<ApplyReport> {
    cancellation.check()?;
    if confirmed_id != plan.id
        || plan
            .operations
            .iter()
            .any(|operation| operation.change.action == Action::Conflict)
    {
        return Err(stale());
    }
    if directory_state(&plan.root)? != plan.root_state {
        return Err(stale());
    }
    let mut budget = MAX_BYTES;
    for operation in &plan.operations {
        cancellation.check()?;
        if fingerprint(&plan.root, &operation.change.path, &mut budget)? != operation.state {
            return Err(stale());
        }
    }
    let mut applied = Vec::new();
    for (index, operation) in plan.operations.iter().enumerate() {
        if let Err(error) = cancellation
            .check()
            .and_then(|()| apply_one(plan, operation))
        {
            return Ok(ApplyReport {
                applied,
                remaining: plan.operations[index..]
                    .iter()
                    .map(|operation| operation.change.clone())
                    .collect(),
                error: Some(error.kind),
            });
        }
        applied.push(operation.change.clone());
        progress(&operation.change);
    }
    Ok(ApplyReport {
        applied,
        remaining: Vec::new(),
        error: None,
    })
}

fn apply_one(plan: &Plan, operation: &Operation) -> Result<()> {
    let root = plan.root.as_path();
    let change = &operation.change;
    if !matches!(
        change.action,
        Action::CreateDirectory | Action::CreateFile | Action::OverwriteFile
    ) {
        return Ok(());
    }
    let current_root = directory_state(root)?;
    #[cfg(unix)]
    if current_root.inode != plan.root_state.inode {
        return Err(stale());
    }
    #[cfg(not(unix))]
    let _ = current_root;
    let mut budget = MAX_BYTES;
    if fingerprint(root, &change.path, &mut budget)? != operation.state {
        return Err(stale());
    }
    let path = root.join(&change.path);
    if change.action == Action::CreateDirectory {
        return fs::create_dir(path).map_err(io_error);
    }
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().expect("planned path has a parent"))
            .map_err(io_error)?;
    file.write_all(operation.text.as_deref().unwrap_or_default().as_bytes())
        .map_err(io_error)?;
    file.as_file().sync_all().map_err(io_error)?;
    budget = MAX_BYTES;
    if fingerprint(root, &change.path, &mut budget)? != operation.state {
        return Err(stale());
    }
    if change.action == Action::OverwriteFile {
        file.persist(path).map_err(|error| io_error(error.error))?;
    } else {
        file.persist_noclobber(path)
            .map_err(|error| io_error(error.error))?;
    }
    Ok(())
}

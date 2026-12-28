//! Private Linux workspaces for editing a blueprint with ordinary file operations.
mod files;

use crate::services::blueprint::{
    self, Blueprint, Content, Diagnostic, Node, Validation, MAX_BYTES, MAX_ENTRIES,
};
use anyhow::{bail, ensure, Context, Result};
use files::{Item, Source, Workspace};
use ring::digest;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{DirBuilder, OpenOptions, Permissions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tempfile::TempDir;

const VALIDATION: Validation = Validation {
    case_sensitive: false,
};
const MARKER: &[u8] = b"\0CCP-EDIT-1:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Linked,
    WithContent,
    StructureOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Removed,
    Modified,
    LinkedContent,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    pub kind: ChangeKind,
    /// The original location of a recognized placeholder.
    pub original: Option<PathBuf>,
}

#[derive(Debug)]
pub struct Preview {
    revision: digest::Digest,
    session_id: String,
    text: String,
    changes: Vec<Change>,
    missing_identities: Vec<PathBuf>,
    drops_content: bool,
}

impl Preview {
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    pub fn ambiguous(&self) -> bool {
        !self.missing_identities.is_empty()
    }

    pub fn missing_identities(&self) -> &[PathBuf] {
        &self.missing_identities
    }

    pub fn drops_content(&self) -> bool {
        self.drops_content
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Approval {
    pub replace_missing: bool,
    pub discard_content: bool,
}

pub struct Session {
    source: Source,
    original: BTreeMap<PathBuf, Content>,
    original_text: String,
    markers: BTreeMap<Vec<u8>, PathBuf>,
    id: String,
    mode: Mode,
    workspace: Workspace,
    _private: TempDir,
}

impl Session {
    pub fn open(path: &Path, mode: Mode) -> Result<Self> {
        let (source, bytes) = Source::open(path)?;
        let original_text = String::from_utf8(bytes).context("Blueprint must be UTF-8")?;
        let parsed = blueprint::parse(&original_text, VALIDATION);
        let model = parsed
            .model
            .ok_or_else(|| diagnostics(&parsed.diagnostics))?;
        let original: BTreeMap<_, _> = model
            .nodes
            .into_iter()
            .map(|node| (node.path, node.content))
            .collect();
        let private = tempfile::Builder::new()
            .prefix("ccp-edit-")
            .permissions(Permissions::from_mode(0o700))
            .tempdir()?;
        let work = private.path().canonicalize()?.join("workspace");
        mkdir(&work)?;
        let workspace = Workspace::open(work)?;
        let id = files::random_id()?;
        let mut markers = BTreeMap::new();
        for (index, (path, content)) in original.iter().enumerate() {
            let target = workspace.path.join(path);
            if content == &Content::Directory {
                mkdir(&target)?;
                continue;
            }
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(target)?;
            match (mode, content) {
                (Mode::StructureOnly, _) | (Mode::WithContent, Content::Empty) => {}
                (Mode::WithContent, Content::Text(text)) => file.write_all(text.as_bytes())?,
                _ => {
                    let mut marker = MARKER.to_vec();
                    marker.extend_from_slice(format!("{id}:{index}\n").as_bytes());
                    file.write_all(&marker)?;
                    markers.insert(marker, path.clone());
                }
            }
        }
        Ok(Self {
            source,
            original,
            original_text,
            markers,
            id,
            mode,
            workspace,
            _private: private,
        })
    }

    pub fn workspace(&self) -> &Path {
        &self.workspace.path
    }

    pub fn preview(&self) -> Result<Preview> {
        let items = self
            .workspace
            .scan()
            .context("Cannot inspect the editable workspace")?;
        let revision = revision(&items);
        let mut proposed = BTreeMap::new();
        let mut origins = BTreeMap::new();
        let mut present = BTreeSet::new();
        let mut unlinked = false;
        for (path, item) in items {
            let content = match item {
                Item::Directory => Content::Directory,
                Item::File(_) if self.mode == Mode::StructureOnly => Content::Empty,
                Item::File(bytes) => {
                    if let Some(origin) = self.markers.get(&bytes) {
                        present.insert(origin);
                        if origin != &path {
                            origins.insert(path.clone(), origin.clone());
                        }
                        self.original[origin].clone()
                    } else {
                        ensure!(
                            !bytes.starts_with(MARKER),
                            "A placeholder is damaged or belongs to another session. Restore it or remove it before previewing"
                        );
                        let new_content = file_content(bytes, &path)?;
                        unlinked |= self.mode == Mode::Linked
                            || self.original.get(&path) != Some(&new_content);
                        new_content
                    }
                }
            };
            proposed.insert(path, content);
        }
        let missing_identities = if unlinked || !origins.is_empty() {
            self.markers
                .values()
                .filter(|path| !present.contains(path))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let drops_content = self.mode == Mode::StructureOnly
            && self
                .original
                .values()
                .any(|content| !matches!(content, Content::Directory | Content::Empty));
        let changes = changes(&self.original, &proposed, &origins);
        let model = Blueprint {
            nodes: proposed
                .into_iter()
                .map(|(path, content)| Node { path, content })
                .collect(),
        };
        let issues = blueprint::validate(&model, VALIDATION);
        ensure!(issues.is_empty(), "{}", diagnostics(&issues));
        let text = if changes.is_empty() {
            self.original_text.clone()
        } else {
            let text = blueprint::serialize(&model, VALIDATION)?;
            let rendered = blueprint::parse(&text, VALIDATION);
            ensure!(
                rendered.model.as_ref() == Some(&model),
                "The staged tree cannot round-trip as a blueprint"
            );
            text
        };
        Ok(Preview {
            revision,
            session_id: self.id.clone(),
            text,
            changes,
            missing_identities,
            drops_content,
        })
    }

    pub fn save_original(&self, preview: &Preview, approval: Approval) -> Result<()> {
        self.check_approval(preview, approval)?;
        self.source
            .replace(&preview.text, || self.check_preview(preview))
    }

    pub fn save_as(&self, preview: &Preview, destination: &Path, approval: Approval) -> Result<()> {
        self.check_approval(preview, approval)?;
        self.source
            .save_as(destination, self.workspace(), &preview.text, || {
                self.check_preview(preview)
            })
    }

    fn check_approval(&self, preview: &Preview, approval: Approval) -> Result<()> {
        ensure!(
            preview.session_id == self.id,
            "Preview belongs to another session"
        );
        ensure!(
            !preview.ambiguous() || approval.replace_missing,
            "Review missing identities and confirm their removal before saving"
        );
        ensure!(
            !preview.drops_content || approval.discard_content,
            "Confirm content removal before saving a structure-only blueprint"
        );
        Ok(())
    }

    fn check_preview(&self, preview: &Preview) -> Result<()> {
        let items = self
            .workspace
            .scan()
            .context("Cannot revalidate the editable workspace")?;
        ensure!(
            revision(&items).as_ref() == preview.revision.as_ref(),
            "Workspace changed after preview; preview it again"
        );
        Ok(())
    }
}

fn mkdir(path: &Path) -> Result<()> {
    DirBuilder::new().mode(0o700).create(path)?;
    Ok(())
}

fn file_content(bytes: Vec<u8>, path: &Path) -> Result<Content> {
    if bytes.is_empty() {
        return Ok(Content::Empty);
    }
    let text = String::from_utf8(bytes)
        .with_context(|| format!("New or modified file {path:?} must be UTF-8 text"))?;
    if text.contains('\0') || text.contains('\r') {
        bail!("New or modified file {path:?} contains a damaged placeholder, binary data, or unsupported line endings");
    }
    Ok(Content::Text(text))
}

fn revision(items: &BTreeMap<PathBuf, Item>) -> digest::Digest {
    let mut hash = digest::Context::new(&digest::SHA256);
    for (path, item) in items {
        let path = path.as_os_str().as_encoded_bytes();
        hash.update(&(path.len() as u64).to_le_bytes());
        hash.update(path);
        match item {
            Item::Directory => hash.update(b"d"),
            Item::File(bytes) => {
                hash.update(b"f");
                hash.update(&(bytes.len() as u64).to_le_bytes());
                hash.update(bytes);
            }
        }
    }
    hash.finish()
}

fn changes(
    original: &BTreeMap<PathBuf, Content>,
    proposed: &BTreeMap<PathBuf, Content>,
    origins: &BTreeMap<PathBuf, PathBuf>,
) -> Vec<Change> {
    let mut changes = Vec::new();
    for (path, content) in proposed {
        let origin = origins.get(path);
        let kind = match (original.get(path), origin) {
            (_, Some(_)) => ChangeKind::LinkedContent,
            (None, _) => ChangeKind::Added,
            (Some(old), _) if old != content => ChangeKind::Modified,
            _ => continue,
        };
        changes.push(Change {
            path: path.clone(),
            kind,
            original: origin.cloned(),
        });
    }
    for path in original.keys().filter(|path| !proposed.contains_key(*path)) {
        changes.push(Change {
            path: path.clone(),
            kind: ChangeKind::Removed,
            original: None,
        });
    }
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    changes
}

fn diagnostics(issues: &[Diagnostic]) -> anyhow::Error {
    let messages = issues
        .iter()
        .take(5)
        .map(|issue| match (&issue.path, issue.line) {
            (Some(path), _) => format!("{:?} at {path:?}", issue.kind),
            (_, Some(line)) => format!("{:?} at line {line}", issue.kind),
            _ => format!("{:?}", issue.kind),
        })
        .collect::<Vec<_>>()
        .join(", ");
    anyhow::anyhow!("Invalid blueprint ({messages})")
}

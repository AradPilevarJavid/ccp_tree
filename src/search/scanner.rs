//! Metadata-only inventory for a local source tree.

use crate::file::{has_binary_content_signature, MIME_DETECTION_BYTES};
use crate::tree::{repository_walk_builder, WalkOptions};
use anyhow::{ensure, Context, Result};
use ignore::WalkState;
use ring::digest::{self, SHA256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Initial source extension allowlist. Matching is ASCII case insensitive.
pub const SOURCE_EXTENSIONS: &[&str] = &[
    "c", "cc", "cpp", "cs", "cxx", "go", "h", "hh", "hpp", "java", "js", "jsx", "kt", "kts", "mjs",
    "cjs", "php", "py", "pyi", "rb", "rs", "sh", "swift", "ts", "tsx",
];

/// Options specific to building a search inventory.
#[derive(Debug, Clone)]
pub struct ScanOptions {
    /// Use the walker's hidden-file policy. Ignore negations can reinclude hidden entries.
    pub include_hidden: bool,
    /// Exclusion globs using the same syntax as snapshot exclusions.
    pub exclude: Vec<String>,
    /// Inclusive file size limit, in bytes.
    pub max_size: u64,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            include_hidden: false,
            exclude: Vec::new(),
            max_size: 1024 * 1024,
        }
    }
}

/// An eligible file's metadata. Its repository-relative path is its inventory key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRecord {
    pub size_bytes: u64,
    /// SHA-256 of the original bytes, including any BOM or line endings.
    pub content_hash: [u8; 32],
    /// Lowercase final extension.
    pub extension: String,
}

/// Eligible files in repository-relative path order. Native path bytes are preserved.
pub type FileInventory = BTreeMap<PathBuf, FileRecord>;

#[derive(Debug)]
pub struct ScanIssue {
    /// Repository-relative path, when available separately from the error.
    pub path: Option<PathBuf>,
    pub error: anyhow::Error,
}

/// A scan may return a partial inventory alongside traversal or file read issues.
#[derive(Debug, Default)]
pub struct ScanReport {
    pub inventory: FileInventory,
    pub issues: Vec<ScanIssue>,
}

/// Path changes between two eligible inventories. Each group is sorted by path.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct InventoryChanges<'a> {
    pub added: Vec<&'a Path>,
    pub modified: Vec<&'a Path>,
    pub deleted: Vec<&'a Path>,
    pub unchanged: Vec<&'a Path>,
}

/// Compare inventories of the same root scanned with the same policy.
///
/// Equal content hashes are unchanged regardless of timestamps. A rename is a
/// deletion plus an addition. Check scan issues before applying deletions:
/// unreadable paths may be missing from a partial inventory.
pub fn compare_inventories<'a>(
    previous: &'a FileInventory,
    current: &'a FileInventory,
) -> InventoryChanges<'a> {
    let mut changes = InventoryChanges::default();
    for (path, file) in current {
        match previous.get(path) {
            None => changes.added.push(path),
            Some(old) if old.content_hash == file.content_hash => changes.unchanged.push(path),
            Some(_) => changes.modified.push(path),
        }
    }
    for path in previous.keys().filter(|path| !current.contains_key(*path)) {
        changes.deleted.push(path);
    }
    changes
}

/// Scan a real directory for regular UTF-8 source files, including empty files.
///
/// In-tree `.gitignore`, `.ignore`, root `.mktreeignore`, snapshot defaults,
/// and caller exclusions are respected. Parent/global Git excludes and
/// `.git/info/exclude` are outside this scan policy. Symlink entries are not
/// followed. Like snapshot traversal, this is not an atomic filesystem view.
pub fn scan_repository(root: &Path, options: &ScanOptions) -> Result<ScanReport> {
    let root = canonical_repository_root(root)?;
    check_ignore_files(&root, &[".gitignore", ".ignore", ".mktreeignore"])?;

    let report = Arc::new(Mutex::new(ScanReport::default()));
    let filter_report = Arc::clone(&report);
    let filter_root = root.clone();
    let mut builder = repository_walk_builder(
        &root,
        &WalkOptions {
            include_hidden: options.include_hidden,
            no_ignore: false,
            include_useless: false,
            exclude: options.exclude.clone(),
            mktree_ignore: true,
            max_size: options.max_size,
            file_type: None,
        },
        None,
        move |entry| {
            if entry.file_type().is_some_and(|kind| kind.is_dir()) {
                if let Err(error) = check_path(entry.path())
                    .and_then(|()| check_ignore_files(entry.path(), &[".gitignore", ".ignore"]))
                {
                    filter_report.lock().unwrap().issues.push(ScanIssue {
                        path: entry
                            .path()
                            .strip_prefix(&filter_root)
                            .ok()
                            .map(Path::to_path_buf),
                        error,
                    });
                    return false;
                }
            }
            true
        },
    )?;
    builder
        .parents(false)
        .git_global(false)
        .git_exclude(false)
        .require_git(false)
        .threads(1);

    // The visitor walker prunes rejected directories before reading their ignore files.
    builder.build_parallel().run(|| {
        Box::new(|result| {
            let entry = match result {
                Ok(entry) => entry,
                Err(error) => {
                    report.lock().unwrap().issues.push(ScanIssue {
                        path: None,
                        error: error.into(),
                    });
                    return WalkState::Continue;
                }
            };
            let path = entry.path();
            let Ok(relative) = path.strip_prefix(&root) else {
                report.lock().unwrap().issues.push(ScanIssue {
                    path: None,
                    error: anyhow::anyhow!("Path is outside the repository: {}", path.display()),
                });
                return WalkState::Skip;
            };
            if let Some(error) = entry.error() {
                report.lock().unwrap().issues.push(ScanIssue {
                    path: Some(relative.to_path_buf()),
                    error: error.clone().into(),
                });
            }
            if entry.file_type().is_some_and(|kind| kind.is_file()) {
                match inspect_source(path, options.max_size) {
                    Ok(Some(file)) => {
                        report
                            .lock()
                            .unwrap()
                            .inventory
                            .insert(relative.to_path_buf(), file);
                    }
                    Ok(None) => {}
                    Err(error) => report.lock().unwrap().issues.push(ScanIssue {
                        path: Some(relative.to_path_buf()),
                        error,
                    }),
                }
            }
            WalkState::Continue
        })
    });

    let result = std::mem::take(&mut *report.lock().unwrap());
    Ok(result)
}

pub(super) fn canonical_repository_root(root: &Path) -> Result<PathBuf> {
    let root: PathBuf = root.components().collect();
    ensure!(
        fs::symlink_metadata(&root)
            .with_context(|| format!("Inspect repository root {}", root.display()))?
            .is_dir(),
        "Repository root must be a real directory: {}",
        root.display()
    );
    root.canonicalize()
        .with_context(|| format!("Resolve repository root {}", root.display()))
}

pub(super) fn check_path(path: &Path) -> Result<()> {
    let resolved = path
        .canonicalize()
        .with_context(|| format!("Resolve {}", path.display()))?;
    ensure!(
        resolved == path,
        "Path resolves through an alias: {}",
        path.display()
    );
    Ok(())
}

fn check_ignore_files(dir: &Path, names: &[&str]) -> Result<()> {
    for name in names {
        let path = dir.join(name);
        match fs::symlink_metadata(&path) {
            Ok(metadata) => {
                ensure!(
                    metadata.is_file(),
                    "Ignore file must be a regular file: {}",
                    path.display()
                );
                // The walker can silently ignore I/O errors when loading rules.
                File::open(&path).with_context(|| format!("Open {}", path.display()))?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| format!("Inspect {}", path.display())),
        }
    }
    Ok(())
}

fn inspect_source(path: &Path, max_size: u64) -> Result<Option<FileRecord>> {
    let Some(extension) = path.extension().and_then(|ext| ext.to_str()) else {
        return Ok(None);
    };
    let extension = extension.to_ascii_lowercase();
    if !SOURCE_EXTENSIONS.contains(&extension.as_str()) {
        return Ok(None);
    }
    let metadata =
        fs::symlink_metadata(path).with_context(|| format!("Inspect {}", path.display()))?;
    if !metadata.is_file() || metadata.len() > max_size {
        return Ok(None);
    }
    check_path(path)?;
    let file = File::open(path).with_context(|| format!("Open {}", path.display()))?;
    let content =
        hash_source(file, max_size).with_context(|| format!("Read {}", path.display()))?;
    Ok(content.map(|(size_bytes, content_hash)| FileRecord {
        size_bytes,
        content_hash,
        extension,
    }))
}

fn hash_source(reader: impl Read, max_size: u64) -> io::Result<Option<(u64, [u8; 32])>> {
    let mut reader = reader.take(max_size.saturating_add(1));
    let mut prefix = Vec::new();
    reader
        .by_ref()
        .take(MIME_DETECTION_BYTES as u64)
        .read_to_end(&mut prefix)?;
    if has_binary_content_signature(&prefix) {
        return Ok(None);
    }

    let mut input = prefix.as_slice().chain(reader);
    let mut hasher = digest::Context::new(&SHA256);
    let mut buffer = [0; 8192];
    let mut size = 0;
    let mut carry = 0;
    loop {
        let read = match input.read(&mut buffer[carry..]) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        size += read as u64;
        if size > max_size
            || buffer[carry..carry + read]
                .iter()
                .any(|byte| matches!(byte, 0..=8 | 11 | 14..=31 | 127))
        {
            return Ok(None);
        }
        hasher.update(&buffer[carry..carry + read]);
        let bytes = &buffer[..carry + read];
        carry = match std::str::from_utf8(bytes) {
            Ok(_) => 0,
            Err(error) if error.error_len().is_none() => {
                let start = error.valid_up_to();
                let tail = bytes.len() - start;
                buffer.copy_within(start..start + tail, 0);
                tail
            }
            Err(_) => return Ok(None),
        };
    }

    Ok((carry == 0).then(|| {
        let mut hash = [0; 32];
        hash.copy_from_slice(hasher.finish().as_ref());
        (size, hash)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_utf8_across_reads_and_hashes_original_bytes() {
        let mut text = vec![b'a'; 8191];
        text.extend_from_slice("é🦀".as_bytes());
        let (size, hash) = hash_source(text.as_slice(), text.len() as u64)
            .unwrap()
            .unwrap();
        assert_eq!(size, text.len() as u64);
        assert_eq!(hash.as_slice(), digest::digest(&SHA256, &text).as_ref());

        text.pop();
        assert!(hash_source(text.as_slice(), u64::MAX).unwrap().is_none());
    }

    #[test]
    fn rejects_late_binary_bytes_and_checks_the_stream_size() {
        let mut bytes = vec![b'a'; 9000];
        assert!(hash_source(bytes.as_slice(), 8999).unwrap().is_none());
        bytes.push(0);
        assert!(hash_source(bytes.as_slice(), u64::MAX).unwrap().is_none());
    }
}

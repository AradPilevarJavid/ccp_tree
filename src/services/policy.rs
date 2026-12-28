//! Restrictions for adapters that accept repository or path input from another process.

use super::{ErrorKind, Result, ServiceError};
use crate::exclude::{should_exclude, ExcludePattern};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, Clone)]
pub struct Workspace {
    root: PathBuf,
    #[cfg(unix)]
    root_identity: (u64, u64),
    deny: Vec<ExcludePattern>,
    deny_rules: Vec<String>,
    secrets: SecretPolicy,
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretPolicy {
    #[default]
    Block,
    Redact,
}

impl Workspace {
    /// Approve a directory explicitly. Filters can hide additional paths.
    pub fn open(root: &Path, deny: &[String], secrets: SecretPolicy) -> Result<Self> {
        let root = approved_directory(root)?;
        #[cfg(unix)]
        let root_identity = directory_identity(&root)?;
        let mut deny_rules = deny.to_vec();
        deny_rules.sort_unstable();
        deny_rules.dedup();
        let deny = deny
            .iter()
            .map(|pattern| ExcludePattern::new(pattern))
            .collect::<anyhow::Result<_>>()
            .map_err(|error| {
                ServiceError::with_cause(
                    ErrorKind::InvalidRequest,
                    "Invalid denied path pattern",
                    error,
                )
            })?;
        Ok(Self {
            root,
            #[cfg(unix)]
            root_identity,
            deny,
            deny_rules,
            secrets,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn check_root(&self) -> Result<()> {
        if self.root.canonicalize().ok().as_deref() != Some(&self.root)
            || !fs::symlink_metadata(&self.root).is_ok_and(|metadata| metadata.is_dir())
        {
            return Err(denied());
        }
        #[cfg(unix)]
        if directory_identity(&self.root)? != self.root_identity {
            return Err(denied());
        }
        Ok(())
    }

    pub(crate) fn secret_policy(&self) -> SecretPolicy {
        self.secrets
    }

    pub(crate) fn permits(&self, relative: &Path, is_dir: bool) -> bool {
        if validate_relative(relative).is_err() {
            return false;
        }
        let mut ancestor = relative;
        let mut directory = is_dir;
        while !ancestor.as_os_str().is_empty() {
            if ancestor
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.eq_ignore_ascii_case(".git")
                        || name.eq_ignore_ascii_case(".ccprc")
                        || name.eq_ignore_ascii_case(".env")
                        || name.to_ascii_lowercase().starts_with(".env.")
                        || crate::secret::candidate_kinds(name).next().is_some()
                })
                || should_exclude(ancestor, directory, &self.deny)
            {
                return false;
            }
            ancestor = ancestor.parent().unwrap_or_else(|| Path::new(""));
            directory = true;
        }
        true
    }

    pub(crate) fn index_key(
        &self,
        filters: &crate::WalkOptions,
        chunk_bytes: usize,
    ) -> Result<String> {
        let data = serde_json::to_vec(&(filters, &self.deny_rules, self.secrets, chunk_bytes))
            .map_err(|error| {
                ServiceError::with_cause(
                    ErrorKind::InvalidRequest,
                    "Cannot encode index policy",
                    error,
                )
            })?;
        Ok(ring::digest::digest(&ring::digest::SHA256, &data)
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect())
    }

    pub(crate) fn approve_cache(&self, cache: &Path) -> Result<PathBuf> {
        let cache = approved_directory(cache)?;
        if cache.starts_with(&self.root) {
            return Err(denied());
        }
        Ok(cache)
    }
}

#[cfg(unix)]
fn directory_identity(path: &Path) -> Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        ServiceError::with_cause(ErrorKind::Io, "Cannot inspect approved directory", error)
    })?;
    if !metadata.is_dir() {
        return Err(denied());
    }
    Ok((metadata.dev(), metadata.ino()))
}

pub(crate) fn denied() -> ServiceError {
    ServiceError::new(
        ErrorKind::DeniedPath,
        "Path is outside the allowed workspace scope",
    )
}

pub(crate) fn validate_relative(path: &Path) -> Result<()> {
    let Some(text) = path.to_str() else {
        return Err(denied());
    };
    if text.is_empty()
        || text.chars().any(char::is_control)
        || text.contains([':', '\0'])
        || (!cfg!(windows) && text.contains('\\'))
        || !text
            .split(['/', '\\'])
            .all(|part| !matches!(part, "" | "." | ".."))
        || !path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(denied());
    }
    Ok(())
}

pub(crate) fn approved_directory(path: &Path) -> Result<PathBuf> {
    let metadata = fs::symlink_metadata(path).map_err(|error| {
        ServiceError::with_cause(ErrorKind::Io, "Cannot inspect approved directory", error)
    })?;
    if !metadata.is_dir() {
        return Err(denied());
    }
    path.canonicalize().map_err(|error| {
        ServiceError::with_cause(ErrorKind::Io, "Cannot resolve approved directory", error)
    })
}

pub(crate) fn single_link(metadata: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.nlink() == 1
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        true
    }
}

/// Reject aliases and special nodes, including intermediate directories.
/// Adapters handling concurrently hostile filesystem writers need OS isolation.
pub(crate) fn checked_path(
    root: &Path,
    relative: &Path,
) -> Result<(PathBuf, Option<fs::Metadata>)> {
    validate_relative(relative)?;
    if root.canonicalize().ok().as_deref() != Some(root) {
        return Err(denied());
    }
    let mut current = root.to_path_buf();
    let mut components = relative.components().peekable();
    while let Some(component) = components.next() {
        current.push(component);
        let metadata = match fs::symlink_metadata(&current) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok((root.join(relative), None))
            }
            Err(error) => {
                return Err(ServiceError::with_cause(
                    ErrorKind::Io,
                    "Cannot inspect workspace path",
                    error,
                ))
            }
        };
        if !(metadata.is_dir() || metadata.is_file())
            || current.canonicalize().ok().as_deref() != Some(&current)
        {
            return Err(denied());
        }
        if components.peek().is_none() {
            return Ok((current, Some(metadata)));
        }
        if !metadata.is_dir() {
            return Err(ServiceError::new(
                ErrorKind::Conflict,
                "A parent path is a file",
            ));
        }
    }
    Err(denied())
}

/// Open a regular file relative to a checked directory. Unix traversal uses
/// descriptor-relative opens so a symlink swap cannot redirect file reads.
pub(crate) fn open_regular(root: &Path, relative: &Path) -> Result<fs::File> {
    let (path, metadata) = checked_path(root, relative)?;
    if !metadata.is_some_and(|metadata| metadata.is_file()) {
        return Err(denied());
    }
    let on_error = |error: std::io::Error| {
        ServiceError::with_cause(ErrorKind::Io, "Cannot open workspace file", error)
    };
    #[cfg(unix)]
    let file = {
        use rustix::fs::{open, openat, Mode, OFlags};
        let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut directory =
            open("/", dir_flags, Mode::empty()).map_err(|error| on_error(error.into()))?;
        let components = root
            .components()
            .filter_map(|component| match component {
                Component::Normal(name) => Some(name),
                _ => None,
            })
            .chain(relative.parent().into_iter().flat_map(Path::iter));
        for component in components {
            directory = openat(&directory, component, dir_flags, Mode::empty())
                .map_err(|error| on_error(error.into()))?;
        }
        fs::File::from(
            openat(
                &directory,
                relative.file_name().ok_or_else(denied)?,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|error| on_error(error.into()))?,
        )
    };
    #[cfg(not(unix))]
    let file = fs::File::open(&path).map_err(on_error)?;

    let opened = file.metadata().map_err(on_error)?;
    let (_, found) = checked_path(root, relative)?;
    let found = found.filter(fs::Metadata::is_file).ok_or_else(denied)?;
    if !opened.is_file() || path.canonicalize().ok().as_ref() != Some(&path) {
        return Err(denied());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (opened.dev(), opened.ino()) != (found.dev(), found.ino()) {
            return Err(denied());
        }
    }
    #[cfg(not(unix))]
    if opened.len() != found.len() || opened.modified().ok() != found.modified().ok() {
        return Err(denied());
    }
    Ok(file)
}

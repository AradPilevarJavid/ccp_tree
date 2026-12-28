use anyhow::{bail, ensure, Context, Result};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use rustix::fs::{self as unix, AtFlags, Dir, FileType, FlockOperation, Mode, OFlags, RenameFlags};
use rustix::io::Errno;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs::{self, File, Metadata},
    io::{Read, Write},
    os::{
        fd::OwnedFd,
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

use super::{MAX_BYTES, MAX_ENTRIES};
use crate::services::blueprint;

const DIR_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);
const FILE_FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK)
    .union(OFlags::CLOEXEC);
const MAX_SCAN_BYTES: usize = MAX_BYTES + MAX_ENTRIES * 128;
const SCAN_TIME: Duration = Duration::from_secs(10);
const ACCESS_ACL: &str = "system.posix_acl_access";

#[derive(PartialEq, Eq)]
struct State {
    device: u64,
    inode: u64,
    size: u64,
    mode: u32,
    owner: u32,
    group: u32,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl From<Metadata> for State {
    fn from(metadata: Metadata) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            size: metadata.len(),
            mode: metadata.mode(),
            owner: metadata.uid(),
            group: metadata.gid(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        }
    }
}

type Identity = (u64, u64);

fn identity(file: &File) -> Result<Identity> {
    let meta = file.metadata()?;
    Ok((meta.dev(), meta.ino()))
}

fn metadata_identity(meta: &Metadata) -> Identity {
    (meta.dev(), meta.ino())
}

fn directory(path: &Path) -> Result<File> {
    let mut fd = unix::open("/", DIR_FLAGS, Mode::empty())?;
    for part in path.components() {
        if let Component::Normal(name) = part {
            fd = unix::openat(&fd, name, DIR_FLAGS, Mode::empty())?;
        }
    }
    Ok(File::from(fd))
}

fn target(path: &Path) -> Result<(PathBuf, OsString)> {
    let absolute = std::path::absolute(path)?;
    let name = absolute
        .file_name()
        .context("Choose a file path")?
        .to_owned();
    let parent = absolute
        .parent()
        .context("Choose a file path")?
        .canonicalize()?;
    Ok((parent, name))
}

pub(super) fn random_id() -> Result<String> {
    let mut bytes = [0; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("Cannot create a private session identifier"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn read_file(parent: &File, name: &OsStr, cap: usize) -> Result<(Vec<u8>, State, File)> {
    let file = File::from(unix::openat(parent, name, FILE_FLAGS, Mode::empty())?);
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "Expected a regular file without hard links"
    );
    let state = State::from(meta);
    ensure!(
        state.size <= cap as u64,
        "File exceeds the edit byte budget"
    );
    let mut bytes = Vec::new();
    (&file).take(cap as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= cap, "File exceeds the edit byte budget");
    let found = unix::statat(parent, name, AtFlags::SYMLINK_NOFOLLOW)?;
    ensure!(
        State::from(file.metadata()?) == state
            && found.st_dev == state.device
            && found.st_ino == state.inode,
        "File changed while it was being read"
    );
    Ok((bytes, state, file))
}

pub(super) struct Source {
    parent: PathBuf,
    name: OsString,
    directory: Identity,
    state: State,
    digest: digest::Digest,
    acl: Option<Vec<u8>>,
}

impl Source {
    pub fn open(path: &Path) -> Result<(Self, Vec<u8>)> {
        let (parent, name) = target(path).context("Cannot resolve blueprint path")?;
        let dir = directory(&parent).context("Cannot open blueprint directory")?;
        let directory = identity(&dir)?;
        let info = unix::statat(&dir, &name, AtFlags::SYMLINK_NOFOLLOW)?;
        ensure!(
            FileType::from_raw_mode(info.st_mode) == FileType::RegularFile,
            "Blueprint must be a regular file"
        );
        let (bytes, state, file) =
            read_file(&dir, &name, MAX_BYTES).context("Cannot read blueprint")?;
        let mut acl = vec![0; 64 * 1024];
        let acl = match unix::fgetxattr(&file, ACCESS_ACL, &mut acl[..]) {
            Ok(size) => {
                acl.truncate(size);
                Some(acl)
            }
            Err(Errno::NODATA | Errno::OPNOTSUPP) => None,
            Err(error) => return Err(error).context("Cannot inspect blueprint access permissions"),
        };
        ensure!(
            State::from(file.metadata()?) == state,
            "Blueprint permissions changed while opening"
        );
        let source = Self {
            parent,
            name,
            directory,
            state,
            digest: digest::digest(&digest::SHA256, &bytes),
            acl,
        };
        Ok((source, bytes))
    }

    fn check(&self, dir: &File) -> Result<()> {
        ensure!(
            identity(dir)? == self.directory,
            "Blueprint directory changed; use Save as"
        );
        let (bytes, state, _) = read_file(dir, &self.name, MAX_BYTES)
            .context("Blueprint changed or became unavailable; use Save as")?;
        ensure!(
            state == self.state
                && digest::digest(&digest::SHA256, &bytes).as_ref() == self.digest.as_ref(),
            "Blueprint changed since this session started; use Save as"
        );
        Ok(())
    }

    pub fn replace(&self, text: &str, revalidate: impl FnOnce() -> Result<()>) -> Result<()> {
        let dir = directory(&self.parent).context("Cannot reopen blueprint directory")?;
        unix::flock(&dir, FlockOperation::NonBlockingLockExclusive)
            .context("Another save is active in this directory, or locking is unavailable")?;
        self.check(&dir)?;
        write_atomic(
            &dir,
            &self.name,
            text,
            true,
            |file| self.copy_permissions(file),
            || {
                revalidate()?;
                ensure!(
                    identity(&directory(&self.parent)?)? == self.directory,
                    "Blueprint directory moved during save"
                );
                self.check(&dir)
            },
        )
    }

    fn copy_permissions(&self, file: &File) -> Result<()> {
        let metadata = file.metadata()?;
        let owner =
            (metadata.uid() != self.state.owner).then(|| unix::Uid::from_raw(self.state.owner));
        let group =
            (metadata.gid() != self.state.group).then(|| unix::Gid::from_raw(self.state.group));
        if owner.is_some() || group.is_some() {
            unix::fchown(file, owner, group)
                .context("Cannot preserve blueprint ownership; use Save as")?;
        }
        unix::fchmod(file, Mode::from_bits_truncate(self.state.mode & 0o777))?;
        if let Some(acl) = &self.acl {
            unix::fsetxattr(file, ACCESS_ACL, acl, unix::XattrFlags::empty())?;
        } else {
            match unix::fremovexattr(file, ACCESS_ACL) {
                Ok(()) | Err(Errno::NODATA | Errno::OPNOTSUPP) => (),
                Err(error) => {
                    return Err(error).context("Cannot clear inherited access permissions")
                }
            }
        }
        Ok(())
    }

    pub fn save_as(
        &self,
        dest: &Path,
        workspace: &Path,
        text: &str,
        revalidate: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let (parent, name) = target(dest).context("Cannot resolve save-as path")?;
        ensure!(
            !parent.starts_with(workspace.parent().expect("private edit directory")),
            "Save outside the private edit session"
        );
        ensure!(
            parent != self.parent || name != self.name,
            "Use Save original to replace the opened blueprint"
        );
        let dir = directory(&parent)?;
        let expected = identity(&dir)?;
        write_atomic(
            &dir,
            &name,
            text,
            false,
            |file| Ok(unix::fchmod(file, Mode::RUSR | Mode::WUSR)?),
            || {
                revalidate()?;
                ensure!(
                    identity(&directory(&parent)?)? == expected,
                    "Save-as directory moved during save"
                );
                Ok(())
            },
        )
    }
}

fn write_atomic(
    dir: &File,
    name: &OsStr,
    text: &str,
    replace: bool,
    permissions: impl FnOnce(&File) -> Result<()>,
    revalidate: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let temporary = format!(".ccp-edit-{}.tmp", random_id()?);
    let file = unix::openat(
        dir,
        temporary.as_str(),
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )
    .context("Cannot create a temporary blueprint beside the destination")?;
    let outcome = (|| -> Result<()> {
        let mut file = File::from(file);
        file.write_all(text.as_bytes())
            .context("Cannot write the temporary blueprint")?;
        permissions(&file)?;
        file.sync_all()
            .context("Cannot sync the temporary blueprint")?;
        revalidate()?;
        let saved = unix::statat(dir, temporary.as_str(), AtFlags::SYMLINK_NOFOLLOW)?;
        ensure!(
            identity(&file)? == (saved.st_dev, saved.st_ino),
            "Temporary blueprint was replaced during save"
        );
        if replace {
            unix::renameat(dir, temporary.as_str(), dir, name)
                .context("Cannot replace the original blueprint")?;
        } else {
            unix::renameat_with(dir, temporary.as_str(), dir, name, RenameFlags::NOREPLACE)
                .context("Cannot create the new blueprint (destination must not exist)")?;
        }
        // After the atomic rename the save is visible. Report a directory
        // sync failure separately because the previous name is already gone.
        if let Err(error) = dir.sync_all() {
            eprintln!("Blueprint saved, but directory sync failed: {error}");
        }
        Ok(())
    })();
    if outcome.is_err() {
        let _ = unix::unlinkat(dir, temporary.as_str(), AtFlags::empty());
    }
    outcome
}

pub(super) enum Item {
    Directory,
    File(Vec<u8>),
}

pub(super) struct Workspace {
    pub path: PathBuf,
    identity: Identity,
}

impl Workspace {
    pub fn open(path: PathBuf) -> Result<Self> {
        let identity = identity(&directory(&path)?)?;
        Ok(Self { path, identity })
    }

    pub fn scan(&self) -> Result<BTreeMap<PathBuf, Item>> {
        let dir = directory(&self.path)?;
        ensure!(
            identity(&dir)? == self.identity,
            "Edit workspace was moved or replaced"
        );
        let mut scan = Scan {
            items: BTreeMap::new(),
            remaining: MAX_SCAN_BYTES,
            started: Instant::now(),
            device: self.identity.0,
        };
        scan.visit(&dir, Path::new(""))?;
        ensure!(
            fs::symlink_metadata(&self.path)
                .is_ok_and(|meta| meta.is_dir() && metadata_identity(&meta) == self.identity),
            "Edit workspace was moved or replaced"
        );
        Ok(scan.items)
    }
}

struct Scan {
    items: BTreeMap<PathBuf, Item>,
    remaining: usize,
    started: Instant,
    device: u64,
}

impl Scan {
    fn visit(&mut self, dir: &File, parent: &Path) -> Result<()> {
        let state = State::from(dir.metadata()?);
        ensure!(
            state.device == self.device,
            "Workspace crosses a filesystem boundary"
        );
        for entry in Dir::read_from(dir)? {
            ensure!(
                self.started.elapsed() < SCAN_TIME,
                "Workspace scan exceeded its time budget"
            );
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if name == "." || name == ".." {
                continue;
            }
            ensure!(
                self.items.len() < MAX_ENTRIES,
                "Workspace has too many entries"
            );
            let path = parent.join(name);
            ensure!(
                blueprint::valid_path(&path),
                "Workspace contains an invalid or over-deep path"
            );
            let info = unix::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
            ensure!(
                info.st_dev == self.device,
                "Workspace crosses a filesystem boundary"
            );
            match FileType::from_raw_mode(info.st_mode) {
                FileType::Directory => {
                    let fd: OwnedFd = unix::openat(dir, name, DIR_FLAGS, Mode::empty())?;
                    let child = File::from(fd);
                    ensure!(
                        identity(&child)? == (info.st_dev, info.st_ino),
                        "Workspace directory changed during scan"
                    );
                    self.items.insert(path.clone(), Item::Directory);
                    self.visit(&child, &path)?;
                }
                FileType::RegularFile => {
                    let (bytes, file, _) = read_file(dir, name, self.remaining.min(MAX_BYTES))?;
                    ensure!(
                        (file.device, file.inode) == (info.st_dev, info.st_ino),
                        "Workspace file changed during scan"
                    );
                    self.remaining -= bytes.len();
                    self.items.insert(path, Item::File(bytes));
                }
                _ => {
                    bail!("Workspace contains a link or special file; remove it before previewing")
                }
            }
        }
        ensure!(
            State::from(dir.metadata()?) == state,
            "Workspace directory changed during scan"
        );
        Ok(())
    }
}

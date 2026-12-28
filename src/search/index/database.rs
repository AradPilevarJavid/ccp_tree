use crate::search::scanner::canonical_repository_root;
use anyhow::{ensure, Context, Result};
use ring::digest::{digest, SHA256};
use rusqlite::{params, Connection, OpenFlags, TransactionBehavior};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

pub const SCHEMA_VERSION: u32 = 2;
const APPLICATION_ID: u32 = 0x4343_5049;

#[derive(Debug, Clone)]
pub struct IndexLocation {
    root: PathBuf,
    id: String,
    database: PathBuf,
    default_location: bool,
    write_budget: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexStatus {
    pub repository_id: String,
    pub root: PathBuf,
    pub database: PathBuf,
    pub file_count: i64,
    pub chunk_count: i64,
    pub schema_version: u32,
    pub last_indexed_at: Option<String>,
}

impl IndexLocation {
    /// Resolve the index for a canonical repository root without creating it.
    pub fn resolve(root: &Path, index_dir: Option<&Path>) -> Result<Self> {
        let root = canonical_repository_root(root)?;
        let base = match index_dir {
            Some(path) => std::path::absolute(path)?,
            None => std::env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .or_else(dirs::cache_dir)
                .context("Cannot locate the user cache; specify --index-dir")?
                .join("ccp")
                .join("indexes"),
        };
        let id: String = digest(&SHA256, root.as_os_str().as_encoded_bytes())
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let location = Self {
            root,
            database: base.join(&id).join("index.db"),
            id,
            default_location: index_dir.is_none(),
            write_budget: None,
        };
        location.check_location()?;
        Ok(location)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn database_path(&self) -> &Path {
        &self.database
    }

    #[cfg(all(feature = "mcp", unix))]
    pub(crate) fn set_write_budget(&mut self, bytes: i64) {
        self.write_budget = Some(bytes);
    }

    #[cfg(all(feature = "mcp", unix))]
    pub(crate) fn matches_source(&self, path: &Path, source: &str) -> Result<bool> {
        let connection = self.connect(false)?;
        self.validate(&connection)?;
        let hash = digest(&SHA256, source.as_bytes());
        let matches = connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM files WHERE repository_id = ?1 AND path = ?2 AND content_hash = ?3)",
            params![self.id, path.as_os_str().as_encoded_bytes(), hash.as_ref()],
            |row| row.get(0),
        )?;
        Ok(matches)
    }

    /// Initialize a missing index without scanning. Existing indexes are validated.
    pub fn initialize(&self) -> Result<()> {
        let mut connection = self.connect(true)?;
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .context(
                "Cannot start index transaction; retry if another index operation is running",
            )?;
        self.prepare(&tx)
            .with_context(|| format!("Cannot initialize index {}", self.database.display()))?;
        tx.commit().context("Cannot commit index initialization")
    }

    /// Inspect an existing index without creating or changing its database.
    pub fn status(&self) -> Result<IndexStatus> {
        let connection = self.connect(false)?;
        self.read_status(&connection).with_context(|| {
            format!(
                "Cannot read index {}; run ccp index to create a missing index",
                self.database.display()
            )
        })
    }

    pub(super) fn connect(&self, writable: bool) -> Result<Connection> {
        self.open(writable, writable)
    }

    pub(super) fn connect_for_embedding(&self) -> Result<Connection> {
        self.open(true, false)
    }

    fn open(&self, writable: bool, create: bool) -> Result<Connection> {
        self.check_location()?;
        let flags = if create {
            let directory = self.database.parent().expect("index path has a parent");
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(directory).with_context(|| {
                format!(
                    "Cannot create index directory {}; choose a writable --index-dir",
                    directory.display()
                )
            })?;
            self.check_location()?;
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE
        } else {
            ensure!(
                self.database.try_exists()?,
                "No index at {}; run ccp index with the same repository and index directory",
                self.database.display()
            );
            if writable {
                OpenFlags::SQLITE_OPEN_READ_WRITE
            } else {
                OpenFlags::SQLITE_OPEN_READ_ONLY
            }
        };
        let connection = Connection::open_with_flags(&self.database, flags).with_context(|| {
            format!(
                "Cannot open index {}; check permissions or choose another --index-dir",
                self.database.display()
            )
        })?;
        connection.busy_timeout(Duration::from_secs(2))?;
        if let Some(bytes) = self.write_budget.filter(|_| writable) {
            let page_size: i64 =
                connection.pragma_query_value(None, "page_size", |row| row.get(0))?;
            ensure!(page_size > 0, "Invalid index page size");
            let max_pages = bytes / page_size;
            let limit: i64 =
                connection
                    .pragma_update_and_check(None, "max_page_count", max_pages, |row| row.get(0))?;
            ensure!(
                limit <= max_pages,
                "Index exceeds the database write budget"
            );
        }
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .context(
            "Cannot configure SQLite index; if corrupt, preserve it and choose a fresh --index-dir",
        )?;
        let enabled: bool = connection
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .context("Cannot verify SQLite settings; if corrupt, preserve the index and choose a fresh --index-dir")?;
        ensure!(enabled, "SQLite foreign key enforcement is unavailable");
        let fts: bool = connection.query_row(
            "SELECT sqlite_compileoption_used('ENABLE_FTS5')",
            [],
            |row| row.get(0),
        ).context("Cannot verify SQLite FTS5; if corrupt, preserve the index and choose a fresh --index-dir")?;
        ensure!(
            fts,
            "SQLite FTS5 is unavailable; install a ccp build with bundled SQLite and FTS5"
        );
        Ok(connection)
    }

    pub(super) fn prepare(&self, connection: &Connection) -> Result<()> {
        let (application, version) = versions(connection)?;
        if (application, version) == (0, 0) {
            let objects: i64 =
                connection.query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))?;
            ensure!(
                objects == 0,
                "The database belongs to another application; choose another --index-dir"
            );
            connection.execute_batch(include_str!("schema.sql"))?;
            connection.pragma_update(None, "application_id", APPLICATION_ID)?;
            connection.pragma_update(None, "user_version", 1)?;
            connection.execute(
                "INSERT INTO repository (singleton, id, root) VALUES (1, ?1, ?2)",
                params![self.id, self.root.as_os_str().as_encoded_bytes()],
            )?;
        }
        if self.validate(connection)? == 1 {
            connection
                .execute_batch(include_str!("schema_v2.sql"))
                .context(
                    "Cannot migrate index from schema 1 to 2; the existing index was preserved",
                )?;
            connection.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(())
    }

    pub(super) fn read_status(&self, connection: &Connection) -> Result<IndexStatus> {
        let schema_version = self.validate(connection)?;
        connection.query_row(
            "SELECT (SELECT count(*) FROM files), (SELECT count(*) FROM chunks), indexed_at
             FROM repository WHERE singleton = 1",
            [],
            |row| Ok(IndexStatus {
                repository_id: self.id.clone(),
                root: self.root.clone(),
                database: self.database.clone(),
                file_count: row.get(0)?,
                chunk_count: row.get(1)?,
                schema_version,
                last_indexed_at: row.get(2)?,
            }),
        ).context("Cannot read index metadata; preserve the database and use a fresh --index-dir if it is damaged")
    }

    pub(super) fn validate(&self, connection: &Connection) -> Result<u32> {
        let (application, version) = versions(connection)?;
        ensure!(
            application == APPLICATION_ID,
            "The database is not a ccp index; preserve it and choose another --index-dir"
        );
        ensure!((1..=SCHEMA_VERSION).contains(&version),
            "Incompatible index schema {version} (supported: 1 to {SCHEMA_VERSION}); preserve the database and rebuild in a fresh --index-dir");
        let (id, root): (String, Vec<u8>) = connection.query_row(
            "SELECT id, root FROM repository WHERE singleton = 1", [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).context("Cannot read index identity; preserve the database and use a fresh --index-dir if it is damaged")?;
        ensure!(id == self.id && root == self.root.as_os_str().as_encoded_bytes(),
            "The index belongs to a different repository; check the repository root and --index-dir");
        Ok(version)
    }

    fn check_location(&self) -> Result<()> {
        if self.default_location {
            let path = prospective_path(&self.database).with_context(|| {
                format!(
                    "Cannot resolve cache path {}; specify --index-dir",
                    self.database.display()
                )
            })?;
            ensure!(
                !path.starts_with(&self.root),
                "The default cache is inside the repository; specify an --index-dir outside it"
            );
        }
        Ok(())
    }
}

fn versions(connection: &Connection) -> Result<(u32, u32)> {
    let app = connection.pragma_query_value(None, "application_id", |row| row.get(0));
    let schema = || connection.pragma_query_value(None, "user_version", |row| row.get(0));
    app.and_then(|app| Ok((app, schema()?))).context(
        "Cannot read SQLite index header; if corrupt, preserve it and use a fresh --index-dir",
    )
}

fn prospective_path(path: &Path) -> io::Result<PathBuf> {
    if path.components().any(|part| part == Component::ParentDir) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "cache path contains '..'",
        ));
    }
    match path.canonicalize() {
        Ok(path) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if !matches!(path.symlink_metadata(), Err(ref error) if error.kind() == io::ErrorKind::NotFound)
            {
                return Err(error);
            }
            let parent = path
                .parent()
                .ok_or_else(|| io::Error::new(error.kind(), error.to_string()))?;
            let name = path.file_name().ok_or(error)?;
            Ok(prospective_path(parent)?.join(name))
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub(in crate::search::index) struct Fixture {
        directory: PathBuf,
        pub root: PathBuf,
        pub location: IndexLocation,
    }

    impl Fixture {
        pub fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let directory = loop {
                let candidate = std::env::temp_dir().join(format!(
                    "ccp-index-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&candidate) {
                    Ok(()) => break candidate,
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("{error}"),
                }
            };
            let root = directory.join("repo");
            fs::create_dir(&root).unwrap();
            let location = IndexLocation::resolve(&root, Some(&directory.join("indexes"))).unwrap();
            Self {
                directory,
                root,
                location,
            }
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }

    #[test]
    fn initializes_and_reopens_without_creating_on_status() {
        let fixture = Fixture::new();
        let location = &fixture.location;
        assert!(location
            .status()
            .unwrap_err()
            .to_string()
            .contains("No index"));
        assert!(!location.database_path().parent().unwrap().exists());
        location.initialize().unwrap();
        location.initialize().unwrap();
        let status = location.status().unwrap();
        assert_eq!(status.root, fixture.root.canonicalize().unwrap());
        assert_eq!(status.schema_version, SCHEMA_VERSION);
        assert_eq!(
            (
                status.file_count,
                status.chunk_count,
                status.last_indexed_at
            ),
            (0, 0, None)
        );
    }

    #[test]
    fn rejects_incompatible_and_foreign_databases() {
        let fixture = Fixture::new();
        let location = &fixture.location;
        let connection = location.connect(true).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE other_data (value TEXT); INSERT INTO other_data VALUES ('keep');",
            )
            .unwrap();
        assert!(format!("{:#}", location.initialize().unwrap_err()).contains("another application"));
        assert_eq!(
            connection
                .query_row("SELECT value FROM other_data", [], |row| row
                    .get::<_, String>(0))
                .unwrap(),
            "keep"
        );
        connection.execute_batch("DROP TABLE other_data;").unwrap();
        location.initialize().unwrap();
        connection.pragma_update(None, "user_version", 999).unwrap();
        assert!(format!("{:#}", location.status().unwrap_err())
            .contains("Incompatible index schema 999"));
        assert!(format!("{:#}", location.initialize().unwrap_err())
            .contains("Incompatible index schema 999"));
    }

    #[test]
    fn fts_tracks_insert_update_and_cascade_delete() {
        let fixture = Fixture::new();
        fixture.location.initialize().unwrap();
        let connection = fixture.location.connect(true).unwrap();
        connection.execute_batch(
            "INSERT INTO files
                 SELECT 1, id, x'746573742e7273', 'test.rs', 5, zeroblob(32), 'rs', 'rust', 'parsed' FROM repository;
             INSERT INTO chunks
                 VALUES (1, zeroblob(32), 1, 'test.rs', 'rust', 'function', 'example', 'example', NULL,
                         0, 1, 1, 0, 5, 'firstword', zeroblob(32), '[]', 'docword');",
        ).unwrap();
        let hits = |term: &str| {
            connection
                .query_row(
                    "SELECT count(*) FROM chunk_fts WHERE chunk_fts MATCH ?1",
                    [term],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap()
        };
        assert_eq!(hits("firstword AND documentation:docword"), 1);
        connection
            .execute("UPDATE chunks SET content = 'secondword'", [])
            .unwrap();
        assert_eq!((hits("firstword"), hits("secondword")), (0, 1));
        connection.execute("DELETE FROM files", []).unwrap();
        assert_eq!(hits("secondword OR example OR docword"), 0);
    }

    #[test]
    fn migrates_version_one_without_touching_existing_chunks_or_fts() {
        use crate::search::index::SearchOptions;

        let fixture = Fixture::new();
        let location = &fixture.location;
        let connection = location.connect(true).unwrap();
        connection
            .execute_batch(include_str!("schema.sql"))
            .unwrap();
        connection
            .pragma_update(None, "application_id", APPLICATION_ID)
            .unwrap();
        connection.pragma_update(None, "user_version", 1).unwrap();
        connection
            .execute(
                "INSERT INTO repository(singleton, id, root) VALUES (1, ?1, ?2)",
                params![location.id, location.root.as_os_str().as_encoded_bytes()],
            )
            .unwrap();
        connection.execute_batch(
            "INSERT INTO files
                 SELECT 1, id, x'746573742e7273', 'test.rs', 7, zeroblob(32), 'rs', 'rust', 'parsed' FROM repository;
             INSERT INTO chunks
                 VALUES (1, zeroblob(32), 1, 'test.rs', 'rust', 'function', 'oldword', 'oldword', NULL,
                         0, 1, 1, 0, 7, 'oldword', zeroblob(32), '[]', '');",
        ).unwrap();
        let query = || {
            location
                .search_lexical("oldword", &SearchOptions::default())
                .unwrap()
        };
        assert_eq!(location.status().unwrap().schema_version, 1);
        let before = query();
        assert_eq!(before.len(), 1);

        connection
            .execute_batch("CREATE TABLE chunk_embeddings (already_exists TEXT);")
            .unwrap();
        assert!(
            format!("{:#}", location.initialize().unwrap_err()).contains("Cannot migrate index")
        );
        assert_eq!(location.status().unwrap().schema_version, 1);
        assert_eq!(query(), before);
        assert_eq!(
            connection
                .query_row(
                    "SELECT count(*) FROM sqlite_schema WHERE name = 'embedding_model'",
                    [],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );

        connection
            .execute_batch("DROP TABLE chunk_embeddings;")
            .unwrap();
        location.initialize().unwrap();
        assert_eq!(location.status().unwrap().schema_version, 2);
        assert_eq!(query(), before);
        assert_eq!(
            connection
                .query_row("SELECT count(*) FROM chunk_embeddings", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}

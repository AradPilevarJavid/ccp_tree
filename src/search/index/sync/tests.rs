use super::*;
use crate::search::index::database::tests::Fixture;
use crate::search::scanner::ScanIssue;
use std::fs;

fn write(fixture: &Fixture, path: &str, source: &str) {
    fs::write(fixture.root.join(path), source).unwrap();
}

fn hits(connection: &Connection, query: &str) -> i64 {
    connection
        .query_row(
            "SELECT count(*) FROM chunk_fts WHERE chunk_fts MATCH ?1",
            [query],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn persists_exact_symbols_ranges_hashes_statuses_and_diagnostics() {
    let fixture = Fixture::new();
    let doc = "/// persisted docs";
    let source = format!("\n{doc}\r\nasync fn exact() {{}}\r\n");
    write(&fixture, "exact.rs", &source);
    write(&fixture, "empty.rs", "");
    write(&fixture, "broken.rs", "fn incomplete(");
    write(&fixture, "plain.rs", "use std::io;");
    write(&fixture, "fallback.go", "package fallback");
    let report = fixture
        .location
        .synchronize(&IndexOptions::default())
        .unwrap();
    assert_eq!(
        (report.added, report.status.file_count, report.reprocessed),
        (5, 5, 5)
    );
    assert!(report.status.last_indexed_at.unwrap().ends_with('Z'));

    let connection = fixture.location.connect(false).unwrap();
    let statuses: Vec<(String, String, Option<String>, i64)> = connection
        .prepare(
            "SELECT display_path, parse_status, language,
                (SELECT count(*) FROM chunks WHERE file_id = files.id)
         FROM files ORDER BY display_path",
        )
        .unwrap()
        .query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(statuses[0].1, "recovered");
    assert_eq!(
        statuses[1],
        ("empty.rs".into(), "parsed".into(), Some("rust".into()), 0)
    );
    assert_eq!(
        statuses[3],
        ("fallback.go".into(), "unsupported".into(), None, 1)
    );
    assert_eq!(statuses[4].3, 1);

    let (kind, start, end, line, node): (String, i64, i64, i64, String) = connection.query_row(
        "SELECT kind, start_byte, end_byte, line, node_kind FROM diagnostics
         JOIN files ON file_id = files.id WHERE display_path = 'broken.rs' ORDER BY ordinal LIMIT 1",
        [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    ).unwrap();
    assert!(matches!(kind.as_str(), "unexpected" | "missing"));
    assert!(0 <= start && start <= end && end <= "fn incomplete(".len() as i64);
    assert_eq!(line, 1);
    assert!(!node.is_empty());

    let expected = source.trim_matches(['\r', '\n']);
    connection.query_row(
        "SELECT chunks.content, chunks.start_line, chunks.end_line, chunks.start_byte,
                chunks.end_byte, chunks.content_hash, chunks.documentation, chunks.documentation_ranges,
                files.content_hash, chunks.symbol_kind, chunks.is_async
         FROM chunks JOIN files ON file_id = files.id WHERE qualified_name = 'exact'",
        [], |row| {
            use ring::digest::{digest, SHA256};
            assert_eq!(row.get::<_, String>(0)?, expected);
            assert_eq!((row.get::<_, i64>(1)?, row.get::<_, i64>(2)?), (2, 3));
            assert_eq!((row.get::<_, i64>(3)?, row.get::<_, i64>(4)?), (1, 1 + expected.len() as i64));
            assert_eq!(row.get::<_, Vec<u8>>(5)?, digest(&SHA256, expected.as_bytes()).as_ref());
            assert_eq!(row.get::<_, String>(6)?.trim_end(), doc);
            let ranges: serde_json::Value = serde_json::from_str(&row.get::<_, String>(7)?).unwrap();
            assert_eq!(ranges[0]["start_line"], 2);
            assert_eq!(row.get::<_, Vec<u8>>(8)?, digest(&SHA256, source.as_bytes()).as_ref());
            assert_eq!(row.get::<_, String>(9)?, "function");
            assert!(row.get::<_, bool>(10)?);
            Ok(())
        },
    ).unwrap();
    assert_eq!(
        hits(
            &connection,
            "documentation:persisted AND qualified_name:exact AND display_path:rs"
        ),
        1
    );
}

#[test]
fn synchronizes_changes_without_parsing_or_rewriting_unchanged_files() {
    let fixture = Fixture::new();
    let location = &fixture.location;
    let options = IndexOptions::default();
    write(&fixture, "old.rs", "fn removedword() {}");
    write(
        &fixture,
        "changed.rs",
        "fn previousword() {}\nfn incomplete(",
    );
    write(&fixture, "stable.rs", "fn stableword() {}");
    location.synchronize(&options).unwrap();
    let connection = location.connect(true).unwrap();
    connection.execute_batch(
        "CREATE TRIGGER protect_stable_file BEFORE DELETE ON files WHEN old.display_path = 'stable.rs'
             BEGIN SELECT RAISE(ABORT, 'rewrote stable file'); END;
         CREATE TRIGGER protect_stable_chunk BEFORE UPDATE ON chunks WHEN old.display_path = 'stable.rs'
             BEGIN SELECT RAISE(ABORT, 'rewrote stable chunk'); END;",
    ).unwrap();

    write(&fixture, "changed.rs", "fn modifiedword() {}");
    write(&fixture, "new.rs", "fn addedword() {}");
    fs::remove_file(fixture.root.join("old.rs")).unwrap();
    let scan = scan_repository(location.root(), &options.scan).unwrap();
    let report = location
        .synchronize_with(&options, || {
            fs::remove_file(fixture.root.join("stable.rs")).unwrap();
            Ok(scan)
        })
        .unwrap();
    assert_eq!(
        (
            report.added,
            report.modified,
            report.removed,
            report.unchanged,
            report.reprocessed
        ),
        (1, 1, 1, 1, 2)
    );
    assert_eq!(hits(&connection, "removedword OR previousword"), 0);
    assert_eq!(
        hits(&connection, "addedword OR modifiedword OR stableword"),
        3
    );
    assert_eq!(
        connection
            .query_row("SELECT count(*) FROM diagnostics", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );

    write(&fixture, "stable.rs", "fn stableword() {}");
    let report = location.synchronize(&options).unwrap();
    assert_eq!((report.unchanged, report.reprocessed), (3, 0));
}

#[test]
fn refuses_partial_and_stale_inventories_without_changing_index() {
    let fixture = Fixture::new();
    let location = &fixture.location;
    let options = IndexOptions::default();
    write(&fixture, "a.rs", "fn oldalpha() {}");
    write(&fixture, "z.rs", "fn oldomega() {}");
    let before = location.synchronize(&options).unwrap().status;
    let connection = location.connect(false).unwrap();
    let result = location.synchronize_with(&options, || {
        Ok(ScanReport {
            inventory: FileInventory::new(),
            issues: vec![ScanIssue {
                path: Some("unreadable.rs".into()),
                error: anyhow::anyhow!("permission denied"),
            }],
        })
    });
    let error = format!("{:#}", result.unwrap_err());
    assert!(error.contains("Incomplete") && error.contains("unreadable.rs: permission denied"));
    assert_eq!(location.status().unwrap(), before);

    write(&fixture, "a.rs", "fn newalpha() {}");
    write(&fixture, "z.rs", "fn newomega() {}");
    let scan = scan_repository(location.root(), &options.scan).unwrap();
    let result = location.synchronize_with(&options, || {
        write(&fixture, "z.rs", "fn badomega() {}");
        Ok(scan)
    });
    assert!(format!("{:#}", result.unwrap_err()).contains("Stale inventory for z.rs"));
    assert_eq!(location.status().unwrap(), before);
    assert_eq!(hits(&connection, "oldalpha OR oldomega"), 2);
    assert_eq!(hits(&connection, "newalpha OR newomega OR badomega"), 0);
}

#[test]
fn failed_rebuild_rolls_back_then_recovers_with_new_settings() {
    let fixture = Fixture::new();
    let location = &fixture.location;
    write(&fixture, "old.rs", "fn beforeword() {}");
    let before = location
        .synchronize(&IndexOptions::default())
        .unwrap()
        .status;
    let connection = location.connect(true).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER fail_late BEFORE UPDATE ON repository
         BEGIN SELECT RAISE(ABORT, 'injected commit failure'); END;",
        )
        .unwrap();
    fs::remove_file(fixture.root.join("old.rs")).unwrap();
    write(&fixture, "new.rs", "fn afterword() {}");
    let mut options = IndexOptions {
        chunk: ChunkOptions::new(120).unwrap(),
        ..IndexOptions::default()
    };
    assert!(format!("{:#}", location.synchronize(&options).unwrap_err()).contains("--rebuild"));
    options.rebuild = true;
    assert!(format!("{:#}", location.synchronize(&options).unwrap_err())
        .contains("injected commit failure"));
    assert_eq!(location.status().unwrap(), before);
    assert_eq!(
        (
            hits(&connection, "beforeword"),
            hits(&connection, "afterword")
        ),
        (1, 0)
    );

    connection.execute_batch("DROP TRIGGER fail_late;").unwrap();
    let report = location.synchronize(&options).unwrap();
    assert_eq!(
        (report.added, report.removed, report.reprocessed),
        (1, 1, 1)
    );
    assert_eq!(
        (
            hits(&connection, "beforeword"),
            hits(&connection, "afterword")
        ),
        (0, 1)
    );
    assert_eq!(location.synchronize(&options).unwrap().reprocessed, 1);
    options.rebuild = false;
    assert_eq!(location.synchronize(&options).unwrap().unchanged, 1);
}

#[test]
fn preserves_corrupt_database_and_reports_lock_contention() {
    let fixture = Fixture::new();
    let location = &fixture.location;
    let connection = location.connect(true).unwrap();
    connection.execute_batch("BEGIN IMMEDIATE").unwrap();
    let error = format!(
        "{:#}",
        location.synchronize(&IndexOptions::default()).unwrap_err()
    );
    assert!(
        error.contains("retry") && error.contains("locked"),
        "{error}"
    );
    connection.execute_batch("ROLLBACK").unwrap();
    drop(connection);
    write(&fixture, "test.rs", "fn sample() {}");
    let corrupt = b"not a sqlite database";
    fs::write(location.database_path(), corrupt).unwrap();
    let error = format!(
        "{:#}",
        location
            .synchronize(&IndexOptions {
                rebuild: true,
                ..IndexOptions::default()
            })
            .unwrap_err()
    );
    assert!(
        error.contains("corrupt") && error.contains("not a database"),
        "{error}"
    );
    assert_eq!(fs::read(location.database_path()).unwrap(), corrupt);
}

#[cfg(unix)]
#[test]
fn native_path_identity_distinguishes_same_lossy_display() {
    use crate::search::chunker::ChunkedFile;
    use ring::digest::{digest, SHA256};
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    let fixture = Fixture::new();
    let location = &fixture.location;
    location.initialize().unwrap();
    let first = OsStr::from_bytes(b"\xff.rs");
    let second = OsStr::from_bytes(b"\xfe.rs");
    let source = "fn same() {}";
    let content_hash: [u8; 32] = digest(&SHA256, source.as_bytes())
        .as_ref()
        .try_into()
        .unwrap();
    let record = || FileRecord {
        size_bytes: source.len() as u64,
        content_hash,
        extension: "rs".into(),
    };
    let connection = location.connect(true).unwrap();
    for path in [Path::new(first), Path::new(second)] {
        super::store_file(
            &connection,
            path,
            &record(),
            ChunkedFile {
                status: ParseStatus::Parsed,
                chunks: Vec::new(),
            },
        )
        .unwrap();
    }
    let (native, display): (i64, i64) = connection
        .query_row(
            "SELECT count(DISTINCT path), count(DISTINCT display_path) FROM files",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((native, display), (2, 1));
    drop(connection);

    let mut inventory = FileInventory::new();
    inventory.insert(PathBuf::from(second), record());
    let options = IndexOptions::default();
    let result = location
        .synchronize_with(&options, || {
            Ok(ScanReport {
                inventory,
                issues: Vec::new(),
            })
        })
        .unwrap();
    assert_eq!((result.removed, result.unchanged), (1, 1));
    let connection = location.connect(false).unwrap();
    let remaining: Vec<u8> = connection
        .query_row("SELECT path FROM files", [], |row| row.get(0))
        .unwrap();
    assert_eq!(remaining, second.as_bytes());
}

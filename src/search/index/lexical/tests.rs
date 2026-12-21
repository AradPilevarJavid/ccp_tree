use super::*;
use crate::search::index::{database::tests::Fixture, IndexOptions};
use std::fs;

fn fixture(files: &[(&str, &str)]) -> Fixture {
    let fixture = Fixture::new();
    for (path, source) in files {
        let path = fixture.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    fixture
        .location
        .synchronize(&IndexOptions::default())
        .unwrap();
    fixture
}

#[test]
fn matches_identifiers_prefixes_punctuation_phrases_and_common_words() {
    let fixture = fixture(&[
        (
            "handlers.rs",
            "fn authenticate_user() {}\nfn handleRequest() {}\n",
        ),
        (
            "notes.py",
            "# request validation\n# authentication and request routing\n",
        ),
        ("unrelated.py", "# validation of a request\n"),
    ]);
    let search = |query| {
        fixture
            .location
            .search_lexical(query, &SearchOptions::default())
            .unwrap()
    };
    for query in [
        "authenticate_user",
        "authen_us",
        "::authenticate_user()",
        "authenticate-user",
    ] {
        let results = search(query);
        assert_eq!(results.len(), 1, "{query}");
        assert_eq!(results[0].symbol_name.as_deref(), Some("authenticate_user"));
    }
    assert_eq!(
        search("handleReq")[0].symbol_name.as_deref(),
        Some("handleRequest")
    );
    let phrase = search("\"request validation\"");
    assert_eq!(phrase.len(), 1);
    assert_eq!(phrase[0].display_path, "notes.py");
    assert!(phrase[0].snippet.contains("[request validation]"));
    assert_eq!(search("request validation").len(), 2);
    assert_eq!(search("and")[0].display_path, "notes.py");

    for query in [
        "  ",
        "+?***",
        "\"\"",
        "missing",
        "' OR 1=1 --",
        "content:missing",
        "NEAR(missing)",
    ] {
        assert!(search(query).is_empty(), "{query}");
    }
    assert!(fixture
        .location
        .search_lexical("\"unclosed", &SearchOptions::default())
        .unwrap_err()
        .to_string()
        .contains("Unclosed"));
    assert!(fixture
        .location
        .search_lexical(&"word ".repeat(65), &SearchOptions::default())
        .is_err());
    assert!(fixture
        .location
        .search_lexical(&"x".repeat(4097), &SearchOptions::default())
        .is_err());
}

#[test]
fn filters_paths_and_orders_ties_before_applying_the_limit() {
    let fixture = fixture(&[
        ("src/b.rs", "fn anchor() {}"),
        ("src/a.rs", "\n\nfn anchor() {\n}\n"),
        ("src2/b.rs", "fn anchor() {}"),
    ]);
    let search = |path, limit| {
        fixture
            .location
            .search_lexical("anchor", &SearchOptions { path, limit })
    };
    let results = search(Some("./src/".into()), 10).unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(
        results[0].display_path,
        Path::new("src").join("a.rs").display().to_string()
    );
    assert_eq!(
        results[0].path_key,
        Path::new("src").join("a.rs").as_os_str().as_encoded_bytes()
    );
    assert_eq!(
        (results[0].start_line, results[0].end_line, results[0].rank),
        (3, 4, 1)
    );
    assert!(results[0].snippet.contains("[anchor]"));
    assert_eq!(results[0].score, results[1].score);
    assert_eq!(results[1].rank, 2);
    assert_eq!(search(Some("src".into()), 1).unwrap(), results[..1]);
    assert_eq!(
        search(Some("src/b.rs".into()), 10).unwrap()[0].display_path,
        Path::new("src").join("b.rs").display().to_string()
    );
    assert!(search(Some("../src".into()), 10).is_err());
    assert!(search(Some(fixture.root.clone()), 10).is_err());
    assert!(search(None, 0).is_err());
    assert!(search(None, MAX_SEARCH_LIMIT + 1).is_err());
}

#[test]
fn coalesces_repeated_pieces_and_keeps_distinct_overlapping_symbols() {
    let fixture = Fixture::new();
    let source = "class Engine:\n    def start(self):\n        needle()\n        needle()\n        needle()\n        needle()\n        needle()\n    def stop(self):\n        needle()\n";
    fs::write(fixture.root.join("engine.py"), source).unwrap();
    let options = IndexOptions {
        chunk: crate::search::chunker::ChunkOptions::new(30).unwrap(),
        ..IndexOptions::default()
    };
    fixture.location.synchronize(&options).unwrap();
    let all = fixture
        .location
        .search_lexical("needle", &SearchOptions::default())
        .unwrap();
    let names: Vec<_> = all
        .iter()
        .filter_map(|result| result.qualified_name.as_deref())
        .collect();
    assert!(names.contains(&"Engine"));
    assert!(names.contains(&"Engine.start"));
    assert!(names.contains(&"Engine.stop"));
    let parsed = fixture.location.connect(false).unwrap();
    let matching: usize = parsed
        .query_row(
            "SELECT count(*) FROM chunk_fts WHERE chunk_fts MATCH 'needle'",
            [],
            |row| row.get::<_, u32>(0).map(|count| count as usize),
        )
        .unwrap();
    assert!(all.len() < matching, "{all:?}");
}

#[cfg(unix)]
#[test]
fn filters_native_paths_even_when_display_names_collide() {
    use ring::digest::{digest, SHA256};
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let fixture = Fixture::new();
    let location = &fixture.location;
    location.initialize().unwrap();
    let name = OsStr::from_bytes(b"\xff.rs");
    let other = OsStr::from_bytes(b"\xfe.rs");
    let source = "fn native_name() {}";
    let content_hash: [u8; 32] = digest(&SHA256, source.as_bytes())
        .as_ref()
        .try_into()
        .unwrap();
    let connection = location.connect(true).unwrap();
    for (index, path) in [name, other].into_iter().enumerate() {
        let display_path = Path::new(path).to_string_lossy();
        connection
            .execute(
                "INSERT INTO files
                     (repository_id, path, display_path, size_bytes, content_hash, extension, language, parse_status)
                 VALUES ((SELECT id FROM repository WHERE singleton = 1), ?1, ?2, ?3, ?4, 'rs', 'rust', 'parsed')",
                rusqlite::params![
                    path.as_bytes(),
                    display_path,
                    source.len() as i64,
                    content_hash.as_slice(),
                ],
            )
            .unwrap();
        let file_id = connection.last_insert_rowid();
        let chunk_id = [index as u8 + 1; 32];
        connection
            .execute(
                "INSERT INTO chunks
                     (id, file_id, display_path, language, symbol_kind, symbol_name, qualified_name,
                      parent_symbol, is_async, start_line, end_line, start_byte, end_byte, content,
                      content_hash, documentation_ranges, documentation)
                 VALUES (?1, ?2, ?3, 'rust', 'function', 'native_name', 'native_name', NULL,
                         0, 1, 1, 0, ?4, ?5, ?6, '[]', '')",
                rusqlite::params![
                    chunk_id.as_slice(),
                    file_id,
                    display_path,
                    source.len() as i64,
                    source,
                    content_hash.as_slice(),
                ],
            )
            .unwrap();
    }
    drop(connection);
    let results = location
        .search_lexical(
            "native_name",
            &SearchOptions {
                path: Some(name.into()),
                ..SearchOptions::default()
            },
        )
        .unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].path_key, name.as_bytes());
}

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
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let fixture = Fixture::new();
    let name = OsStr::from_bytes(b"\xff.rs");
    for path in [name, OsStr::from_bytes(b"\xfe.rs")] {
        fs::write(fixture.root.join(path), "fn native_name() {}").unwrap();
    }
    fixture
        .location
        .synchronize(&IndexOptions::default())
        .unwrap();
    let results = fixture
        .location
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

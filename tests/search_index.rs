use std::fs;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture {
    directory: PathBuf,
    home: PathBuf,
    repo: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let directory = loop {
            let candidate = std::env::temp_dir().join(format!(
                "ccp-index-cli-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&candidate) {
                Ok(()) => break candidate,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{error}"),
            }
        };
        let home = directory.join("home");
        let repo = directory.join("repo");
        fs::create_dir(&home).unwrap();
        fs::create_dir(&repo).unwrap();
        Self {
            directory,
            home,
            repo,
        }
    }

    fn ccp(&self, cwd: &Path) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_ccp"));
        cmd.current_dir(cwd)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("XDG_CACHE_HOME", self.home.join("cache"));
        cmd
    }

    fn command(&self, cwd: &Path) -> Command {
        let mut cmd = self.ccp(cwd);
        cmd.arg("index");
        cmd
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn stdout(result: Output) -> String {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

fn database(output: &str) -> PathBuf {
    output
        .lines()
        .find_map(|line| line.strip_prefix("Index: "))
        .map(PathBuf::from)
        .unwrap()
}

#[test]
fn search_json_preserves_order_and_source_locations_and_reports_errors_separately() {
    let fixture = Fixture::new();
    fs::write(fixture.repo.join("a.rs"), "\nfn check() {}\n").unwrap();
    fs::write(fixture.repo.join("b.rs"), "fn check() {}\n").unwrap();
    let search = |query: &str, args: &[&str]| {
        fixture
            .ccp(&fixture.repo)
            .args(["search", query, "--lexical-only", "--json"])
            .args(args)
            .output()
            .unwrap()
    };
    let missing = search("check", &[]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("No index"));

    stdout(fixture.command(&fixture.repo).output().unwrap());
    let result = stdout(search("check", &[]));
    assert_eq!(result, stdout(search("check", &[])));
    let json: serde_json::Value = serde_json::from_str(&result).unwrap();
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["mode"], "lexical");
    let hits = json["results"].as_array().unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0]["path"], "a.rs");
    assert_eq!(hits[0]["start_line"], 2);
    assert_eq!(hits[0]["end_line"], 2);
    assert_eq!(hits[0]["symbol"], "check");
    assert_eq!(hits[0]["symbol_kind"], "function");
    assert_eq!(hits[0]["rank"], 1);
    assert_eq!(hits[0]["lexical_rank"], 1);
    assert!(hits[0]["semantic_rank"].is_null());
    assert!(hits[0]["score"].is_number());
    assert_eq!(hits[1]["path"], "b.rs");

    let result = stdout(search("check", &["--path", "b.rs", "--limit", "1"]));
    let json: serde_json::Value = serde_json::from_str(&result).unwrap();
    assert_eq!(json["results"].as_array().unwrap().len(), 1);
    assert_eq!(json["results"][0]["path"], "b.rs");
    let result = stdout(search("nothingmatches", &[]));
    let json: serde_json::Value = serde_json::from_str(&result).unwrap();
    assert!(json["results"].as_array().unwrap().is_empty());
}

#[test]
fn indexes_empty_and_mixed_repositories_with_scanner_limits() {
    let fixture = Fixture::new();
    let index = || {
        fixture
            .command(&fixture.repo)
            .args(["--max-size", "256", "--exclude", "excluded.rs"])
            .output()
            .unwrap()
    };
    let empty = stdout(index());
    assert!(empty.contains("0 files, 0 chunks"));
    fs::write(fixture.repo.join(".ignore"), "ignored.rs\n").unwrap();
    for name in ["ignored.rs", "excluded.rs"] {
        fs::write(fixture.repo.join(name), "fn filtered() {}").unwrap();
    }
    fs::write(fixture.repo.join("oversized.rs"), "x".repeat(257)).unwrap();
    fs::write(
        fixture.repo.join("fallback.go"),
        "package mixed\nfunc fallback() {}\n",
    )
    .unwrap();
    fs::write(
        fixture.repo.join("malformed.rs"),
        "fn usable() {}\nfn broken(\n",
    )
    .unwrap();
    for number in 0..256 {
        fs::write(
            fixture.repo.join(format!("source_{number}.rs")),
            format!("fn sample_{number}() {{}}"),
        )
        .unwrap();
    }
    let report = stdout(index());
    assert!(report.contains("258 files"), "{report}");
    let connection = rusqlite::Connection::open(database(&report)).unwrap();
    let diagnostics: i64 = connection
        .query_row("SELECT count(*) FROM diagnostics", [], |row| row.get(0))
        .unwrap();
    assert!(diagnostics > 0);
    for (query, expected) in [
        ("fallback", "fallback.go:1-2"),
        ("usable", "malformed.rs:1-1"),
        ("filtered", "No matching indexed code."),
    ] {
        assert!(stdout(
            fixture
                .ccp(&fixture.repo)
                .args(["search", query, "--lexical-only"])
                .output()
                .unwrap()
        )
        .contains(expected));
    }
}

#[test]
fn readers_see_committed_index_while_a_writer_is_blocked() {
    use std::process::Stdio;

    let fixture = Fixture::new();
    let path = fixture.repo.join("source.rs");
    fs::write(&path, "fn original() {}").unwrap();
    let db = database(&stdout(fixture.command(&fixture.repo).output().unwrap()));
    let guard = rusqlite::Connection::open(&db).unwrap();
    guard.execute_batch("BEGIN IMMEDIATE").unwrap();
    fs::write(&path, "fn replacement() {}").unwrap();
    let writer = fixture
        .command(&fixture.repo)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let search = |query: &str| {
        stdout(
            fixture
                .ccp(&fixture.repo)
                .args(["search", query, "--lexical-only"])
                .output()
                .unwrap(),
        )
    };
    assert!(search("original").contains("function original"));
    let blocked = writer.wait_with_output().unwrap();
    assert!(!blocked.status.success());
    assert!(String::from_utf8_lossy(&blocked.stderr).contains("retry"));
    assert!(search("replacement").contains("No matching indexed code."));
    guard.execute_batch("ROLLBACK").unwrap();

    let writer = fixture
        .command(&fixture.repo)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let competing = fixture.command(&fixture.repo).output().unwrap();
    let first = stdout(writer.wait_with_output().unwrap());
    let second = stdout(competing);
    assert_eq!(
        first.contains("1 modified") as u8 + second.contains("1 modified") as u8,
        1
    );
    assert!(search("replacement").contains("function replacement"));
    assert!(search("original").contains("No matching indexed code."));
}

#[test]
fn killed_writer_leaves_the_previous_index_readable_and_rebuildable() {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let fixture = Fixture::new();
    let source = fixture.repo.join("source.rs");
    fs::write(&source, "fn original() {}").unwrap();
    let db = database(&stdout(fixture.command(&fixture.repo).output().unwrap()));
    let journal = db.with_file_name("index.db-journal");
    let guard = rusqlite::Connection::open(&db).unwrap();
    guard
        .execute_batch("BEGIN; SELECT count(*) FROM chunks;")
        .unwrap();
    fs::write(&source, "fn replacement() {}").unwrap();
    let mut writer = fixture
        .command(&fixture.repo)
        .arg("--rebuild")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let saw_journal = loop {
        if journal.is_file() {
            break true;
        }
        if writer.try_wait().unwrap().is_some() || Instant::now() >= deadline {
            break false;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let killed = writer.kill();
    let status = writer.wait().unwrap();
    assert!(saw_journal, "writer never created a rollback journal");
    killed.unwrap();
    assert!(!status.success());
    guard.execute_batch("ROLLBACK").unwrap();
    let search = |query: &str| {
        stdout(
            fixture
                .ccp(&fixture.repo)
                .args(["search", query, "--lexical-only"])
                .output()
                .unwrap(),
        )
    };
    assert!(search("original").contains("function original"));
    assert!(search("replacement").contains("No matching indexed code."));
    stdout(
        fixture
            .command(&fixture.repo)
            .arg("--rebuild")
            .output()
            .unwrap(),
    );
    assert!(search("replacement").contains("function replacement"));
}

#[test]
fn indexes_current_directory_and_reports_status_rebuild_and_changes() {
    let fixture = Fixture::new();
    let run = |args: &[&str]| {
        fixture
            .command(&fixture.repo)
            .args(["--index-dir", "../indexes"])
            .args(args)
            .output()
            .unwrap()
    };
    let missing = run(&["--status"]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("No index"));
    assert!(!fixture.directory.join("indexes").exists());

    fs::write(fixture.repo.join("source.rs"), "fn sample() {}").unwrap();
    let output = stdout(run(&[]));
    assert!(output.contains("1 files, 1 chunks (1 added"));
    let path = database(&output);
    assert!(path.is_file());
    assert!(stdout(run(&[])).contains("1 unchanged; 0 processed"));
    assert!(stdout(run(&["--rebuild"])).contains("0 unchanged; 1 processed"));

    let output = stdout(run(&["--status"]));
    assert_eq!(database(&output), path);
    for key in [
        "Repository: ",
        "Files: 1",
        "Chunks: 1",
        "Schema version: 2",
        "Last successful indexing: ",
    ] {
        assert!(output.contains(key), "{output}");
    }
    fs::remove_file(fixture.repo.join("source.rs")).unwrap();
    assert!(stdout(run(&["--status"])).contains("Files: 1"));
    assert!(stdout(run(&[])).contains("1 removed"));
    assert!(!run(&["--status", "--rebuild"]).status.success());
}

#[test]
fn quiet_index_keeps_the_report_and_suppresses_progress() {
    let fixture = Fixture::new();
    let quiet = |args: &[&str]| fixture.command(&fixture.repo).args(args).output().unwrap();
    let result = quiet(&["--quiet"]);
    assert!(result.stderr.is_empty());
    assert!(stdout(result).contains("0 files, 0 chunks"));
    fs::write(fixture.home.join(".ccprc"), "quiet = true\n").unwrap();
    let result = quiet(&[]);
    assert!(result.stderr.is_empty());
    assert!(stdout(result).contains("0 files, 0 chunks"));
}

#[cfg(not(feature = "semantic-fastembed"))]
#[test]
fn disabled_semantics_has_actionable_errors() {
    let fixture = Fixture::new();
    stdout(fixture.command(&fixture.repo).output().unwrap());
    for args in [
        &["index", "--embeddings"][..],
        &["search", "code", "--json"][..],
        &["search", "code", "--semantic-only"][..],
        &["explain", "code"][..],
    ] {
        let error = fixture.ccp(&fixture.repo).args(args).output().unwrap();
        assert_eq!(error.status.code(), Some(1));
        assert!(error.stdout.is_empty());
        assert!(String::from_utf8_lossy(&error.stderr).contains("semantic-fastembed"));
    }
}

#[test]
fn incompatible_index_is_preserved_and_can_be_recovered_in_a_new_directory() {
    let fixture = Fixture::new();
    fs::write(fixture.repo.join("source.rs"), "fn sample() {}").unwrap();
    let db = database(&stdout(fixture.command(&fixture.repo).output().unwrap()));
    let connection = rusqlite::Connection::open(&db).unwrap();
    connection
        .pragma_update(None, "user_version", 1000)
        .unwrap();
    let rebuild = fixture
        .command(&fixture.repo)
        .arg("--rebuild")
        .output()
        .unwrap();
    assert_eq!(rebuild.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rebuild.stderr).contains("Incompatible index schema"));
    let version: u32 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 1000);

    let fresh = fixture.directory.join("fresh");
    stdout(
        fixture
            .command(&fixture.repo)
            .arg("--index-dir")
            .arg(&fresh)
            .output()
            .unwrap(),
    );
    let result = fixture
        .ccp(&fixture.repo)
        .args(["search", "sample", "--lexical-only", "--index-dir"])
        .arg(fresh)
        .output()
        .unwrap();
    assert!(stdout(result).contains("source.rs:1-1"));
}

#[test]
fn index_config_uses_selected_root_and_cli_overrides_global_and_local() {
    let fixture = Fixture::new();
    let run = |args: &[&str]| {
        stdout(
            fixture
                .command(&fixture.directory)
                .arg(&fixture.repo)
                .args(args)
                .output()
                .unwrap(),
        )
    };
    fs::write(fixture.repo.join("one.rs"), "fn one() {}").unwrap();
    fs::write(fixture.repo.join("two.rs"), "fn two() {}").unwrap();
    fs::write(
        fixture.repo.join(".ccprc"),
        "index_dir = '../local-indexes'\nexclude = ['two.rs']\n",
    )
    .unwrap();
    let local = run(&[]);
    assert!(database(&local).canonicalize().unwrap().starts_with(
        fixture
            .directory
            .join("local-indexes")
            .canonicalize()
            .unwrap()
    ));
    assert!(local.contains("1 files, 1 chunks"));

    fs::write(
        fixture.home.join(".ccprc"),
        "index_dir = 'global-indexes'\nexclude = []\n",
    )
    .unwrap();
    let global = run(&[]);
    assert!(database(&global).starts_with(fixture.home.join("global-indexes")));
    assert!(global.contains("2 files, 2 chunks"));

    let explicit = run(&["--index-dir", "explicit", "--exclude", "one.rs"]);
    assert!(database(&explicit)
        .canonicalize()
        .unwrap()
        .starts_with(fixture.directory.join("explicit").canonicalize().unwrap()));
    assert!(explicit.contains("1 files, 1 chunks"));
    assert_eq!(database(&run(&["--status"])), database(&global));
}

#[test]
fn search_uses_existing_index_and_displays_ranked_snippets() {
    let fixture = Fixture::new();
    let search = |args: &[&str]| {
        fixture
            .ccp(&fixture.directory)
            .arg("search")
            .arg("--root")
            .arg(&fixture.repo)
            .args(args)
            .output()
            .unwrap()
    };
    let missing = search(&["authentication middleware", "--lexical-only"]);
    assert!(!missing.status.success());
    let error = String::from_utf8_lossy(&missing.stderr);
    assert!(
        error.contains("No index") && error.contains("ccp index"),
        "{error}"
    );

    fs::write(fixture.repo.join(".ccprc"), "index_dir = '../indexes'\n").unwrap();
    fs::write(
        fixture.repo.join("auth.rs"),
        "\n/// Handles authentication middleware.\nfn authentication_middleware() {}\n",
    )
    .unwrap();
    fs::write(
        fixture.repo.join("other.py"),
        "# External authentication middleware notes\n",
    )
    .unwrap();
    stdout(fixture.command(&fixture.repo).output().unwrap());
    fs::remove_file(fixture.repo.join("auth.rs")).unwrap();

    let result = stdout(search(&[
        "authentication middleware",
        "--lexical-only",
        "--path",
        "auth.rs",
        "--limit",
        "1",
    ]));
    assert!(
        result.contains("1. auth.rs:2-3  function authentication_middleware"),
        "{result}"
    );
    assert!(
        result.contains("[authentication]")
            && result.contains("[middleware]")
            && !result.contains("other.py"),
        "{result}"
    );
    assert!(
        stdout(search(&["noindexedcode", "--lexical-only"])).contains("No matching indexed code.")
    );
    let query_error = search(&["\"unclosed", "--lexical-only"]);
    assert!(!query_error.status.success());
    assert!(String::from_utf8_lossy(&query_error.stderr).contains("Unclosed quoted phrase"));
}

#[cfg(feature = "semantic-fastembed")]
#[test]
fn hybrid_is_default_and_semantic_only_skips_fts_query_parsing() {
    let fixture = Fixture::new();
    fs::write(fixture.repo.join("auth.rs"), "fn authentication() {}\n").unwrap();
    stdout(fixture.command(&fixture.repo).output().unwrap());
    let search = |args: &[&str]| {
        let output = fixture
            .ccp(&fixture.repo)
            .arg("search")
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        String::from_utf8(output.stderr).unwrap()
    };
    assert!(search(&["authentication"]).contains("ccp index --embeddings"));
    assert!(search(&["\"unclosed"]).contains("Unclosed quoted phrase"));
    assert!(search(&["\"unclosed", "--semantic-only"]).contains("ccp index --embeddings"));
    assert!(
        search(&["authentication", "--lexical-only", "--semantic-only"])
            .contains("cannot be used with")
    );
}

#[cfg(feature = "semantic-fastembed")]
#[test]
fn remote_explain_requires_opt_in_before_credentials_or_retrieval() {
    let fixture = Fixture::new();
    fs::write(
        fixture.repo.join(".ccprc"),
        "[llm]\nprovider = 'openai-compatible'\nmodel = 'fixture'\nendpoint = 'https://example.test/v1'\napi_key_env = 'CCP_FIXTURE_MISSING_KEY'\n",
    ).unwrap();
    let explain = |args: &[&str]| {
        let output = fixture
            .ccp(&fixture.repo)
            .args(["explain", "DO_NOT_ECHO_QUESTION"])
            .args(args)
            .env_remove("CCP_FIXTURE_MISSING_KEY")
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let message = String::from_utf8(output.stderr).unwrap();
        assert!(!message.contains("DO_NOT_ECHO_QUESTION"));
        message
    };
    assert!(explain(&[]).contains("requires --allow-remote"));
    assert!(explain(&["--allow-remote"]).contains("API key environment variable"));
}

#[test]
fn indexing_and_search_make_no_llm_connections() {
    let fixture = Fixture::new();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    fs::write(
        fixture.repo.join(".ccprc"),
        format!(
            "[llm]\nprovider = 'ollama'\nmodel = 'fixture'\nendpoint = 'http://{}'\ntimeout_secs = 1\n",
            listener.local_addr().unwrap()
        ),
    )
    .unwrap();
    fs::write(fixture.repo.join("auth.rs"), "fn check_token() {}\n").unwrap();

    let run = |args: &[&str]| {
        let output = fixture.ccp(&fixture.repo).args(args).output().unwrap();
        match listener.accept() {
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            result => panic!("expected no LLM connection from {args:?}, got {result:?}"),
        }
        output
    };

    assert!(stdout(run(&["index"])).contains("1 files, 1 chunks"));
    assert!(stdout(run(&["search", "check_token", "--lexical-only"]))
        .contains("auth.rs:1-1  function check_token"));

    #[cfg(feature = "semantic-fastembed")]
    for args in [
        &["search", "check_token"][..],
        &["search", "check_token", "--semantic-only"][..],
    ] {
        let output = run(args);
        assert!(!output.status.success(), "{args:?}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("run ccp index --embeddings"),
            "{args:?}: {output:?}"
        );
    }
}

#[test]
fn indexing_and_search_ignore_llm_settings() {
    let fixture = Fixture::new();
    fs::write(
        fixture.repo.join(".ccprc"),
        "[llm]\nprovider = 'openai-compatible'\nmodel = 'fixture'\nendpoint = 'not-an-available-endpoint'\napi_key_env = 'CCP_FIXTURE_MISSING_KEY'\n",
    ).unwrap();
    fs::write(fixture.repo.join("auth.rs"), "fn check_token() {}\n").unwrap();
    stdout(fixture.command(&fixture.repo).output().unwrap());
    let output = fixture
        .ccp(&fixture.repo)
        .args(["search", "check_token", "--lexical-only"])
        .output()
        .unwrap();
    assert!(output.stderr.is_empty(), "{output:?}");
    assert!(stdout(output).contains("auth.rs:1-1  function check_token"));

    #[cfg(feature = "semantic-fastembed")]
    {
        let output = fixture
            .ccp(&fixture.repo)
            .args(["search", "check_token"])
            .output()
            .unwrap();
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            error.contains("ccp index --embeddings") && !error.contains("LLM"),
            "{error}"
        );
    }
}

#[test]
fn hybrid_fuses_mocked_semantic_candidates_and_reports_stale_embeddings() {
    use ccp_tree::search::{
        embedding::{EmbeddingModel, EmbeddingProvider},
        index::{EmbeddingUpdate, IndexLocation, IndexOptions, SearchOptions, DEFAULT_RRF_K},
    };

    struct Mock(EmbeddingModel, usize);
    impl EmbeddingProvider for Mock {
        fn model(&self) -> &EmbeddingModel {
            &self.0
        }

        fn embed_batch(&mut self, inputs: &[String]) -> anyhow::Result<Vec<Vec<f32>>> {
            self.1 += 1;
            Ok(inputs
                .iter()
                .map(|input| {
                    if input.contains("authorize") || input == "authentication" {
                        vec![1.0, 0.0]
                    } else {
                        vec![1.0, 1.0]
                    }
                })
                .collect())
        }
    }

    let fixture = Fixture::new();
    let index =
        IndexLocation::resolve(&fixture.repo, Some(&fixture.directory.join("index"))).unwrap();
    fs::create_dir(fixture.repo.join("api")).unwrap();
    let source = "\n/// authentication\nfn check_token() {}\n";
    fs::write(fixture.repo.join("api/auth.rs"), source).unwrap();
    fs::write(fixture.repo.join("api/guard.rs"), "fn authorize() {}\n").unwrap();
    fs::write(fixture.repo.join("other.rs"), "fn authorize() {}\n").unwrap();
    index.synchronize(&IndexOptions::default()).unwrap();
    let mut mock = Mock(
        EmbeddingModel {
            id: "test".into(),
            revision: "1".into(),
            dimensions: 2,
        },
        0,
    );
    let options = SearchOptions {
        limit: 2,
        path: Some("api".into()),
    };
    let query = "authentication";
    index
        .synchronize_embeddings(&mut mock, EmbeddingUpdate::Incremental)
        .unwrap();
    assert_eq!(
        Path::new(&index.search_lexical(query, &options).unwrap()[0].display_path),
        Path::new("api/auth.rs")
    );
    assert_eq!(
        Path::new(&index.search_semantic(&mut mock, query, &options).unwrap()[0].display_path),
        Path::new("api/guard.rs")
    );
    let hits = index
        .search_hybrid(&mut mock, query, &options, DEFAULT_RRF_K)
        .unwrap();
    assert_eq!(hits.len(), 2);
    let top = &hits[0];
    assert_eq!(Path::new(&top.display_path), Path::new("api/auth.rs"));
    assert_eq!(top.qualified_name.as_deref(), Some("check_token"));
    assert_eq!(
        (top.rank, top.lexical_rank, top.semantic_rank),
        (1, Some(1), Some(2))
    );
    assert_eq!(
        (top.start_line, top.end_line, top.content.as_str()),
        (2, 3, source.trim())
    );
    assert_eq!(
        (
            Path::new(&hits[1].display_path),
            hits[1].lexical_rank,
            hits[1].semantic_rank
        ),
        (Path::new("api/guard.rs"), None, Some(1))
    );
    let limited = SearchOptions {
        limit: 1,
        ..options.clone()
    };
    assert_eq!(
        index
            .search_hybrid(&mut mock, query, &limited, DEFAULT_RRF_K)
            .unwrap(),
        hits[..1]
    );

    fs::write(fixture.repo.join("other.rs"), "fn changed() {}\n").unwrap();
    index.synchronize(&IndexOptions::default()).unwrap();
    let calls = mock.1;
    let error = index
        .search_hybrid(&mut mock, query, &options, DEFAULT_RRF_K)
        .unwrap_err();
    assert!(
        error.to_string().contains("ccp index --embeddings"),
        "{error}"
    );
    assert_eq!(mock.1, calls);
    let report = index
        .synchronize_embeddings(&mut mock, EmbeddingUpdate::Incremental)
        .unwrap();
    assert_eq!((report.generated, report.reused), (1, 2));
    assert_eq!(
        index
            .search_hybrid(&mut mock, query, &options, DEFAULT_RRF_K)
            .unwrap(),
        hits
    );
}

#[cfg(unix)]
#[test]
fn scanner_issue_does_not_delete_previously_indexed_files() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new();
    let nested = fixture.repo.join("nested");
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("source.rs"), "fn keep() {}").unwrap();
    let run = |args: &[&str]| {
        fixture
            .command(&fixture.repo)
            .arg("--index-dir")
            .arg(fixture.directory.join("indexes"))
            .args(args)
            .output()
            .unwrap()
    };
    assert!(stdout(run(&[])).contains("1 files, 1 chunks"));

    let outside_ignore = fixture.directory.join("outside-ignore");
    fs::write(&outside_ignore, "source.rs\n").unwrap();
    symlink(outside_ignore, nested.join(".ignore")).unwrap();
    let failed = run(&[]);
    assert!(!failed.status.success());
    let error = String::from_utf8_lossy(&failed.stderr);
    assert!(
        error.contains("Incomplete repository scan") && error.contains("nested"),
        "{error}"
    );
    assert!(stdout(run(&["--status"])).contains("Files: 1\nChunks: 1"));
}

#[cfg(target_os = "linux")]
#[test]
fn xdg_cache_is_outside_projects_and_separates_equal_directory_names() {
    let fixture = Fixture::new();
    let other = fixture.directory.join("another/repo");
    fs::create_dir_all(&other).unwrap();
    for root in [&fixture.repo, &other] {
        fs::write(root.join("source.py"), "def sample(): pass").unwrap();
    }
    let first = database(&stdout(fixture.command(&fixture.repo).output().unwrap()));
    let second = database(&stdout(fixture.command(&other).output().unwrap()));
    let cache = fixture.home.join("cache/ccp/indexes");
    assert!(first.starts_with(&cache) && second.starts_with(&cache));
    assert_ne!(first, second);
    assert!(first.is_file() && second.is_file());
    for root in [&fixture.repo, &other] {
        assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    }
    let bad_cache = fixture.repo.join("inside");
    let refused = fixture
        .command(&fixture.repo)
        .env("XDG_CACHE_HOME", &bad_cache)
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("default cache is inside the repository")
    );
    assert!(!bad_cache.exists());
}

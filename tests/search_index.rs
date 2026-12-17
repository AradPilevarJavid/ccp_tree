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
    assert!(database(&explicit).starts_with(fixture.directory.join("explicit")));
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
        index.search_lexical(query, &options).unwrap()[0].display_path,
        "api/auth.rs"
    );
    assert_eq!(
        index.search_semantic(&mut mock, query, &options).unwrap()[0].display_path,
        "api/guard.rs"
    );
    let hits = index
        .search_hybrid(&mut mock, query, &options, DEFAULT_RRF_K)
        .unwrap();
    assert_eq!(hits.len(), 2);
    let top = &hits[0];
    assert_eq!(top.display_path, "api/auth.rs");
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
            hits[1].display_path.as_str(),
            hits[1].lexical_rank,
            hits[1].semantic_rank
        ),
        ("api/guard.rs", None, Some(1))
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

use std::fs;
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
        "Schema version: 1",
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
    let missing = search(&["authentication middleware"]);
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
    assert!(stdout(search(&["noindexedcode"])).contains("No matching indexed code."));
    let query_error = search(&["\"unclosed"]);
    assert!(!query_error.status.success());
    assert!(String::from_utf8_lossy(&query_error.stderr).contains("Unclosed quoted phrase"));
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

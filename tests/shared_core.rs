use ccp_tree::{
    search::index::DEFAULT_RRF_K,
    services::{
        blueprint::{self, Action, Content, DiagnosticKind, Overwrite, Validation},
        context::{self, Format, OmissionReason, SnapshotOptions},
        policy::{SecretPolicy, Workspace},
        readiness::{self, Check},
        retrieval::{IndexRequest, Mode, ModelPaths, SearchRequest, WorkspaceIndex},
        Cancellation, ErrorKind,
    },
    ContentOptions, WalkOptions,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn filters() -> WalkOptions {
    WalkOptions {
        include_hidden: false,
        no_ignore: false,
        include_useless: false,
        exclude: Vec::new(),
        mktree_ignore: true,
        max_size: 256,
        file_type: None,
    }
}

fn snapshot_options(format: Format) -> SnapshotOptions {
    SnapshotOptions {
        walk: filters(),
        content: ContentOptions::default(),
        format,
        include_tokens: false,
        statistics: true,
        scan_secrets: true,
        max_output_bytes: None,
    }
}

struct Fixture {
    base: tempfile::TempDir,
    root: PathBuf,
    cache: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let base = tempfile::tempdir().unwrap();
        let root = base.path().join("fixture");
        let cache = base.path().join("cache");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&cache).unwrap();
        fs::create_dir(base.path().join("home")).unwrap();
        Self { base, root, cache }
    }

    fn write(&self, relative: &str, bytes: impl AsRef<[u8]>) {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn ccp(&self, args: &[&str]) -> Output {
        let home = self.base.path().join("home");
        let output = Command::new(env!("CARGO_BIN_EXE_ccp"))
            .current_dir(self.base.path())
            .args(args)
            .env("HOME", &home)
            .env("USERPROFILE", home)
            .env("XDG_CACHE_HOME", &self.cache)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }

    fn workspace(&self, deny: &[String], policy: SecretPolicy) -> Workspace {
        Workspace::open(&self.root, deny, policy).unwrap()
    }
}

#[test]
fn cli_and_shared_rendering_match_recorded_snapshot_and_search_outputs() {
    let fixture = Fixture::new();
    fixture.write("auth.rs", "pub fn verify_token() {}\nfn helper() {}\n");
    fixture.write("unicode.txt", "سلام 🦀\nsecond line\n");
    fixture.write("notebook.ipynb", "{\"cells\":[{\"cell_type\":\"markdown\",\"source\":[\"Hello\"],\"metadata\":{}}],\"metadata\":{},\"nbformat\":4,\"nbformat_minor\":5}\n");
    fixture.write("large.txt", [b'x'; 512]);
    fixture.write("blob.bin", [0, 1, 2, 3, 4]);
    fixture.write(".hidden.txt", "hidden fixture\n");
    fixture.write(".ignore", "ignored.rs\n");
    fixture.write("ignored.rs", "fn ignored_fixture() {}\n");
    fixture.write(".mktreeignore", "excluded.txt\n");
    fixture.write("excluded.txt", "excluded fixture\n");

    let scan = context::capture_local(&fixture.root, &filters()).unwrap();
    let root = fixture.root.to_str().unwrap();
    let cases: &[(Format, &[&str], &[u8])] = &[
        (
            Format::Markdown,
            &[],
            include_bytes!("fixtures/shared-core/snapshot.md"),
        ),
        (
            Format::Xml,
            &["--xml"],
            include_bytes!("fixtures/shared-core/snapshot.xml"),
        ),
        (
            Format::Json,
            &["--json"],
            include_bytes!("fixtures/shared-core/snapshot.json"),
        ),
        (
            Format::Raw,
            &["--raw"],
            include_bytes!("fixtures/shared-core/snapshot.raw"),
        ),
        (
            Format::Structure,
            &["--structure"],
            include_bytes!("fixtures/shared-core/snapshot.structure"),
        ),
    ];
    for &(format, flags, golden) in cases {
        let mut args = vec![root, "--max-size", "256"];
        args.extend(flags);
        assert_eq!(fixture.ccp(&args).stdout, golden, "{flags:?}");
        let service = context::render_local(&scan, &snapshot_options(format), None).unwrap();
        assert_eq!(service.text.as_bytes(), golden, "{format:?}");
    }
    assert_eq!(
        fixture.ccp(&[root, "--max-size", "256", "--lines"]).stdout,
        include_bytes!("fixtures/shared-core/snapshot.lines")
    );
    assert_eq!(
        fixture.ccp(&[root, "--max-size", "256", "--tokens"]).stdout,
        include_bytes!("fixtures/shared-core/snapshot.tokens")
    );
    assert_eq!(
        fixture
            .ccp(&[root, "--max-size", "256", "--raw", "--include-hidden"])
            .stdout,
        include_bytes!("fixtures/shared-core/snapshot.hidden")
    );

    let reversed = fixture.base.path().join("output.tree");
    fixture.ccp(&[
        "reverse",
        root,
        "--max-size",
        "256",
        "-o",
        reversed.to_str().unwrap(),
    ]);
    let golden = include_bytes!("fixtures/shared-core/snapshot.tree");
    assert_eq!(fs::read(reversed).unwrap(), golden);
    let options = snapshot_options(Format::Tree { no_content: false });
    assert_eq!(
        context::render_local(&scan, &options, None)
            .unwrap()
            .text
            .as_bytes(),
        golden
    );

    let cache = fixture.cache.to_str().unwrap();
    fixture.ccp(&["index", root, "--index-dir", cache]);
    assert_eq!(
        fixture
            .ccp(&[
                "search",
                "verify",
                "--root",
                root,
                "--index-dir",
                cache,
                "--lexical-only",
                "--json"
            ])
            .stdout,
        include_bytes!("fixtures/shared-core/search.json")
    );

    fs::write(fixture.root.join(".ccprc"), "raw = true\n").unwrap();
    fs::write(
        fixture.base.path().join("home/.ccprc"),
        "structure = true\n",
    )
    .unwrap();
    // Bare snapshot loads project settings from the working directory, and CLI format wins.
    let output = Command::new(env!("CARGO_BIN_EXE_ccp"))
        .current_dir(&fixture.root)
        .args(["--json", "--max-size", "256"])
        .env("HOME", fixture.base.path().join("home"))
        .env("USERPROFILE", fixture.base.path().join("home"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        output.stdout,
        include_bytes!("fixtures/shared-core/snapshot.json")
    );
}

#[test]
fn scope_applies_to_snapshot_listing_reads_and_indexed_evidence() {
    let fixture = Fixture::new();
    fixture.write("a.rs", "fn fixture_marker() {}\nfn helper() {}\n");
    fixture.write("b.rs", "fn fixture_marker() {}\n");
    fixture.write(
        "secret.rs",
        "fn fixture_marker() {}\npassword = fixture_secret_value\n",
    );
    fixture.write("denied/child.rs", "fn fixture_marker() {}\n");
    fixture.write("hidden_by_ignore.rs", "fn fixture_marker() {}\n");
    fixture.write(".ignore", "hidden_by_ignore.rs\n");
    fixture.write(".env", "fn fixture_marker() {}\n");
    let scope = fixture.workspace(&["denied/".into()], SecretPolicy::Block);
    let cancellation = Cancellation::default();

    let page = context::list(&scope, &filters(), None, None, 1, &cancellation).unwrap();
    assert_eq!(page.files, [PathBuf::from("a.rs")]);
    let next = context::list(
        &scope,
        &filters(),
        None,
        page.next.as_deref(),
        1,
        &cancellation,
    )
    .unwrap();
    assert_eq!(next.files, [PathBuf::from("b.rs")]);

    let options = snapshot_options(Format::Json);
    let snapshot = context::snapshot(&scope, &options, &cancellation).unwrap();
    assert!(snapshot
        .warnings
        .iter()
        .any(|warning| warning.path == Path::new("secret.rs")));
    assert!(snapshot
        .omissions
        .iter()
        .any(|omission| matches!(omission.reason, OmissionReason::CandidateSecret)));
    assert!(!snapshot.text.contains("fixture_secret_value"));
    assert!(!snapshot.text.contains("denied"));
    assert_eq!(fs::read_dir(&fixture.cache).unwrap().count(), 0);
    let source = context::read(
        &scope,
        &filters(),
        Path::new("a.rs"),
        1,
        1,
        50,
        &cancellation,
    )
    .unwrap();
    assert_eq!(source.end_line, 1);
    assert!(source.has_more);
    for path in [
        "../a.rs",
        "sub/../a.rs",
        "/a.rs",
        "C:drive",
        "\\\\server\\share",
        "file\0name",
        ".env",
        "hidden_by_ignore.rs",
        "denied/child.rs",
        "secret.rs",
    ] {
        assert_eq!(
            context::read(
                &scope,
                &filters(),
                Path::new(path),
                1,
                1,
                128,
                &cancellation
            )
            .unwrap_err()
            .kind,
            ErrorKind::DeniedPath,
            "{path}"
        );
    }
    assert_eq!(
        context::read(
            &scope,
            &filters(),
            Path::new("a.rs"),
            1,
            1,
            1,
            &cancellation
        )
        .unwrap_err()
        .kind,
        ErrorKind::LimitExceeded
    );

    let index = WorkspaceIndex::open(scope, &fixture.cache, IndexRequest::default()).unwrap();
    let request = SearchRequest {
        query: "fixture_marker".into(),
        mode: Mode::Lexical,
        path: None,
        limit: 10,
        rrf_k: DEFAULT_RRF_K,
    };
    assert_eq!(
        index
            .search(&request, &ModelPaths::default(), 4096, &cancellation)
            .unwrap_err()
            .kind,
        ErrorKind::NotReady
    );
    assert_eq!(index.synchronize(&cancellation).unwrap().status.files, 2);
    let evidence = index
        .search(&request, &ModelPaths::default(), 4096, &cancellation)
        .unwrap();
    assert_eq!(evidence.results.len(), 2);
    assert!(evidence
        .results
        .iter()
        .all(|hit| hit.path == "a.rs" || hit.path == "b.rs"));
    assert!(!serde_json::to_string(&evidence)
        .unwrap()
        .contains("fixture_secret_value"));
    assert_eq!(
        index
            .search(&request, &ModelPaths::default(), 1, &cancellation)
            .unwrap_err()
            .kind,
        ErrorKind::LimitExceeded
    );
    fs::remove_file(fixture.root.join("a.rs")).unwrap();
    assert_eq!(
        index
            .search(&request, &ModelPaths::default(), 4096, &cancellation)
            .unwrap()
            .results
            .len(),
        1
    );
    let status = index.status().unwrap();
    assert_eq!(status.files, 2);
    assert_eq!(status.working_tree_current, None);
    fixture.write("b.rs", "fn replacement() {}\n");
    let interrupted = index.synchronize_with_progress(&cancellation, |_| cancellation.cancel());
    assert_eq!(interrupted.unwrap_err().kind, ErrorKind::Cancelled);
    assert_eq!(
        index
            .search(
                &request,
                &ModelPaths::default(),
                4096,
                &Cancellation::default()
            )
            .unwrap()
            .results
            .len(),
        1
    );
    cancellation.cancel();
    assert_eq!(
        index.synchronize(&cancellation).unwrap_err().kind,
        ErrorKind::Cancelled
    );
    assert_eq!(index.status().unwrap().files, 2);
}

#[test]
fn scoped_writers_share_a_transaction_boundary() {
    let fixture = Fixture::new();
    fixture.write("auth.rs", "fn fixture_symbol() {}\n");
    let index = WorkspaceIndex::open(
        fixture.workspace(&[], SecretPolicy::Block),
        &fixture.cache,
        IndexRequest::default(),
    )
    .unwrap();
    std::thread::scope(|scope| {
        let first = scope.spawn(|| index.synchronize(&Cancellation::default()).unwrap());
        let second = index.synchronize(&Cancellation::default()).unwrap();
        let first = first.join().unwrap();
        assert_eq!(first.added + second.added, 1);
        assert_eq!(first.unchanged + second.unchanged, 1);
    });
    assert_eq!(index.status().unwrap().files, 1);
}

#[test]
fn restricted_artifacts_remain_valid_when_files_are_omitted_for_budget() {
    let fixture = Fixture::new();
    fixture.write("a.txt", "small\n");
    fixture.write("b.txt", "b".repeat(200));
    fixture.write("c.txt", "c".repeat(200));
    fixture.write("holder.txt", "visible\npassword = fixture_secret_value\n");
    fixture.write(
        "private.txt",
        "-----BEGIN PRIVATE KEY-----\nkey-body\n-----END PRIVATE KEY-----\n",
    );
    let scope = fixture.workspace(&[], SecretPolicy::Redact);
    let cancellation = Cancellation::default();
    let mut options = snapshot_options(Format::Json);
    options.max_output_bytes = Some(400);
    let artifact = context::snapshot(&scope, &options, &cancellation).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&artifact.text).is_ok());
    assert!(artifact
        .omissions
        .iter()
        .any(|omission| matches!(omission.reason, OmissionReason::OutputBudget)));
    assert_eq!(artifact.stats.unwrap().files, 1);
    let source = context::read(
        &scope,
        &filters(),
        Path::new("holder.txt"),
        1,
        2,
        100,
        &cancellation,
    )
    .unwrap();
    assert_eq!(source.text, "visible\n[redacted]\n");
    assert_eq!(
        context::read(
            &scope,
            &filters(),
            Path::new("private.txt"),
            1,
            3,
            100,
            &cancellation
        )
        .unwrap_err()
        .kind,
        ErrorKind::DeniedPath
    );

    options.format = Format::Xml;
    let xml = context::snapshot(&scope, &options, &cancellation).unwrap();
    assert!(xml.text.ends_with("</project>\n"));
    options.max_output_bytes = Some(1);
    assert_eq!(
        context::snapshot(&scope, &options, &cancellation)
            .unwrap_err()
            .kind,
        ErrorKind::LimitExceeded
    );
}

#[cfg(unix)]
#[test]
fn restricted_workspace_rejects_symlink_file_directory_ignore_and_cache() {
    use std::os::unix::fs::symlink;
    let fixture = Fixture::new();
    let outside = fixture.base.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("other.rs"), "fn outside_marker() {}\n").unwrap();
    symlink(outside.join("other.rs"), fixture.root.join("link.rs")).unwrap();
    symlink(&outside, fixture.root.join("sub")).unwrap();
    let scope = fixture.workspace(&[], SecretPolicy::Block);
    let cancellation = Cancellation::default();
    let artifact =
        context::snapshot(&scope, &snapshot_options(Format::Raw), &cancellation).unwrap();
    assert!(!artifact.text.contains("outside_marker"));
    for path in ["link.rs", "sub/other.rs"] {
        assert_eq!(
            context::read(
                &scope,
                &filters(),
                Path::new(path),
                1,
                1,
                128,
                &cancellation
            )
            .unwrap_err()
            .kind,
            ErrorKind::DeniedPath
        );
    }
    symlink(&outside, fixture.cache.join("scoped-v1")).unwrap();
    assert_eq!(
        WorkspaceIndex::open(scope.clone(), &fixture.cache, IndexRequest::default())
            .err()
            .unwrap()
            .kind,
        ErrorKind::DeniedPath
    );
    fixture.write("nested/a.rs", "fn ordinary() {}\n");
    symlink(
        outside.join("other.rs"),
        fixture.root.join("nested/.ignore"),
    )
    .unwrap();
    assert_eq!(
        context::snapshot(&scope, &snapshot_options(Format::Raw), &cancellation)
            .unwrap_err()
            .kind,
        ErrorKind::DeniedPath
    );
}

#[test]
fn strict_blueprints_round_trip_text_and_skip_nonrecoverable_contents() {
    let fixture = Fixture::new();
    fixture.write("src/crab.txt", "  🦀\n\tx\n tail \n");
    fixture.write("graphic.bin", [0, 1, 2, 3]);
    fixture.write("large.txt", [b'x'; 512]);
    let workspace = fixture.workspace(&[], SecretPolicy::Block);
    let cancellation = Cancellation::default();
    let validation = Validation::default();
    let reversed =
        blueprint::reverse(&workspace, &filters(), true, validation, &cancellation).unwrap();
    let model = reversed.blueprint.model.unwrap();
    assert!(model
        .nodes
        .iter()
        .any(|node| node.content == Content::OmittedBinary));
    assert!(model
        .nodes
        .iter()
        .any(|node| node.content == Content::OmittedOversized));
    let definition = blueprint::serialize(&model, validation).unwrap();
    let round_trip = blueprint::parse(&definition, validation).model.unwrap();
    assert_eq!(model, round_trip);
    let destination = fixture.base.path().join("destination");
    let plan = blueprint::plan(
        fixture.base.path(),
        Some(Path::new("destination")),
        &model,
        Overwrite::Reject,
        &cancellation,
    )
    .unwrap();
    assert!(!destination.exists());
    assert!(plan
        .changes()
        .iter()
        .any(|change| change.action == Action::SkipOmitted));
    assert_eq!(
        blueprint::apply(&plan, "different confirmation", &cancellation)
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    assert!(blueprint::apply(&plan, plan.id(), &cancellation)
        .unwrap()
        .remaining
        .is_empty());
    assert_eq!(
        fs::read_to_string(destination.join("src/crab.txt")).unwrap(),
        "  🦀\n\tx\n tail \n"
    );
    assert!(!destination.join("graphic.bin").exists());
    assert!(!destination.join("large.txt").exists());
    let restored = Workspace::open(&destination, &[], SecretPolicy::Block).unwrap();
    let after = blueprint::reverse(&restored, &filters(), true, validation, &cancellation).unwrap();
    assert_eq!(
        after.blueprint.model.unwrap().nodes,
        model
            .nodes
            .into_iter()
            .filter(|node| !matches!(
                node.content,
                Content::OmittedBinary | Content::OmittedOversized
            ))
            .collect::<Vec<_>>(),
    );
}

#[test]
fn blueprint_validation_and_application_report_drift_and_partial_work() {
    let invalid = blueprint::parse(
        "dup\ndup\nFoo\nfoo\n../\n",
        Validation {
            case_sensitive: false,
        },
    );
    assert!(invalid.model.is_none());
    assert!(invalid
        .diagnostics
        .iter()
        .any(|issue| matches!(issue.kind, DiagnosticKind::DuplicatePath) && issue.line == Some(2)));
    assert!(invalid
        .diagnostics
        .iter()
        .any(|issue| matches!(issue.kind, DiagnosticKind::CaseCollision)));
    assert!(invalid
        .diagnostics
        .iter()
        .any(|issue| matches!(issue.kind, DiagnosticKind::InvalidName)));
    let model = blueprint::parse("a.txt: a\nb.txt: b\n", Validation::default())
        .model
        .unwrap();
    let fixture = Fixture::new();
    let cancellation = Cancellation::default();
    fixture.write("a.txt", "initial");
    let plan = blueprint::plan(
        &fixture.root,
        None,
        &model,
        Overwrite::ReplaceFiles,
        &cancellation,
    )
    .unwrap();
    fixture.write("a.txt", "other");
    assert_eq!(
        blueprint::apply(&plan, plan.id(), &cancellation)
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    assert!(!fixture.root.join("b.txt").exists());

    fs::remove_file(fixture.root.join("a.txt")).unwrap();
    let plan = blueprint::plan(
        &fixture.root,
        None,
        &model,
        Overwrite::Reject,
        &cancellation,
    )
    .unwrap();
    let report = blueprint::apply_with_progress(&plan, plan.id(), &cancellation, |_| {
        fs::create_dir(fixture.root.join("b.txt")).unwrap();
    })
    .unwrap();
    assert_eq!(report.applied.len(), 1);
    assert_eq!(report.remaining.len(), 1);
    assert_eq!(report.error, Some(ErrorKind::Conflict));
    assert_eq!(fs::read_to_string(fixture.root.join("a.txt")).unwrap(), "a");
    assert!(fixture.root.join("b.txt").is_dir());
}

#[cfg(unix)]
#[test]
fn scaffold_permission_failure_leaves_completed_files_and_no_temp_files() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new();
    fs::create_dir(fixture.root.join("later")).unwrap();
    let model = blueprint::parse(
        "first.txt: first\nlater/\n  second.txt: second\n",
        Validation::default(),
    )
    .model
    .unwrap();
    let cancellation = Cancellation::default();
    let later = fixture.root.join("later");
    let mode = fs::metadata(&later).unwrap().permissions();
    fs::set_permissions(&later, fs::Permissions::from_mode(0o500)).unwrap();
    if rustix::fs::access(&later, rustix::fs::Access::WRITE_OK).is_ok() {
        // Privileged test runners can write despite a read-only mode.
        fs::set_permissions(&later, mode).unwrap();
        return;
    }
    let plan = blueprint::plan(
        &fixture.root,
        None,
        &model,
        Overwrite::Reject,
        &cancellation,
    )
    .unwrap();
    let result = blueprint::apply(&plan, plan.id(), &cancellation);
    fs::set_permissions(&later, mode).unwrap();
    let report = result.unwrap();
    assert_eq!(report.error, Some(ErrorKind::DeniedPath));
    assert_eq!(report.remaining.len(), 1);
    assert_eq!(report.remaining[0].path, Path::new("later/second.txt"));
    assert!(fixture.root.join("first.txt").is_file());
    assert_eq!(fs::read_dir(later).unwrap().count(), 0);
}

#[test]
fn readiness_only_reads_explicit_local_settings() {
    let fixture = Fixture::new();
    let report = readiness::inspect(&fixture.root, Some(&fixture.cache), &ModelPaths::default());
    assert!(matches!(report.index, Check::Missing));
    assert_eq!(fs::read_dir(&fixture.cache).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&fixture.root).unwrap().count(), 0);
}

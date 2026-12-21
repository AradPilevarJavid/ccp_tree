use ccp_tree::search::scanner::{compare_inventories, scan_repository, ScanOptions, ScanReport};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "ccp-search-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("Could not create test directory: {error}"),
            }
        }
    }

    fn write(&self, relative: &str, content: impl AsRef<[u8]>) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn scan(&self, options: &ScanOptions) -> ScanReport {
        scan_repository(&self.0, options).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn applies_repository_ignore_rules_and_snapshot_exclusions() {
    let root = Fixture::new();
    root.write(".gitignore", "ignored.rs\n");
    root.write("src/.ignore", "/ignored.py\n");
    root.write(".mktreeignore", "# comment\nignored_by_ccp.rs\n");
    for path in [
        "src/main.RS",
        "src/nested/lib.rs",
        "src/nested/ignored.py",
        "src/ignored.py",
        "src/ignored.rs",
        "ignored_by_ccp.rs",
        "target/artifact.rs",
        "src/node_modules/package.js",
        "src/generated/api.ts",
        "src/temp_generated.rs",
    ] {
        root.write(path, "source");
    }
    let report = root.scan(&ScanOptions {
        exclude: vec!["src/generated/".into(), "temp_*.rs".into()],
        ..ScanOptions::default()
    });

    assert!(report.issues.is_empty(), "{:?}", report.issues);
    assert_eq!(
        report
            .inventory
            .keys()
            .map(PathBuf::as_path)
            .collect::<Vec<_>>(),
        [
            Path::new("src/main.RS"),
            Path::new("src/nested/ignored.py"),
            Path::new("src/nested/lib.rs")
        ]
    );
    assert_eq!(report.inventory[Path::new("src/main.RS")].extension, "rs");
}

#[test]
fn hidden_policy_supports_opt_in_and_ignore_negation() {
    let root = Fixture::new();
    root.write(".hidden.rs", "");
    root.write(".hidden/file.js", "");
    root.write(".allowed.rs", "");
    root.write(".git/internal.rs", "");
    root.write(".ignore", "!.allowed.rs\n!.git/\n");

    let normal = root.scan(&ScanOptions::default());
    assert!(normal.issues.is_empty());
    assert_eq!(normal.inventory.len(), 1);
    assert!(normal.inventory.contains_key(Path::new(".allowed.rs")));

    let hidden = root.scan(&ScanOptions {
        include_hidden: true,
        ..ScanOptions::default()
    });
    assert!(hidden.issues.is_empty());
    assert_eq!(hidden.inventory.len(), 3);
    assert!(hidden.inventory.contains_key(Path::new(".hidden.rs")));
    assert!(hidden.inventory.contains_key(Path::new(".hidden/file.js")));
}

#[test]
fn keeps_empty_and_limit_sized_text_and_excludes_non_source() {
    let root = Fixture::new();
    root.write("empty.rs", []);
    root.write("exact.rs", "x".repeat(32));
    root.write("large.rs", "x".repeat(33));
    root.write("unsupported.txt", "text");
    root.write("unknown.RS.tmp", "text");
    root.write("Makefile", "text");
    root.write("binary.rs", [b'a', 0, b'b']);
    root.write("signature.rs", "%PDF-1.7\n");
    root.write("invalid_utf8.rs", [0xff]);
    let report = root.scan(&ScanOptions {
        max_size: 32,
        ..ScanOptions::default()
    });

    assert!(report.issues.is_empty(), "{:?}", report.issues);
    assert_eq!(report.inventory.len(), 2);
    let empty = &report.inventory[Path::new("empty.rs")];
    assert_eq!(empty.size_bytes, 0);
    assert_eq!(
        empty.content_hash,
        [
            0xe3, 0xb0, 0xc4, 0x42, 0x98, 0xfc, 0x1c, 0x14, 0x9a, 0xfb, 0xf4, 0xc8, 0x99, 0x6f,
            0xb9, 0x24, 0x27, 0xae, 0x41, 0xe4, 0x64, 0x9b, 0x93, 0x4c, 0xa4, 0x95, 0x99, 0x1b,
            0x78, 0x52, 0xb8, 0x55
        ]
    );
    assert_eq!(report.inventory[Path::new("exact.rs")].size_bytes, 32);
}

#[test]
fn compares_successive_inventories_using_content() {
    let root = Fixture::new();
    root.write("delete.rs", "old");
    root.write("modify.rs", "old");
    root.write("same.rs", "same");
    let options = ScanOptions::default();
    let previous = root.scan(&options);
    assert_eq!(previous.inventory, root.scan(&options).inventory);
    assert_eq!(
        previous.inventory[Path::new("delete.rs")].content_hash,
        previous.inventory[Path::new("modify.rs")].content_hash
    );

    fs::remove_file(root.0.join("delete.rs")).unwrap();
    root.write("modify.rs", "new");
    root.write("same.rs", "same");
    root.write("add.rs", "new");
    let current = root.scan(&options);
    assert!(previous.issues.is_empty() && current.issues.is_empty());

    let changes = compare_inventories(&previous.inventory, &current.inventory);
    assert_eq!(changes.added, [Path::new("add.rs")]);
    assert_eq!(changes.deleted, [Path::new("delete.rs")]);
    assert_eq!(changes.modified, [Path::new("modify.rs")]);
    assert_eq!(changes.unchanged, [Path::new("same.rs")]);
}

#[test]
fn handles_empty_missing_and_non_directory_roots() {
    let root = Fixture::new();
    let options = ScanOptions::default();
    let empty = root.scan(&options);
    assert!(empty.inventory.is_empty() && empty.issues.is_empty());
    assert_eq!(
        compare_inventories(&empty.inventory, &empty.inventory),
        Default::default()
    );

    let missing = scan_repository(&root.0.join("missing"), &options).unwrap_err();
    assert_eq!(
        missing.downcast_ref::<io::Error>().unwrap().kind(),
        io::ErrorKind::NotFound
    );
    root.write("regular.rs", "");
    assert!(scan_repository(&root.0.join("regular.rs"), &options).is_err());
    assert!(scan_repository(
        &root.0,
        &ScanOptions {
            exclude: vec!["[".into()],
            ..options
        }
    )
    .is_err());
}

#[cfg(unix)]
#[test]
fn omits_symlinks_and_never_consumes_external_ignore_rules() {
    use std::os::unix::fs::symlink;

    let root = Fixture::new();
    let outside = Fixture::new();
    outside.write("escape.rs", "external");
    outside.write("rules", "kept.rs\n");
    root.write("kept.rs", "");
    root.write("blocked/local.rs", "");
    root.write("excluded/inner.rs", "");
    symlink(outside.0.join("escape.rs"), root.0.join("file_link.rs")).unwrap();
    symlink(&outside.0, root.0.join("dir_link")).unwrap();
    symlink(root.0.join("kept.rs"), root.0.join("in_tree_link.rs")).unwrap();
    symlink(outside.0.join("rules"), root.0.join("blocked/.gitignore")).unwrap();
    symlink(outside.0.join("rules"), root.0.join("excluded/.ignore")).unwrap();
    let options = ScanOptions {
        exclude: vec!["excluded/".into()],
        ..ScanOptions::default()
    };
    let report = root.scan(&options);

    assert_eq!(report.inventory.len(), 1);
    assert!(report.inventory.contains_key(Path::new("kept.rs")));
    assert_eq!(report.issues.len(), 1, "{:?}", report.issues);
    assert_eq!(report.issues[0].path.as_deref(), Some(Path::new("blocked")));
    assert!(scan_repository(&root.0.join("dir_link/"), &options).is_err());
    symlink(outside.0.join("rules"), root.0.join(".mktreeignore")).unwrap();
    assert!(scan_repository(&root.0, &options).is_err());
}

#[cfg(unix)]
#[test]
fn reports_unreadable_source_without_losing_other_files() {
    use std::os::unix::fs::PermissionsExt;

    let root = Fixture::new();
    root.write("unreadable.rs", "");
    root.write("readable.rs", "");
    let path = root.0.join("unreadable.rs");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&path).is_ok() {
        return;
    }

    let report = root.scan(&ScanOptions::default());
    assert_eq!(report.inventory.len(), 1);
    assert!(report.inventory.contains_key(Path::new("readable.rs")));
    assert_eq!(report.issues.len(), 1, "{:?}", report.issues);
    let issue = &report.issues[0];
    assert_eq!(issue.path.as_deref(), Some(Path::new("unreadable.rs")));
    assert_eq!(
        issue.error.downcast_ref::<io::Error>().unwrap().kind(),
        io::ErrorKind::PermissionDenied
    );
}

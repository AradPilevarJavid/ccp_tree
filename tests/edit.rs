#![cfg(target_os = "linux")]

use ccp_tree::{
    edit::{Approval, ChangeKind, Mode, Session},
    services::blueprint::{self, Content, Validation},
};
use std::{
    collections::BTreeMap,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::{symlink, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use tempfile::TempDir;

const FIXTURE: &str = include_str!("fixtures/shared-core/editor.tree");

fn fixture() -> (TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("project.tree");
    fs::write(&input, FIXTURE).unwrap();
    (temp, input)
}

fn contents(path: &Path) -> BTreeMap<PathBuf, Content> {
    blueprint::parse(&fs::read_to_string(path).unwrap(), Validation::default())
        .model
        .unwrap()
        .nodes
        .into_iter()
        .map(|node| (node.path, node.content))
        .collect()
}

#[test]
fn moved_and_copied_placeholders_preserve_exact_contents() {
    let (_temp, input) = fixture();
    fs::set_permissions(&input, fs::Permissions::from_mode(0o640)).unwrap();
    let original = contents(&input);
    let session = Session::open(&input, Mode::Linked).unwrap();
    let work = session.workspace().to_owned();
    assert_eq!(
        fs::metadata(work.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(work.join("src/main.rs"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let marker = fs::read(work.join("src/main.rs")).unwrap();
    assert!(marker.len() < 100);
    assert!(!marker
        .windows(b"fn main".len())
        .any(|bytes| bytes == b"fn main"));

    fs::create_dir(work.join("code")).unwrap();
    fs::rename(work.join("src/main.rs"), work.join("code/moved.rs")).unwrap();
    fs::copy(work.join("code/moved.rs"), work.join("copy.rs")).unwrap();
    fs::rename(work.join("empty"), work.join("empty renamed")).unwrap();
    fs::remove_file(work.join("obsolete.md")).unwrap();
    fs::write(work.join("new.txt"), "new UTF-8 ©\n").unwrap();
    let preview = session.preview().unwrap();
    assert!(preview.ambiguous());
    assert_eq!(preview.missing_identities(), [PathBuf::from("obsolete.md")]);
    assert!(preview
        .changes()
        .iter()
        .any(|change| change.kind == ChangeKind::LinkedContent));
    assert!(session
        .save_original(&preview, Approval::default())
        .is_err());
    assert_eq!(fs::read_to_string(&input).unwrap(), FIXTURE);
    session
        .save_original(
            &preview,
            Approval {
                replace_missing: true,
                ..Approval::default()
            },
        )
        .unwrap();

    let saved = contents(&input);
    assert_eq!(
        saved[Path::new("code/moved.rs")],
        original[Path::new("src/main.rs")]
    );
    assert_eq!(
        saved[Path::new("copy.rs")],
        original[Path::new("src/main.rs")]
    );
    assert_eq!(saved[Path::new("empty renamed")], Content::Directory);
    assert_eq!(saved[Path::new("src/empty.txt")], Content::Empty);
    assert_eq!(saved[Path::new("binary.dat")], Content::OmittedBinary);
    assert_eq!(saved[Path::new("large.log")], Content::OmittedOversized);
    assert_eq!(
        saved[Path::new("new.txt")],
        Content::Text("new UTF-8 ©\n".into())
    );
    assert!(!saved.contains_key(Path::new("obsolete.md")));
    assert_eq!(
        fs::metadata(&input).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert!(!fs::read_to_string(&input).unwrap().contains("CCP-EDIT"));
    drop(session);
    assert!(!work.exists());
}

#[test]
fn editable_text_and_structure_only_require_the_expected_confirmations() {
    let (temp, input) = fixture();
    let session = Session::open(&input, Mode::WithContent).unwrap();
    let work = session.workspace();
    let Content::Text(text) = &contents(&input)[Path::new("src/main.rs")] else {
        panic!("fixture has text")
    };
    assert_eq!(fs::read_to_string(work.join("src/main.rs")).unwrap(), *text);
    fs::write(work.join("src/main.rs"), "fn main() { /* Δ */ }\n").unwrap();
    fs::rename(work.join("binary.dat"), work.join("placeholder.dat")).unwrap();
    let new = temp.path().join("new.tree");
    session
        .save_as(&session.preview().unwrap(), &new, Approval::default())
        .unwrap();
    assert_eq!(
        contents(&new)[Path::new("placeholder.dat")],
        Content::OmittedBinary
    );
    assert_eq!(
        contents(&new)[Path::new("src/main.rs")],
        Content::Text("fn main() { /* Δ */ }\n".into())
    );
    assert_eq!(
        fs::metadata(&new).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let session = Session::open(&input, Mode::StructureOnly).unwrap();
    assert_eq!(
        fs::metadata(session.workspace().join("src/main.rs"))
            .unwrap()
            .len(),
        0
    );
    fs::write(session.workspace().join("new.dat"), [0, 1, 2]).unwrap();
    let preview = session.preview().unwrap();
    assert!(preview.drops_content());
    assert!(session
        .save_original(&preview, Approval::default())
        .is_err());
    let structure = temp.path().join("structure.tree");
    session
        .save_as(
            &preview,
            &structure,
            Approval {
                discard_content: true,
                ..Approval::default()
            },
        )
        .unwrap();
    assert!(contents(&structure)
        .values()
        .all(|content| matches!(content, Content::Directory | Content::Empty)));
    assert_eq!(fs::read_to_string(&input).unwrap(), FIXTURE);
}

#[test]
fn refuses_damaged_or_foreign_markers_and_unsafe_workspace_entries() {
    let (temp, input) = fixture();
    let session = Session::open(&input, Mode::Linked).unwrap();
    let other = Session::open(&input, Mode::Linked).unwrap();
    let work = session.workspace();

    let rogue = work.join("foreign.rs");
    fs::copy(other.workspace().join("src/main.rs"), &rogue).unwrap();
    assert!(session
        .preview()
        .unwrap_err()
        .to_string()
        .contains("placeholder"));
    fs::write(&rogue, b"\0CCP-EDIT-1:broken").unwrap();
    assert!(session
        .preview()
        .unwrap_err()
        .to_string()
        .contains("placeholder"));
    fs::remove_file(&rogue).unwrap();
    symlink(&input, &rogue).unwrap();
    assert!(session.preview().is_err());
    fs::remove_file(&rogue).unwrap();
    fs::hard_link(&input, &rogue).unwrap();
    assert!(session.preview().is_err());
    fs::remove_file(&rogue).unwrap();
    rustix::fs::mknodat(
        rustix::fs::CWD,
        &rogue,
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR,
        0,
    )
    .unwrap();
    assert!(session.preview().is_err());
    fs::remove_file(&rogue).unwrap();

    fs::write(work.join("Binary.dat"), "").unwrap();
    assert!(session
        .preview()
        .unwrap_err()
        .to_string()
        .contains("CaseCollision"));
    fs::remove_file(work.join("Binary.dat")).unwrap();
    fs::write(work.join("invalid:name"), "").unwrap();
    assert!(session.preview().is_err());
    fs::remove_file(work.join("invalid:name")).unwrap();
    let deep = (0..65).fold(work.to_owned(), |path, _| path.join("x"));
    fs::create_dir_all(deep).unwrap();
    assert!(session.preview().is_err());

    let link = temp.path().join("link.tree");
    symlink(&input, &link).unwrap();
    assert!(Session::open(&link, Mode::Linked).is_err());
    assert_eq!(fs::read_to_string(&input).unwrap(), FIXTURE);
}

#[test]
fn stale_and_failed_saves_leave_the_source_or_destination_recoverable() {
    let (temp, input) = fixture();
    let session = Session::open(&input, Mode::Linked).unwrap();
    let competing = Session::open(&input, Mode::Linked).unwrap();
    let preview = session.preview().unwrap();
    fs::write(session.workspace().join("added"), "new").unwrap();
    assert!(session
        .save_original(&preview, Approval::default())
        .unwrap_err()
        .to_string()
        .contains("after preview"));
    assert_eq!(fs::read_to_string(&input).unwrap(), FIXTURE);

    let preview = session.preview().unwrap();
    let added = session.workspace().join("added");
    fs::remove_file(&added).unwrap();
    symlink(&input, &added).unwrap();
    assert!(session
        .save_original(&preview, Approval::default())
        .is_err());
    fs::remove_file(&added).unwrap();
    fs::write(&added, "new").unwrap();
    assert_eq!(fs::read_to_string(&input).unwrap(), FIXTURE);
    let preview = session.preview().unwrap();
    let competing_preview = competing.preview().unwrap();
    assert!(session
        .save_original(&competing_preview, Approval::default())
        .is_err());
    competing
        .save_original(&competing_preview, Approval::default())
        .unwrap();
    assert_eq!(fs::read_to_string(&input).unwrap(), FIXTURE);
    assert!(session
        .save_original(&preview, Approval::default())
        .unwrap_err()
        .to_string()
        .contains("since this session started"));

    let destination = temp.path().join("exists.tree");
    fs::write(&destination, "keep").unwrap();
    assert!(session
        .save_as(&preview, &destination, Approval::default())
        .is_err());
    assert_eq!(fs::read_to_string(&destination).unwrap(), "keep");
    assert!(session
        .save_as(
            &preview,
            &session.workspace().join("inside.tree"),
            Approval::default()
        )
        .is_err());
    let recovered = temp.path().join("recovered.tree");
    session
        .save_as(&preview, &recovered, Approval::default())
        .unwrap();
    assert!(contents(&recovered).contains_key(Path::new("added")));
    assert!(fs::read_dir(temp.path()).unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".ccp-edit-")));
}

#[test]
fn enforces_capture_limits_and_can_export_an_empty_blueprint() {
    let (_temp, input) = fixture();
    let session = Session::open(&input, Mode::Linked).unwrap();
    let work = session.workspace();
    let oversized = work.join("oversized");
    fs::File::create(&oversized)
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    assert!(session.preview().is_err());
    for entry in fs::read_dir(work).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            fs::remove_dir_all(entry.path()).unwrap();
        } else {
            fs::remove_file(entry.path()).unwrap();
        }
    }
    let preview = session.preview().unwrap();
    assert!(!preview.ambiguous());
    session
        .save_original(&preview, Approval::default())
        .unwrap();
    assert!(fs::read(&input).unwrap().is_empty());
}

#[test]
fn rejects_a_blueprint_above_the_entry_budget_before_opening_a_workspace() {
    let (_temp, input) = fixture();
    let many = (0..10_001)
        .map(|index| format!("file-{index}\n"))
        .collect::<String>();
    fs::write(&input, &many).unwrap();
    assert!(Session::open(&input, Mode::Linked).is_err());
    assert_eq!(fs::read_to_string(input).unwrap(), many);
}

#[test]
fn cli_needs_confirmation_and_cleans_up_on_eof() {
    let (temp, input) = fixture();
    fs::write(temp.path().join(".ccprc"), "broken [").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_ccp"))
        .arg("edit")
        .arg(&input)
        .arg("--no-open")
        .current_dir(temp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut first = String::new();
    output.read_line(&mut first).unwrap();
    let workspace = PathBuf::from(first.trim_end().strip_prefix("Workspace: ").unwrap());
    fs::rename(workspace.join("src/main.rs"), workspace.join("main.rs")).unwrap();
    let mut input_pipe = child.stdin.take().unwrap();
    input_pipe
        .write_all(b"save\npreview\nsave\nno\nsave\nyes")
        .unwrap();
    drop(input_pipe);
    let remaining = output
        .lines()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
        .join("\n");
    assert!(child.wait().unwrap().success());
    assert!(remaining.contains("Preview the workspace first."));
    assert!(remaining.contains("Preserve content from src/main.rs at main.rs"));
    assert!(remaining.contains("Edit session discarded."));
    assert_eq!(fs::read_to_string(input).unwrap(), FIXTURE);
    assert!(!workspace.exists());
}

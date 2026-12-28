use std::{
    io::{self, BufRead, IsTerminal, Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};

use anyhow::Result;
use ccp_tree::{
    cli::EditCommand,
    edit::{Approval, ChangeKind, Mode, Preview, Session},
};
use inquire::{InquireError, Text};

use crate::escape_controls;

pub(super) fn run(command: &EditCommand) -> Result<()> {
    let mode = if command.with_content {
        Mode::WithContent
    } else if command.structure_only {
        Mode::StructureOnly
    } else {
        Mode::Linked
    };
    let session = Session::open(&command.blueprint, mode)?;
    let mut ui = Console {
        interactive: io::stdin().is_terminal() && io::stdout().is_terminal(),
    };
    println!(
        "Workspace: {}",
        escape_controls(&session.workspace().display().to_string())
    );
    match mode {
        Mode::Linked => println!("Mode: content-linked placeholders. Move or copy these files to preserve their original content."),
        Mode::WithContent => println!("Mode: editable text. Omitted binary and oversized content still use placeholders."),
        Mode::StructureOnly => println!("Mode: structure only. The exported blueprint will contain names and directories."),
    }
    let has_display = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty())
        || std::env::var_os("DISPLAY").is_some_and(|value| !value.is_empty());
    if !command.no_open && ui.interactive && has_display {
        if let Err(error) = open_folder(session.workspace()) {
            eprintln!(
                "Could not open the file manager: {error}. Open the workspace path manually."
            );
        }
    } else {
        println!("Open the workspace path in your file manager or edit it from another terminal.");
    }
    println!("Edits are saved only after preview and confirmation.");
    drive(&session, &mut ui)
}

fn open_folder(path: &Path) -> io::Result<()> {
    let mut child = Command::new("xdg-open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Report early failures before drawing the prompt. A launcher that stays
    // alive is reaped independently of the edit session.
    let (status, result) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = status.send(child.wait());
    });
    match result.recv_timeout(Duration::from_millis(150)) {
        Ok(Ok(status)) if !status.success() => {
            Err(io::Error::other(format!("xdg-open exited with {status}")))
        }
        Ok(Err(error)) => Err(error),
        _ => Ok(()),
    }
}

struct Console {
    interactive: bool,
}

enum Answer {
    Value(String),
    Back,
    Quit,
}

impl Console {
    fn ask(&mut self, label: &str) -> Result<Answer> {
        if self.interactive {
            return match Text::new(label).prompt() {
                Ok(value) => Ok(Answer::Value(value)),
                Err(InquireError::OperationCanceled) => Ok(Answer::Back),
                Err(InquireError::OperationInterrupted | InquireError::IO(_)) => Ok(Answer::Quit),
                Err(error) => Err(error.into()),
            };
        }
        print!("{label} ");
        io::stdout().flush()?;
        let mut line = String::new();
        let read = (&mut io::stdin().lock()).take(8193).read_line(&mut line)?;
        if read == 0 || !line.ends_with('\n') {
            return Ok(Answer::Quit);
        }
        Ok(Answer::Value(
            line.trim_end_matches(['\n', '\r']).to_owned(),
        ))
    }
}

fn drive(session: &Session, ui: &mut Console) -> Result<()> {
    let mut preview = None;
    loop {
        match ui.ask("Choose preview, save, save-as, or discard.")? {
            Answer::Value(value) if value == "preview" => {
                preview = match session.preview() {
                    Ok(current) => {
                        show_preview(&current);
                        Some(current)
                    }
                    Err(error) => {
                        report_error("Preview failed", &error);
                        None
                    }
                };
            }
            Answer::Value(value) if value == "save" || value == "save-as" => {
                let Some(current) = &preview else {
                    println!("Preview the workspace first.");
                    continue;
                };
                let destination = if value == "save-as" {
                    match ui.ask("Path to a new blueprint:")? {
                        Answer::Value(path) if !path.is_empty() => Some(path),
                        Answer::Quit => break,
                        _ => continue,
                    }
                } else {
                    None
                };
                let approval = match approve(ui, current, destination.as_deref())? {
                    Confirmation::Approved(approval) => approval,
                    Confirmation::Back => continue,
                    Confirmation::Quit => break,
                };
                let saved = if let Some(path) = &destination {
                    session.save_as(current, Path::new(path), approval)
                } else {
                    session.save_original(current, approval)
                };
                match saved {
                    Ok(()) => {
                        println!("Blueprint saved.");
                        return Ok(());
                    }
                    Err(error) => {
                        report_error("Save failed", &error);
                        println!("The workspace is still open. Preview again, save as a new file, or discard.");
                    }
                }
            }
            Answer::Value(value) if value == "discard" => break,
            Answer::Quit => break,
            Answer::Value(_) | Answer::Back => println!("Type preview, save, save-as, or discard."),
        }
    }
    println!("Edit session discarded.");
    Ok(())
}

enum Confirmation {
    Approved(Approval),
    Back,
    Quit,
}

fn approve(ui: &mut Console, preview: &Preview, destination: Option<&str>) -> Result<Confirmation> {
    let mut approval = Approval::default();
    if preview.ambiguous() {
        match ui.ask("Confirm removing missing placeholder identities. Type remove to continue.")? {
            Answer::Value(value) if value == "remove" => approval.replace_missing = true,
            Answer::Quit => return Ok(Confirmation::Quit),
            _ => return Ok(Confirmation::Back),
        }
    }
    if preview.drops_content() {
        match ui.ask("This will omit original content. Type structure-only to continue.")? {
            Answer::Value(value) if value == "structure-only" => approval.discard_content = true,
            Answer::Quit => return Ok(Confirmation::Quit),
            _ => return Ok(Confirmation::Back),
        }
    }
    let label = if let Some(path) = destination {
        format!(
            "Save this preview to {}? Type yes to confirm.",
            escape_controls(path)
        )
    } else {
        "Replace the original with this preview? Type yes to confirm.".to_owned()
    };
    match ui.ask(&label)? {
        Answer::Value(value) if value == "yes" => Ok(Confirmation::Approved(approval)),
        Answer::Quit => Ok(Confirmation::Quit),
        _ => Ok(Confirmation::Back),
    }
}

fn report_error(label: &str, error: &anyhow::Error) {
    eprintln!("{label}: {}", escape_controls(&format!("{error:#}")));
}

fn show_preview(preview: &Preview) {
    println!("Preview: {} path changes.", preview.changes().len());
    for change in preview.changes() {
        let path = escape_controls(&change.path.display().to_string());
        match change.kind {
            ChangeKind::Added => println!("Add {path}"),
            ChangeKind::Removed => println!("Remove {path}"),
            ChangeKind::Modified => println!("Modify {path}"),
            ChangeKind::LinkedContent => {
                let original = change.original.as_ref().expect("known placeholder origin");
                println!(
                    "Preserve content from {} at {path}",
                    escape_controls(&original.display().to_string())
                );
            }
        }
    }
    if preview.ambiguous() {
        println!("Some placeholders are missing while other files were added, replaced or moved. Review removals before approving.");
        for path in preview.missing_identities() {
            println!(
                "Missing placeholder for {}",
                escape_controls(&path.display().to_string())
            );
        }
    }
    if preview.drops_content() {
        println!("Saving this structure-only preview removes original content. Use save-as to retain the original blueprint.");
    }
}

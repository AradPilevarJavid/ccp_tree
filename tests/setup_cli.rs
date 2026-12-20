use std::fs;
use std::process::{Command, Stdio};

#[test]
fn setup_requires_a_terminal_before_reading_project_configuration() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    let home = temp.path().join("home");
    fs::create_dir(&project).unwrap();
    fs::create_dir(&home).unwrap();
    fs::write(project.join(".ccprc"), "[broken\n").unwrap();

    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_ccp"))
            .args(args)
            .current_dir(&project)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let result = run(&["setup"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("interactive terminal"));
    assert!(!home.join(".ccprc").exists());

    let help = run(&["setup", "llm", "--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("llm"));
}

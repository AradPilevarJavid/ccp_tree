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

#[test]
fn doctor_is_offline_read_only_and_reports_invalid_config() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let project = temp.path().join("project");
    fs::create_dir(&home).unwrap();
    fs::create_dir(&project).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_ccp"))
            .arg("doctor")
            .current_dir(&project)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("XDG_CACHE_HOME", home.join("cache"))
            .output()
            .unwrap()
    };
    let result = run();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("Index: missing"));
    assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
    let rc = project.join(".ccprc");
    fs::write(&rc, "[llm]\nprovider = 'openai-compatible'\nendpoint = 'https://example.test/v1'\nmodel = 'example'\napi_key_env = 'CCP_DOCTOR_ABSENT_KEY'\n").unwrap();
    let original = fs::read(&rc).unwrap();
    let result = run();
    assert_eq!(result.status.code(), Some(1));
    assert_eq!(fs::read(&rc).unwrap(), original);
    assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
    fs::write(&rc, "[broken\nsecret-value").unwrap();
    let result = run();
    assert_eq!(result.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains(".ccprc"));
    assert!(!stderr.contains("secret-value"));
}

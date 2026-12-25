use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

fn project() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let project = temp.path().join("project");
    fs::create_dir(&home).unwrap();
    fs::create_dir(&project).unwrap();
    (temp, home, project)
}

fn command(project: &Path, home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ccp"));
    command
        .arg("clean")
        .args(args)
        .current_dir(project)
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("XDG_CACHE_HOME", home.join("cache"))
        .stdin(Stdio::null());
    command
}

fn run(project: &Path, home: &Path, args: &[&str]) -> Output {
    command(project, home, args).output().unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn defaults_to_auto_detection_and_removes_build_outputs() {
    let (_temp, home, project) = project();
    write(&project.join("package.json"), "{}");
    write(&project.join("Cargo.toml"), "[package]\nname = \"demo\"\n");
    write(&project.join("Cargo.lock"), "lock");
    write(&project.join(".git/config"), "config");
    write(&project.join("src/index.js"), "source");
    write(&project.join("src/main.rs"), "fn main() {}\n");
    write(&project.join("dist/app.js"), "bundle");
    write(&project.join("target/debug/app"), "binary");

    let output = run(&project, &home, &["--yes"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let printed = stdout(&output);
    assert!(printed.contains("JavaScript / TypeScript"));
    assert!(printed.contains("Rust"));
    assert!(printed.contains("removed"));

    assert!(!project.join("dist").exists());
    assert!(!project.join("target").exists());
    assert!(project.join("package.json").exists());
    assert!(project.join("Cargo.toml").exists());
    assert!(project.join("Cargo.lock").exists());
    assert!(project.join(".git/config").exists());
    assert!(project.join("src/index.js").exists());
    assert!(project.join("src/main.rs").exists());
}

#[test]
fn explicit_language_alias_cleans_only_the_selected_ecosystem() {
    let (_temp, home, project) = project();
    write(&project.join("package.json"), "{}");
    write(&project.join("Cargo.toml"), "[package]\nname = \"demo\"\n");
    write(&project.join("dist/app.js"), "bundle");
    write(&project.join("target/debug/app"), "binary");

    let output = run(&project, &home, &["--lang", "ts", "--yes"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!project.join("dist").exists());
    assert!(project.join("target/debug/app").exists());
    assert!(stdout(&output).contains("dist [js]"));

    let target = project.join("target/debug/app");
    assert!(target.exists());
    let conflict = run(&project, &home, &["--auto", "--lang", "js"]);
    assert!(!conflict.status.success());
    assert!(stderr(&conflict).contains("cannot be used with"));

    let unknown = run(&project, &home, &["--lang", "missing", "--yes"]);
    assert!(!unknown.status.success());
    assert!(stderr(&unknown).contains("unknown ecosystem 'missing'"));
    assert!(target.exists());
}

#[test]
fn dry_run_never_mutates_and_noninteractive_cleanup_requires_yes() {
    let (_temp, home, project) = project();
    write(&project.join("package.json"), "{}");
    write(&project.join("dist/app.js"), "bundle");

    let dry = run(&project, &home, &["--dry-run"]);
    assert!(dry.status.success(), "{}", stderr(&dry));
    assert!(stdout(&dry).contains("Dry run: no files were deleted."));
    assert!(project.join("dist/app.js").exists());

    let mut child = command(&project, &home, &[])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"y\n").unwrap();
    let refused = child.wait_with_output().unwrap();
    assert!(!refused.status.success());
    assert!(stderr(&refused).contains("non-interactive"));
    assert!(stderr(&refused).contains("--yes"));
    assert!(project.join("dist/app.js").exists());

    let cleaned = run(&project, &home, &["--yes"]);
    assert!(cleaned.status.success(), "{}", stderr(&cleaned));
    assert!(!project.join("dist").exists());
}

#[test]
fn dependency_directories_are_removed_only_with_deps() {
    let (_temp, home, project) = project();
    write(&project.join("package.json"), "{}");
    write(&project.join("dist/app.js"), "bundle");
    write(&project.join("node_modules/pkg/index.js"), "dependency");

    let output = run(&project, &home, &["--yes"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!project.join("dist").exists());
    assert!(project.join("node_modules/pkg/index.js").exists());

    write(&project.join("dist/app.js"), "bundle");
    let with_deps = run(&project, &home, &["--yes", "--deps"]);
    assert!(with_deps.status.success(), "{}", stderr(&with_deps));
    assert!(!project.join("dist").exists());
    assert!(!project.join("node_modules").exists());
}

#[test]
fn local_config_extends_targets_and_excludes_directories_inside_targets() {
    let (_temp, home, project) = project();
    write(&project.join("package.json"), "{}");
    write(
        &project.join(".ccprc"),
        "[clean.languages.js]\nadditional_targets = [\"coverage/\"]\nexclude = [\"dist/keep/\"]\n",
    );
    write(&project.join("coverage/report.html"), "report");
    write(&project.join("dist/remove.js"), "bundle");
    write(&project.join("dist/keep/keep.js"), "keep");

    let output = run(&project, &home, &["--yes"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!project.join("coverage").exists());
    assert!(!project.join("dist/remove.js").exists());
    assert!(project.join("dist/keep/keep.js").exists());
    assert!(stdout(&output).contains("partially removed"));
}

#[test]
fn global_config_overrides_local_clean_arrays_per_field() {
    let (_temp, home, project) = project();
    write(&project.join("package.json"), "{}");
    write(
        &project.join(".ccprc"),
        "[clean.languages.js]\nadditional_targets = [\"coverage/\"]\nexclude = [\"dist/keep/\"]\n",
    );
    write(
        &home.join(".ccprc"),
        "[clean.languages.js]\nexclude = [\"coverage/keep/\"]\n",
    );
    write(&project.join("dist/remove.js"), "remove");
    write(&project.join("dist/keep/remove.js"), "remove");
    write(&project.join("coverage/drop.js"), "drop");
    write(&project.join("coverage/keep/keep.js"), "keep");

    let output = run(&project, &home, &["--yes"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!project.join("dist/remove.js").exists());
    assert!(!project.join("dist/keep/remove.js").exists());
    assert!(!project.join("coverage/drop.js").exists());
    assert!(project.join("coverage/keep/keep.js").exists());
}

#[test]
fn custom_ecosystems_detect_and_clean_with_exclusions() {
    let (_temp, home, project) = project();
    write(&project.join("project.godot"), "config");
    write(
        &project.join(".ccprc"),
        "[clean.custom.godot]\ndetect = [\"project.godot\"]\ntargets = [\".godot/\"]\nexclude = [\".godot/keep/\"]\n",
    );
    write(&project.join(".godot/cache/a"), "cache");
    write(&project.join(".godot/keep/b"), "keep");

    let output = run(&project, &home, &["--yes"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!project.join(".godot/cache/a").exists());
    assert!(project.join(".godot/keep/b").exists());
    assert!(project.join("project.godot").exists());
    assert!(stdout(&output).contains("godot"));
}

#[test]
fn disabled_ecosystems_are_skipped_in_auto_mode_and_rejected_when_explicit() {
    let (_temp, home, project) = project();
    write(&project.join("package.json"), "{}");
    write(&project.join("dist/app.js"), "bundle");
    write(
        &project.join(".ccprc"),
        "[clean.languages.js]\nenabled = false\n",
    );

    let automatic = run(&project, &home, &["--yes"]);
    assert!(automatic.status.success(), "{}", stderr(&automatic));
    assert!(stdout(&automatic).contains("Nothing to clean."));
    assert!(project.join("dist/app.js").exists());

    let explicit = run(&project, &home, &["--lang", "js", "--yes"]);
    assert!(!explicit.status.success());
    assert!(stderr(&explicit).contains("disabled"));
    assert!(project.join("dist/app.js").exists());
}

#[test]
fn recursive_discovers_nested_projects() {
    let (_temp, home, project) = project();
    write(&project.join("package.json"), "{}");
    write(&project.join("dist/root.js"), "root");
    write(&project.join("packages/a/package.json"), "{}");
    write(&project.join("packages/a/dist/a.js"), "a");
    write(
        &project.join("packages/b/Cargo.toml"),
        "[package]\nname=\"b\"\n",
    );
    write(&project.join("packages/b/target/b"), "b");

    let shallow = run(&project, &home, &["--yes"]);
    assert!(shallow.status.success(), "{}", stderr(&shallow));
    assert!(!project.join("dist").exists());
    assert!(project.join("packages/a/dist/a.js").exists());
    assert!(project.join("packages/b/target/b").exists());

    write(&project.join("dist/root.js"), "root");
    let recursive = run(&project, &home, &["--recursive", "--yes"]);
    assert!(recursive.status.success(), "{}", stderr(&recursive));
    assert!(!project.join("dist").exists());
    assert!(!project.join("packages/a/dist").exists());
    assert!(!project.join("packages/b/target").exists());
    let printed = stdout(&recursive);
    assert!(printed.contains("packages/a/dist"));
    assert!(printed.contains("packages/b/target"));
}

#[test]
fn sources_lockfiles_configuration_and_vcs_metadata_are_protected() {
    let (_temp, home, project) = project();
    write(&project.join("marker.txt"), "marker");
    write(
        &project.join(".ccprc"),
        "[clean.custom.danger]\ndetect = [\"marker.txt\"]\ntargets = [\"src/\", \"dist/\", \"*.rs\"]\n",
    );
    write(&project.join("main.rs"), "fn main() {}\n");
    write(&project.join("src/main.rs"), "fn main() {}\n");
    write(&project.join("dist/app.js"), "bundle");
    write(&project.join("dist/Cargo.lock"), "lock");
    write(&project.join("dist/.git/config"), "config");

    let output = run(&project, &home, &["--yes"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!project.join("dist/app.js").exists());
    assert!(project.join("main.rs").exists());
    assert!(project.join("src/main.rs").exists());
    assert!(project.join("dist/Cargo.lock").exists());
    assert!(project.join("dist/.git/config").exists());
    assert!(project.join("marker.txt").exists());
    assert!(stdout(&output).contains("partially removed"));
}

#[cfg(unix)]
#[test]
fn symlinks_are_never_followed_inside_targets_or_as_targets() {
    use std::os::unix::fs::symlink;

    let (temp, home, project) = project();
    let outside = temp.path().join("outside");
    write(&outside.join("keep.txt"), "keep");
    write(&project.join("package.json"), "{}");
    write(&project.join("dist/bundle.js"), "bundle");
    symlink(&outside, project.join("dist/link")).unwrap();

    let output = run(&project, &home, &["--yes"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(outside.join("keep.txt").exists());
    assert!(!project.join("dist").exists());

    symlink(&outside, project.join("dist")).unwrap();
    let target_link = run(&project, &home, &["--yes"]);
    assert!(target_link.status.success(), "{}", stderr(&target_link));
    assert!(outside.join("keep.txt").exists());
    assert!(project
        .join("dist")
        .symlink_metadata()
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(stdout(&target_link).contains("Nothing to clean."));
}

#[test]
fn invalid_config_is_reported_with_its_path_and_prevents_deletion() {
    let (_temp, home, project) = project();
    write(&project.join("package.json"), "{}");
    write(&project.join("dist/app.js"), "bundle");
    write(
        &project.join(".ccprc"),
        "[clean.languages.js]\nadditional_targets = [\"../outside/\"]\n",
    );

    let output = run(&project, &home, &["--yes"]);
    assert!(!output.status.success());
    let error = stderr(&output);
    assert!(error.contains(".ccprc"));
    assert!(error.contains("parent directories"));
    assert!(project.join("dist/app.js").exists());
}

#[test]
fn configured_dry_run_cannot_be_bypassed_by_yes() {
    let (_temp, home, project) = project();
    write(&project.join("package.json"), "{}");
    write(&project.join("dist/app.js"), "bundle");
    write(&project.join(".ccprc"), "dry_run = true\n");

    let output = run(&project, &home, &["--yes"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("Dry run: no files were deleted."));
    assert!(project.join("dist/app.js").exists());
}

#[test]
fn python_cleans_recursive_caches_and_optional_environments() {
    let (_temp, home, project) = project();
    write(
        &project.join("pyproject.toml"),
        "[project]\nname = \"demo\"\n",
    );
    write(&project.join("src/pkg/main.py"), "print('hi')\n");
    write(
        &project.join("src/pkg/__pycache__/main.cpython-312.pyc"),
        "cache",
    );
    write(&project.join("root.pyc"), "cache");
    write(&project.join("build/lib/site.py"), "built");
    write(&project.join(".venv/bin/python"), "venv");
    write(&project.join(".pytest_cache/v/cache"), "cache");

    let output = run(&project, &home, &["--yes"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!project.join("src/pkg/__pycache__").exists());
    assert!(!project.join("root.pyc").exists());
    assert!(!project.join("build").exists());
    assert!(!project.join(".pytest_cache").exists());
    assert!(project.join("src/pkg/main.py").exists());
    assert!(project.join(".venv/bin/python").exists());

    write(&project.join("build/lib/site.py"), "built");
    let with_deps = run(&project, &home, &["--yes", "--deps"]);
    assert!(with_deps.status.success(), "{}", stderr(&with_deps));
    assert!(!project.join(".venv").exists());
    assert!(!project.join("build").exists());
    assert!(project.join("src/pkg/main.py").exists());
}

#[test]
fn java_c_and_dotnet_clean_default_targets() {
    let (_temp_java, home_java, java) = project();
    write(&java.join("pom.xml"), "<project/>");
    write(&java.join("Main.java"), "class Main {}\n");
    write(&java.join("target/classes/Main.class"), "class");
    write(&java.join("build/libs/app.jar"), "jar");
    let java_output = run(&java, &home_java, &["--yes"]);
    assert!(java_output.status.success(), "{}", stderr(&java_output));
    assert!(!java.join("target").exists());
    assert!(!java.join("build").exists());
    assert!(java.join("Main.java").exists());

    let (_temp_c, home_c, c_project) = project();
    write(&c_project.join("CMakeLists.txt"), "project(demo)\n");
    write(&c_project.join("main.c"), "int main(void) { return 0; }\n");
    write(&c_project.join("build/a"), "a");
    write(&c_project.join("CMakeFiles/b"), "b");
    write(&c_project.join("cmake-build-debug/c"), "c");
    write(&c_project.join("main.o"), "object");
    let c_output = run(&c_project, &home_c, &["--yes"]);
    assert!(c_output.status.success(), "{}", stderr(&c_output));
    assert!(!c_project.join("build").exists());
    assert!(!c_project.join("CMakeFiles").exists());
    assert!(!c_project.join("cmake-build-debug").exists());
    assert!(!c_project.join("main.o").exists());
    assert!(c_project.join("main.c").exists());

    let (_temp_dotnet, home_dotnet, dotnet) = project();
    write(&dotnet.join("app.csproj"), "<Project/>");
    write(&dotnet.join("Program.cs"), "class Program {}\n");
    write(&dotnet.join("bin/Debug/app.dll"), "dll");
    write(&dotnet.join("obj/Debug/app.obj"), "obj");
    let dotnet_output = run(&dotnet, &home_dotnet, &["--yes"]);
    assert!(dotnet_output.status.success(), "{}", stderr(&dotnet_output));
    assert!(!dotnet.join("bin").exists());
    assert!(!dotnet.join("obj").exists());
    assert!(dotnet.join("Program.cs").exists());
}

#[test]
fn accepts_an_explicit_root_path() {
    let (temp, home, project) = project();
    write(&project.join("package.json"), "{}");
    write(&project.join("dist/app.js"), "bundle");

    let output = Command::new(env!("CARGO_BIN_EXE_ccp"))
        .args(["clean", "project", "--yes"])
        .current_dir(temp.path())
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("XDG_CACHE_HOME", home.join("cache"))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!project.join("dist").exists());
    assert!(project.join("package.json").exists());
}

#[test]
fn clean_help_lists_options() {
    let (_temp, home, project) = project();
    let output = run(&project, &home, &["--help"]);
    assert!(output.status.success());
    let help = stdout(&output);
    for flag in [
        "--lang",
        "--auto",
        "--dry-run",
        "--deps",
        "--recursive",
        "--yes",
    ] {
        assert!(help.contains(flag), "missing {flag} in help: {help}");
    }
}

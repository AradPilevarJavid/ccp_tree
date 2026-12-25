use crate::clean::pattern::CleanPattern;
use crate::clean::plan::{
    display_path, CleanPlan, PlannedProject, PlannedTarget, SkippedCandidate,
};
use crate::clean::safety::{protected_reason, validate_contained_path, ProtectionConfig};
use anyhow::Result;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetStatus {
    Removed,
    Partial,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetReport {
    pub project: PathBuf,
    pub relative: PathBuf,
    pub ecosystem: String,
    pub status: TargetStatus,
    pub files: u64,
    pub directories: u64,
    pub bytes: u64,
    pub skipped: Vec<SkippedCandidate>,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CleanReport {
    pub targets: Vec<TargetReport>,
    pub files: u64,
    pub directories: u64,
    pub bytes: u64,
}

impl CleanReport {
    pub fn has_errors(&self) -> bool {
        self.targets
            .iter()
            .any(|target| !target.errors.is_empty() || target.status == TargetStatus::Failed)
    }
}

pub fn execute_cleanup(plan: &CleanPlan) -> CleanReport {
    let mut report = CleanReport::default();
    for project in &plan.projects {
        for target in &project.targets {
            let target_report = execute_target(project, target);
            report.files += target_report.files;
            report.directories += target_report.directories;
            report.bytes += target_report.bytes;
            report.targets.push(target_report);
        }
    }
    report
}

fn execute_target(project: &PlannedProject, target: &PlannedTarget) -> TargetReport {
    let mut accumulation = Accumulation::default();
    let root = &project.root;
    let absolute = match validate_contained_path(root, &target.relative) {
        Ok(path) => path,
        Err(error) => {
            accumulation.errors.push(error.to_string());
            return finish_report(project, target, accumulation);
        }
    };
    let metadata = match fs::symlink_metadata(&absolute) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            accumulation.skipped.push(SkippedCandidate {
                relative: target.relative.clone(),
                reason: "target no longer exists".to_string(),
            });
            return finish_report(project, target, accumulation);
        }
        Err(error) => {
            accumulation
                .errors
                .push(format!("Failed to inspect cleanup target: {error}"));
            return finish_report(project, target, accumulation);
        }
    };
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        accumulation.skipped.push(SkippedCandidate {
            relative: target.relative.clone(),
            reason: "symbolic link is not followed".to_string(),
        });
        return finish_report(project, target, accumulation);
    }
    let is_dir = file_type.is_dir();
    if let Some(reason) = protected_reason(&target.relative, is_dir, true, &project.protection) {
        accumulation.skipped.push(SkippedCandidate {
            relative: target.relative.clone(),
            reason,
        });
        return finish_report(project, target, accumulation);
    }
    if excluded(&project.exclude, &target.relative, is_dir) {
        accumulation.skipped.push(SkippedCandidate {
            relative: target.relative.clone(),
            reason: "configured exclusion".to_string(),
        });
        return finish_report(project, target, accumulation);
    }

    delete_path(
        root,
        &target.relative,
        true,
        &project.protection,
        &project.exclude,
        &mut accumulation,
    );
    finish_report(project, target, accumulation)
}

fn delete_path(
    project_root: &Path,
    relative: &Path,
    is_target: bool,
    protection: &ProtectionConfig,
    excludes: &[CleanPattern],
    accumulation: &mut Accumulation,
) -> bool {
    let absolute = match validate_contained_path(project_root, relative) {
        Ok(path) => path,
        Err(error) => {
            accumulation.errors.push(error.to_string());
            return false;
        }
    };
    let metadata = match fs::symlink_metadata(&absolute) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            accumulation.skipped.push(SkippedCandidate {
                relative: relative.to_path_buf(),
                reason: "path no longer exists".to_string(),
            });
            return false;
        }
        Err(error) => {
            accumulation
                .errors
                .push(format!("Failed to inspect cleanup path: {error}"));
            return false;
        }
    };
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        if let Some(reason) = protected_reason(relative, false, is_target, protection) {
            accumulation.skipped.push(SkippedCandidate {
                relative: relative.to_path_buf(),
                reason,
            });
            return false;
        }
        if excluded(excludes, relative, false) {
            accumulation.skipped.push(SkippedCandidate {
                relative: relative.to_path_buf(),
                reason: "configured exclusion".to_string(),
            });
            return false;
        }
        if let Err(error) = validate_contained_path(project_root, relative) {
            accumulation.errors.push(error.to_string());
            return false;
        }
        match remove_symlink(&absolute) {
            Ok(()) => {
                accumulation.files += 1;
                accumulation.removed_any = true;
                true
            }
            Err(error) => {
                accumulation
                    .errors
                    .push(format!("Failed to remove symbolic link: {error}"));
                false
            }
        }
    } else if file_type.is_dir() {
        let mut kept = false;
        let entries = match fs::read_dir(&absolute) {
            Ok(entries) => entries,
            Err(error) => {
                accumulation
                    .errors
                    .push(format!("Failed to read directory before removal: {error}"));
                return false;
            }
        };
        let mut paths = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => paths.push(entry.path()),
                Err(error) => {
                    accumulation.errors.push(format!(
                        "Failed to read directory entry before removal: {error}"
                    ));
                    kept = true;
                }
            }
        }
        paths.sort();
        for path in paths {
            let child_relative = match path.strip_prefix(project_root) {
                Ok(relative) => relative.to_path_buf(),
                Err(_) => {
                    accumulation.errors.push(format!(
                        "Cleanup path escaped project containment: {}",
                        path.display()
                    ));
                    kept = true;
                    continue;
                }
            };
            let child_metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => {
                    accumulation.errors.push(format!(
                        "Failed to inspect cleanup path {}: {error}",
                        display_path(&child_relative)
                    ));
                    kept = true;
                    continue;
                }
            };
            let child_type = child_metadata.file_type();
            let child_is_dir = child_type.is_dir();
            if let Some(reason) = protected_reason(&child_relative, child_is_dir, false, protection)
            {
                accumulation.skipped.push(SkippedCandidate {
                    relative: child_relative,
                    reason,
                });
                kept = true;
                continue;
            }
            if excluded(excludes, &child_relative, child_is_dir) {
                accumulation.skipped.push(SkippedCandidate {
                    relative: child_relative,
                    reason: "configured exclusion".to_string(),
                });
                kept = true;
                continue;
            }
            if !delete_path(
                project_root,
                &child_relative,
                false,
                protection,
                excludes,
                accumulation,
            ) {
                kept = true;
            }
        }
        if kept {
            return false;
        }
        if let Err(error) = validate_contained_path(project_root, relative) {
            accumulation.errors.push(error.to_string());
            return false;
        }
        match fs::remove_dir(&absolute) {
            Ok(()) => {
                accumulation.directories += 1;
                accumulation.removed_any = true;
                true
            }
            Err(error) => {
                accumulation
                    .errors
                    .push(format!("Failed to remove directory: {error}"));
                false
            }
        }
    } else {
        if let Some(reason) = protected_reason(relative, false, is_target, protection) {
            accumulation.skipped.push(SkippedCandidate {
                relative: relative.to_path_buf(),
                reason,
            });
            return false;
        }
        if excluded(excludes, relative, false) {
            accumulation.skipped.push(SkippedCandidate {
                relative: relative.to_path_buf(),
                reason: "configured exclusion".to_string(),
            });
            return false;
        }
        if let Err(error) = validate_contained_path(project_root, relative) {
            accumulation.errors.push(error.to_string());
            return false;
        }
        match fs::remove_file(&absolute) {
            Ok(()) => {
                accumulation.files += 1;
                accumulation.bytes += metadata.len();
                accumulation.removed_any = true;
                true
            }
            Err(error) => {
                accumulation
                    .errors
                    .push(format!("Failed to remove file: {error}"));
                false
            }
        }
    }
}

fn remove_symlink(path: &Path) -> std::io::Result<()> {
    fs::remove_file(path).or_else(|file_error| {
        fs::remove_dir(path).map_err(|directory_error| {
            std::io::Error::new(
                file_error.kind(),
                format!(
                    "file removal failed ({file_error}); directory removal failed ({directory_error})"
                ),
            )
        })
    })
}

fn excluded(excludes: &[CleanPattern], relative: &Path, is_dir: bool) -> bool {
    excludes
        .iter()
        .any(|exclude| exclude.matches(relative, is_dir))
}

#[derive(Default)]
struct Accumulation {
    files: u64,
    directories: u64,
    bytes: u64,
    skipped: Vec<SkippedCandidate>,
    errors: Vec<String>,
    removed_any: bool,
}

fn finish_report(
    project: &PlannedProject,
    target: &PlannedTarget,
    accumulation: Accumulation,
) -> TargetReport {
    let status = match (
        accumulation.errors.is_empty(),
        accumulation.removed_any,
        accumulation.skipped.is_empty(),
    ) {
        (true, true, true) => TargetStatus::Removed,
        (true, true, false) => TargetStatus::Partial,
        (true, false, _) => TargetStatus::Skipped,
        (false, true, _) => TargetStatus::Partial,
        (false, false, _) => TargetStatus::Failed,
    };
    TargetReport {
        project: project.display_root.clone(),
        relative: target.relative.clone(),
        ecosystem: target.ecosystem.clone(),
        status,
        files: accumulation.files,
        directories: accumulation.directories,
        bytes: accumulation.bytes,
        skipped: accumulation.skipped,
        errors: accumulation.errors,
    }
}

pub fn cleanup_plan_errors(plan: &CleanPlan) -> Result<()> {
    if plan.errors.is_empty() {
        Ok(())
    } else {
        let first = &plan.errors[0];
        Err(anyhow::anyhow!(
            "cleanup planning encountered {} issue(s), first at {}: {}",
            plan.errors.len(),
            display_path(&first.path),
            first.message
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clean::config::CleanConfig;
    use crate::clean::plan::{plan_cleanup, CleanOptions};
    use std::fs;

    fn write(path: &Path, contents: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, contents).unwrap();
    }

    fn plan(root: &Path, deps: bool) -> CleanPlan {
        plan_cleanup(
            &CleanOptions {
                root: root.to_path_buf(),
                languages: Vec::new(),
                auto: false,
                deps,
                recursive: false,
            },
            &CleanConfig::default(),
        )
        .unwrap()
    }

    #[test]
    fn removes_targets_and_reports_recovered_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(&root.join("Cargo.toml"), "[package]\nname=\"demo\"\n");
        write(&root.join("target/debug/app"), "artifact");
        write(&root.join("target/a.o"), "object");
        write(&root.join("src/main.rs"), "fn main() {}\n");

        let plan = plan(root, false);
        let report = execute_cleanup(&plan);
        assert_eq!(report.targets.len(), 1);
        assert_eq!(report.targets[0].status, TargetStatus::Removed);
        assert_eq!(report.files, 2);
        assert_eq!(report.directories, 2);
        assert_eq!(report.bytes, 14);
        assert!(!root.join("target").exists());
        assert!(root.join("src/main.rs").exists());
    }

    #[test]
    fn keeps_excluded_and_protected_entries_and_marks_partial() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(&root.join("package.json"), "{}");
        write(&root.join("dist/bundle.js"), "bundle");
        write(&root.join("dist/important/keep.js"), "keep");
        write(&root.join("dist/package.json"), "{}");

        let config: CleanConfig = toml::from_str(
            r#"
            [languages.js]
            exclude = ["dist/important/"]
            "#,
        )
        .unwrap();
        let plan = plan_cleanup(
            &CleanOptions {
                root: root.to_path_buf(),
                languages: Vec::new(),
                auto: false,
                deps: false,
                recursive: false,
            },
            &config,
        )
        .unwrap();
        let report = execute_cleanup(&plan);
        assert_eq!(report.targets[0].status, TargetStatus::Partial);
        assert_eq!(report.files, 2);
        assert!(!root.join("dist/bundle.js").exists());
        assert!(root.join("dist/important/keep.js").exists());
        assert!(!root.join("dist/package.json").exists());
    }

    #[test]
    fn does_not_follow_symlinks_during_deletion() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let outside = temp.path().join("outside");
        write(&outside.join("keep.txt"), "keep");
        write(&root.join("package.json"), "{}");
        write(&root.join("dist/bundle.js"), "bundle");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, root.join("dist/link")).unwrap();
        }
        let plan = plan(root, false);
        let report = execute_cleanup(&plan);
        assert_eq!(report.targets[0].status, TargetStatus::Removed);
        assert!(outside.join("keep.txt").exists());
        assert!(!root.join("dist").exists());
    }
}

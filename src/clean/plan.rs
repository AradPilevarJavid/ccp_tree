use crate::clean::config::CleanConfig;
use crate::clean::pattern::CleanPattern;
use crate::clean::rules::{ResolvedEcosystem, ResolvedRules};
use crate::clean::safety::{protected_reason, validate_contained_path, ProtectionConfig};
use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct CleanOptions {
    pub root: PathBuf,
    pub languages: Vec<String>,
    pub auto: bool,
    pub deps: bool,
    pub recursive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EcosystemDetection {
    pub name: String,
    pub display: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedCandidate {
    pub relative: PathBuf,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct PlannedTarget {
    pub relative: PathBuf,
    pub ecosystem: String,
    pub files: u64,
    pub directories: u64,
    pub bytes: u64,
    pub skipped: Vec<SkippedCandidate>,
}

#[derive(Debug, Clone)]
pub struct PlannedProject {
    pub root: PathBuf,
    pub display_root: PathBuf,
    pub ecosystems: Vec<EcosystemDetection>,
    pub targets: Vec<PlannedTarget>,
    pub skipped: Vec<SkippedCandidate>,
    pub exclude: Vec<CleanPattern>,
    pub protection: ProtectionConfig,
    pub files: u64,
    pub directories: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanIssue {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct CleanPlan {
    pub root: PathBuf,
    pub projects: Vec<PlannedProject>,
    pub errors: Vec<PlanIssue>,
    pub files: u64,
    pub directories: u64,
    pub bytes: u64,
    pub deps: bool,
}

pub fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    if text.is_empty() {
        ".".to_string()
    } else {
        text
    }
}

pub fn plan_cleanup(options: &CleanOptions, config: &CleanConfig) -> Result<CleanPlan> {
    if options.auto && !options.languages.is_empty() {
        bail!("--auto cannot be combined with --lang");
    }
    config.validate()?;
    let root = canonical_project_root(&options.root)?;
    let rules = ResolvedRules::resolve(config)?;
    let explicit = if options.languages.is_empty() {
        None
    } else {
        Some(rules.resolve_requested(&options.languages)?)
    };

    let mut errors = Vec::new();
    let mut projects = Vec::new();

    let root_ecosystems: Vec<&ResolvedEcosystem> = match &explicit {
        Some(selected) => selected.clone(),
        None => detect_ecosystems(&root, &rules, None)?,
    };

    let mut skip_root_targets = Vec::new();
    if !root_ecosystems.is_empty() {
        let planned = plan_project(&root, &root, &root_ecosystems, options.deps, &mut errors)?;
        skip_root_targets = planned
            .targets
            .iter()
            .map(|target| planned.root.join(&target.relative))
            .collect();
        if !planned.ecosystems.is_empty() {
            projects.push(planned);
        }
    }

    if options.recursive {
        let nested = discover_nested_projects(
            &root,
            &rules,
            explicit.as_deref(),
            &skip_root_targets,
            &mut errors,
        )?;
        for nested_root in nested {
            let selected: Vec<&ResolvedEcosystem> = match &explicit {
                Some(selected) => detect_ecosystems(&nested_root, &rules, Some(selected))?,
                None => detect_ecosystems(&nested_root, &rules, None)?,
            };
            if selected.is_empty() {
                continue;
            }
            let planned = plan_project(&root, &nested_root, &selected, options.deps, &mut errors)?;
            if !planned.ecosystems.is_empty() {
                projects.push(planned);
            }
        }
    }

    dedupe_projects(&mut projects, &root);
    projects.retain(|project| !project.targets.is_empty());
    let files = projects.iter().map(|project| project.files).sum();
    let directories = projects.iter().map(|project| project.directories).sum();
    let bytes = projects.iter().map(|project| project.bytes).sum();
    Ok(CleanPlan {
        root,
        projects,
        errors,
        files,
        directories,
        bytes,
        deps: options.deps,
    })
}

pub fn canonical_project_root(root: &Path) -> Result<PathBuf> {
    let metadata = fs::metadata(root)
        .with_context(|| format!("Project directory does not exist: {}", root.display()))?;
    if !metadata.is_dir() {
        bail!("Project path is not a directory: {}", root.display());
    }
    fs::canonicalize(root)
        .with_context(|| format!("Failed to resolve project directory {}", root.display()))
}

fn detect_ecosystems<'a>(
    root: &Path,
    rules: &'a ResolvedRules,
    only: Option<&[&'a ResolvedEcosystem]>,
) -> Result<Vec<&'a ResolvedEcosystem>> {
    let candidates: Vec<&ResolvedEcosystem> = match only {
        Some(selected) => selected
            .iter()
            .copied()
            .filter(|ecosystem| ecosystem.enabled)
            .collect(),
        None => rules
            .ecosystems
            .iter()
            .filter(|ecosystem| ecosystem.enabled)
            .collect(),
    };
    let mut detected = Vec::new();
    for ecosystem in candidates {
        if ecosystem_markers_present(root, ecosystem)? {
            detected.push(ecosystem);
        }
    }
    Ok(detected)
}

fn ecosystem_markers_present(root: &Path, ecosystem: &ResolvedEcosystem) -> Result<bool> {
    for marker in &ecosystem.detect {
        if marker_present(root, marker)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn marker_present(root: &Path, marker: &CleanPattern) -> Result<bool> {
    if let Some(literal) = marker.literal_path() {
        let path = root.join(&literal);
        return match fs::symlink_metadata(&path) {
            Ok(metadata) => Ok(!marker.is_directory_only() || metadata.file_type().is_dir()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error)
                .with_context(|| format!("Failed to inspect detection marker {}", path.display())),
        };
    }

    let max_depth = marker.depth().max(1);
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((directory, depth)) = stack.pop() {
        if depth >= max_depth {
            continue;
        }
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "Failed to read directory while detecting ecosystems: {}",
                        directory.display()
                    )
                })
            }
        };
        let mut paths = Vec::new();
        for entry in entries {
            paths.push(
                entry
                    .with_context(|| format!("Failed to read entry in {}", directory.display()))?
                    .path(),
            );
        }
        paths.sort();
        for path in paths {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("Failed to inspect detection marker {}", path.display())
                    })
                }
            };
            let file_type = metadata.file_type();
            let is_dir = file_type.is_dir();
            if marker.matches(relative, is_dir) {
                return Ok(true);
            }
            if is_dir && !file_type.is_symlink() && depth + 1 < max_depth {
                stack.push((path, depth + 1));
            }
        }
    }
    Ok(false)
}

fn plan_project(
    plan_root: &Path,
    project_root: &Path,
    ecosystems: &[&ResolvedEcosystem],
    deps: bool,
    errors: &mut Vec<PlanIssue>,
) -> Result<PlannedProject> {
    let display_root = project_root
        .strip_prefix(plan_root)
        .unwrap_or(project_root)
        .to_path_buf();
    let mut excludes = Vec::new();
    let mut marker_seen = BTreeSet::new();
    let mut protection = ProtectionConfig::default();
    let mut detected = Vec::new();

    for ecosystem in ecosystems {
        detected.push(EcosystemDetection {
            name: ecosystem.name.clone(),
            display: ecosystem.display.clone(),
        });
        for pattern in &ecosystem.exclude {
            if excludes
                .iter()
                .all(|existing: &CleanPattern| existing.display() != pattern.display())
            {
                excludes.push(pattern.clone());
            }
        }
        for marker in &ecosystem.detect {
            if marker_seen.insert(marker.display().to_string()) {
                protection.markers.push(marker.clone());
            }
        }
    }

    let mut target_map: BTreeMap<PathBuf, (String, bool)> = BTreeMap::new();
    let mut skipped = Vec::new();

    for ecosystem in ecosystems {
        let mut patterns: Vec<&CleanPattern> = ecosystem.targets.iter().collect();
        if deps {
            patterns.extend(ecosystem.dependency_targets.iter());
        }
        for pattern in patterns {
            let matches = find_matches(
                plan_root,
                project_root,
                pattern,
                &excludes,
                &protection,
                &mut skipped,
                errors,
            )?;
            for (relative, is_dir) in matches {
                target_map
                    .entry(relative)
                    .or_insert_with(|| (ecosystem.name.clone(), is_dir));
            }
        }
    }

    let mut candidates: Vec<(PathBuf, String, bool)> = target_map
        .into_iter()
        .map(|(relative, (ecosystem, is_dir))| (relative, ecosystem, is_dir))
        .collect();
    candidates.sort_by(|left, right| {
        left.0
            .components()
            .count()
            .cmp(&right.0.components().count())
            .then_with(|| left.0.cmp(&right.0))
    });

    let mut selected_ancestors = BTreeSet::new();
    let mut targets = Vec::new();
    for (relative, ecosystem, _) in candidates {
        if has_selected_ancestor(&relative, &selected_ancestors) {
            continue;
        }
        selected_ancestors.insert(relative.clone());
        let measure = match measure_target(
            plan_root,
            project_root,
            &relative,
            &protection,
            &excludes,
            errors,
        )? {
            Some(measure) => measure,
            None => continue,
        };
        if measure.skipped.iter().any(|item| item.relative == relative) {
            if let Some(item) = measure
                .skipped
                .iter()
                .find(|item| item.relative == relative)
            {
                skipped.push(SkippedCandidate {
                    relative,
                    reason: item.reason.clone(),
                });
            }
            continue;
        }
        if measure.files == 0 && measure.directories == 0 && measure.bytes == 0 {
            if !measure.skipped.is_empty() {
                skipped.push(SkippedCandidate {
                    relative,
                    reason: "contains only excluded or protected paths".to_string(),
                });
            }
            continue;
        }
        targets.push(PlannedTarget {
            relative,
            ecosystem,
            files: measure.files,
            directories: measure.directories,
            bytes: measure.bytes,
            skipped: measure.skipped,
        });
    }

    let files = targets.iter().map(|target| target.files).sum();
    let directories = targets.iter().map(|target| target.directories).sum();
    let bytes = targets.iter().map(|target| target.bytes).sum();
    skipped.sort_by(|left, right| {
        left.relative
            .cmp(&right.relative)
            .then_with(|| left.reason.cmp(&right.reason))
    });
    skipped.dedup();

    Ok(PlannedProject {
        root: project_root.to_path_buf(),
        display_root,
        ecosystems: detected,
        targets,
        skipped,
        exclude: excludes,
        protection,
        files,
        directories,
        bytes,
    })
}

fn find_matches(
    plan_root: &Path,
    project_root: &Path,
    pattern: &CleanPattern,
    excludes: &[CleanPattern],
    protection: &ProtectionConfig,
    skipped: &mut Vec<SkippedCandidate>,
    errors: &mut Vec<PlanIssue>,
) -> Result<Vec<(PathBuf, bool)>> {
    let max_depth = if pattern.is_recursive() {
        None
    } else {
        Some(pattern.depth())
    };
    let mut matches = Vec::new();
    let mut stack = vec![(project_root.to_path_buf(), 0usize)];

    while let Some((directory, depth)) = stack.pop() {
        if max_depth.is_some_and(|limit| depth >= limit) {
            continue;
        }
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                errors.push(PlanIssue {
                    path: plan_relative(plan_root, &directory),
                    message: format!("Failed to read directory during cleanup scan: {error}"),
                });
                continue;
            }
        };
        let mut paths = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => paths.push(entry.path()),
                Err(error) => errors.push(PlanIssue {
                    path: plan_relative(plan_root, &directory),
                    message: format!("Failed to read directory entry during cleanup scan: {error}"),
                }),
            }
        }
        paths.sort();
        for path in paths.into_iter().rev() {
            let relative = path
                .strip_prefix(project_root)
                .unwrap_or(&path)
                .to_path_buf();
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    errors.push(PlanIssue {
                        path: plan_relative(plan_root, &path),
                        message: format!("Failed to inspect path during cleanup scan: {error}"),
                    });
                    continue;
                }
            };
            let file_type = metadata.file_type();
            let is_symlink = file_type.is_symlink();
            let is_dir = file_type.is_dir();
            let matched = pattern.matches(&relative, is_dir);
            let excluded = excludes
                .iter()
                .any(|exclude| exclude.matches(&relative, is_dir));

            if matched {
                if excluded {
                    skipped.push(SkippedCandidate {
                        relative,
                        reason: "configured exclusion".to_string(),
                    });
                    continue;
                }
                if let Some(reason) = protected_reason(&relative, is_dir, true, protection) {
                    skipped.push(SkippedCandidate { relative, reason });
                    continue;
                }
                if is_symlink {
                    skipped.push(SkippedCandidate {
                        relative,
                        reason: "symbolic link is not followed".to_string(),
                    });
                    continue;
                }
                matches.push((relative, is_dir));
                continue;
            }

            if is_dir && !is_symlink && !excluded {
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default();
                if !crate::clean::safety::is_vcs_name(name)
                    && !is_generated_or_dependency_name(name)
                {
                    stack.push((path, depth + 1));
                }
            }
        }
    }
    Ok(matches)
}

fn has_selected_ancestor(relative: &Path, selected: &BTreeSet<PathBuf>) -> bool {
    let mut current = relative.parent();
    while let Some(parent) = current {
        if parent.as_os_str().is_empty() {
            break;
        }
        if selected.contains(parent) {
            return true;
        }
        current = parent.parent();
    }
    false
}

struct Measure {
    files: u64,
    directories: u64,
    bytes: u64,
    skipped: Vec<SkippedCandidate>,
}

fn measure_target(
    plan_root: &Path,
    project_root: &Path,
    relative: &Path,
    protection: &ProtectionConfig,
    excludes: &[CleanPattern],
    errors: &mut Vec<PlanIssue>,
) -> Result<Option<Measure>> {
    let absolute = match validate_contained_path(project_root, relative) {
        Ok(path) => path,
        Err(error) => {
            errors.push(PlanIssue {
                path: plan_relative(plan_root, &project_root.join(relative)),
                message: error.to_string(),
            });
            return Ok(None);
        }
    };
    let metadata = match fs::symlink_metadata(&absolute) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            errors.push(PlanIssue {
                path: plan_relative(plan_root, &absolute),
                message: format!("Failed to inspect cleanup target: {error}"),
            });
            return Ok(None);
        }
    };
    let file_type = metadata.file_type();
    let is_dir = file_type.is_dir();
    if file_type.is_symlink() {
        return Ok(Some(Measure {
            files: 0,
            directories: 0,
            bytes: 0,
            skipped: vec![SkippedCandidate {
                relative: relative.to_path_buf(),
                reason: "symbolic link is not followed".to_string(),
            }],
        }));
    }
    if excludes
        .iter()
        .any(|exclude| exclude.matches(relative, is_dir))
    {
        return Ok(Some(Measure {
            files: 0,
            directories: 0,
            bytes: 0,
            skipped: vec![SkippedCandidate {
                relative: relative.to_path_buf(),
                reason: "configured exclusion".to_string(),
            }],
        }));
    }
    if let Some(reason) = protected_reason(relative, is_dir, true, protection) {
        return Ok(Some(Measure {
            files: 0,
            directories: 0,
            bytes: 0,
            skipped: vec![SkippedCandidate {
                relative: relative.to_path_buf(),
                reason,
            }],
        }));
    }
    if !is_dir {
        return Ok(Some(Measure {
            files: 1,
            directories: 0,
            bytes: metadata.len(),
            skipped: Vec::new(),
        }));
    }

    let result = measure_directory(
        plan_root,
        project_root,
        &absolute,
        protection,
        excludes,
        errors,
    )?;
    Ok(Some(Measure {
        files: result.files,
        directories: result.directories,
        bytes: result.bytes,
        skipped: result.skipped,
    }))
}

struct DirectoryMeasure {
    files: u64,
    directories: u64,
    bytes: u64,
    skipped: Vec<SkippedCandidate>,
    removable: bool,
}

fn measure_directory(
    plan_root: &Path,
    project_root: &Path,
    absolute: &Path,
    protection: &ProtectionConfig,
    excludes: &[CleanPattern],
    errors: &mut Vec<PlanIssue>,
) -> Result<DirectoryMeasure> {
    let mut result = DirectoryMeasure {
        files: 0,
        directories: 0,
        bytes: 0,
        skipped: Vec::new(),
        removable: true,
    };
    let entries = match fs::read_dir(absolute) {
        Ok(entries) => entries,
        Err(error) => {
            errors.push(PlanIssue {
                path: plan_relative(plan_root, absolute),
                message: format!("Failed to read directory during cleanup planning: {error}"),
            });
            result.removable = false;
            return Ok(result);
        }
    };
    let mut paths = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => paths.push(entry.path()),
            Err(error) => {
                errors.push(PlanIssue {
                    path: plan_relative(plan_root, absolute),
                    message: format!(
                        "Failed to read directory entry during cleanup planning: {error}"
                    ),
                });
                result.removable = false;
            }
        }
    }
    paths.sort();
    for path in paths {
        let child_relative = path.strip_prefix(project_root).unwrap_or(&path);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                errors.push(PlanIssue {
                    path: plan_relative(plan_root, &path),
                    message: format!("Failed to inspect cleanup path: {error}"),
                });
                result.removable = false;
                continue;
            }
        };
        let file_type = metadata.file_type();
        let is_symlink = file_type.is_symlink();
        let is_dir = file_type.is_dir();
        if excludes
            .iter()
            .any(|exclude| exclude.matches(child_relative, is_dir))
        {
            result.skipped.push(SkippedCandidate {
                relative: child_relative.to_path_buf(),
                reason: "configured exclusion".to_string(),
            });
            result.removable = false;
            continue;
        }
        if let Some(reason) = protected_reason(child_relative, is_dir, false, protection) {
            result.skipped.push(SkippedCandidate {
                relative: child_relative.to_path_buf(),
                reason,
            });
            result.removable = false;
            continue;
        }
        if is_symlink {
            result.files += 1;
            continue;
        }
        if is_dir {
            let child =
                measure_directory(plan_root, project_root, &path, protection, excludes, errors)?;
            result.files += child.files;
            result.bytes += child.bytes;
            result.skipped.extend(child.skipped);
            result.directories += child.directories;
            if !child.removable {
                result.removable = false;
            }
        } else {
            result.files += 1;
            result.bytes += metadata.len();
        }
    }
    if result.removable {
        result.directories += 1;
    }
    Ok(result)
}

fn discover_nested_projects(
    root: &Path,
    rules: &ResolvedRules,
    explicit: Option<&[&ResolvedEcosystem]>,
    skip_prefixes: &[PathBuf],
    errors: &mut Vec<PlanIssue>,
) -> Result<Vec<PathBuf>> {
    let mut found = BTreeSet::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                errors.push(PlanIssue {
                    path: plan_relative(root, &directory),
                    message: format!(
                        "Failed to read directory during recursive discovery: {error}"
                    ),
                });
                continue;
            }
        };
        let mut paths = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => paths.push(entry.path()),
                Err(error) => errors.push(PlanIssue {
                    path: plan_relative(root, &directory),
                    message: format!(
                        "Failed to read directory entry during recursive discovery: {error}"
                    ),
                }),
            }
        }
        paths.sort();
        for path in paths.into_iter().rev() {
            let metadata = match fs::symlink_metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    errors.push(PlanIssue {
                        path: plan_relative(root, &path),
                        message: format!(
                            "Failed to inspect directory during recursive discovery: {error}"
                        ),
                    });
                    continue;
                }
            };
            let file_type = metadata.file_type();
            if !file_type.is_dir() || file_type.is_symlink() {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if is_generated_or_dependency_name(name) {
                continue;
            }
            if skip_prefixes
                .iter()
                .any(|prefix| path == *prefix || path.starts_with(prefix))
            {
                continue;
            }
            let detected: Vec<&ResolvedEcosystem> = match explicit {
                Some(selected) => detect_ecosystems(&path, rules, Some(selected))?,
                None => detect_ecosystems(&path, rules, None)?,
            };
            if !detected.is_empty() {
                found.insert(path.clone());
            }
            stack.push(path);
        }
    }
    Ok(found.into_iter().collect())
}

fn is_generated_or_dependency_name(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".hg"
            | ".svn"
            | ".bzr"
            | "_darcs"
            | "node_modules"
            | "target"
            | "dist"
            | "build"
            | "out"
            | ".next"
            | ".vite"
            | ".nuxt"
            | ".svelte-kit"
            | ".turbo"
            | ".cache"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
            | "__pycache__"
            | ".venv"
            | "venv"
            | ".tox"
            | ".gradle"
            | ".eggs"
            | "htmlcov"
            | "CMakeFiles"
            | "bin"
            | "obj"
            | "cmake-build-debug"
            | "cmake-build-release"
    ) || name.starts_with("cmake-build-")
        || name.ends_with(".egg-info")
}

fn dedupe_projects(projects: &mut [PlannedProject], plan_root: &Path) {
    let mut entries = Vec::new();
    for (project_index, project) in projects.iter().enumerate() {
        for (target_index, target) in project.targets.iter().enumerate() {
            let absolute = project.root.join(&target.relative);
            entries.push((absolute, project_index, target_index));
        }
    }
    entries.sort_by(|left, right| {
        left.0
            .components()
            .count()
            .cmp(&right.0.components().count())
            .then_with(|| left.0.cmp(&right.0))
    });
    let mut selected: BTreeSet<PathBuf> = BTreeSet::new();
    let mut keep: Vec<Vec<bool>> = projects
        .iter()
        .map(|project| vec![false; project.targets.len()])
        .collect();
    for (absolute, project_index, target_index) in entries {
        let mut parent = absolute.parent();
        let mut subsumed = false;
        while let Some(candidate) = parent {
            if candidate == plan_root || candidate.as_os_str().is_empty() {
                break;
            }
            if selected.contains(candidate) {
                subsumed = true;
                break;
            }
            parent = candidate.parent();
        }
        if selected.contains(&absolute) {
            subsumed = true;
        }
        if subsumed {
            continue;
        }
        selected.insert(absolute);
        keep[project_index][target_index] = true;
    }
    for (project_index, project) in projects.iter_mut().enumerate() {
        let mut index = 0;
        project.targets.retain(|_| {
            let keep_target = keep[project_index][index];
            index += 1;
            keep_target
        });
        project.files = project.targets.iter().map(|target| target.files).sum();
        project.directories = project
            .targets
            .iter()
            .map(|target| target.directories)
            .sum();
        project.bytes = project.targets.iter().map(|target| target.bytes).sum();
    }
}

fn plan_relative(plan_root: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(plan_root).unwrap_or(path).to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    #[test]
    fn plans_mixed_language_projects_without_touching_unrelated_build_dirs() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(&root.join("Cargo.toml"), "[package]\nname = \"demo\"\n");
        write(&root.join("package.json"), "{}");
        write(&root.join("target/debug/app"), "binary");
        write(&root.join("dist/bundle.js"), "bundle");
        write(&root.join("build/bundle.js"), "bundle");
        write(&root.join("src/main.rs"), "fn main() {}\n");
        write(&root.join("web/build/keep.txt"), "source-like directory");

        let plan = plan_cleanup(
            &CleanOptions {
                root: root.to_path_buf(),
                languages: Vec::new(),
                auto: false,
                deps: false,
                recursive: false,
            },
            &CleanConfig::default(),
        )
        .unwrap();

        let names: Vec<String> = plan
            .projects
            .iter()
            .flat_map(|project| project.targets.iter())
            .map(|target| display_path(&target.relative))
            .collect();
        assert!(names.contains(&"target".to_string()));
        assert!(names.contains(&"dist".to_string()));
        assert!(names.contains(&"build".to_string()));
        assert!(plan.projects[0].ecosystems.iter().any(|e| e.name == "rust"));
        assert!(plan.projects[0].ecosystems.iter().any(|e| e.name == "js"));
        assert!(plan.errors.is_empty());
    }

    #[test]
    fn plans_custom_ecosystems_and_exclusions_inside_targets() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(&root.join("project.godot"), "config");
        write(&root.join(".godot/cache/file"), "cache");
        write(&root.join(".godot/keep/file"), "keep");
        let config: CleanConfig = toml::from_str(
            r#"
            [custom.godot]
            detect = ["project.godot"]
            targets = [".godot/"]
            exclude = [".godot/keep/"]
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
        let target = &plan.projects[0].targets[0];
        assert_eq!(display_path(&target.relative), ".godot");
        assert_eq!(target.files, 1);
        assert_eq!(target.directories, 1);
        assert!(target
            .skipped
            .iter()
            .any(|item| display_path(&item.relative) == ".godot/keep"));
    }

    #[test]
    fn recursive_discovery_plans_nested_projects_once() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(&root.join("packages/a/package.json"), "{}");
        write(&root.join("packages/a/dist/a.js"), "built");
        write(&root.join("packages/a/src/a.js"), "source");
        write(
            &root.join("packages/b/Cargo.toml"),
            "[package]\nname=\"b\"\n",
        );
        write(&root.join("packages/b/target/debug/b"), "built");
        write(&root.join("packages/b/src/main.rs"), "fn main() {}\n");

        let plan = plan_cleanup(
            &CleanOptions {
                root: root.to_path_buf(),
                languages: Vec::new(),
                auto: false,
                deps: false,
                recursive: true,
            },
            &CleanConfig::default(),
        )
        .unwrap();
        let project_displays: Vec<String> = plan
            .projects
            .iter()
            .map(|project| display_path(&project.display_root))
            .collect();
        assert!(project_displays.contains(&"packages/a".to_string()));
        assert!(project_displays.contains(&"packages/b".to_string()));
        assert!(plan
            .projects
            .iter()
            .flat_map(|project| project.targets.iter())
            .any(|target| display_path(&target.relative) == "dist"));
        assert!(plan
            .projects
            .iter()
            .flat_map(|project| project.targets.iter())
            .any(|target| display_path(&target.relative) == "target"));
    }
}

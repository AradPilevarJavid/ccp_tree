use crate::clean::pattern::CleanPattern;
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct ProtectionConfig {
    pub markers: Vec<CleanPattern>,
}

const VCS_DIRECTORIES: &[&str] = &[".git", ".hg", ".svn", ".bzr", "_darcs", "CVS"];

const SOURCE_DIRECTORIES: &[&str] = &[
    "src",
    "lib",
    "app",
    "tests",
    "test",
    "docs",
    "doc",
    "examples",
    "benches",
    ".github",
    ".gitlab",
    ".circleci",
];

const ESSENTIAL_CONFIG_FILES: &[&str] = &[
    ".ccprc",
    ".gitignore",
    ".gitattributes",
    ".gitmodules",
    ".mktreeignore",
    "Cargo.toml",
    "package.json",
    "tsconfig.json",
    "jsconfig.json",
    "pyproject.toml",
    "setup.py",
    "setup.cfg",
    "requirements.txt",
    "Pipfile",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
    "CMakeLists.txt",
    "Makefile",
    "makefile",
    "GNUmakefile",
    "meson.build",
    "configure.ac",
    "configure.in",
    "conanfile.txt",
    "conanfile.py",
    "vcpkg.json",
    "project.godot",
    "global.json",
    "Directory.Build.props",
    "Directory.Build.targets",
    "rust-toolchain",
    "rust-toolchain.toml",
    "flake.nix",
    "Gemfile",
    "composer.json",
    "mix.exs",
    "pubspec.yaml",
];

const LOCK_FILE_NAMES: &[&str] = &[
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lockb",
    "poetry.lock",
    "Pipfile.lock",
    "uv.lock",
    "Gemfile.lock",
    "composer.lock",
    "go.sum",
    "gradle.lockfile",
    "packages.lock.json",
    "mix.lock",
    "pubspec.lock",
    "Package.resolved",
    "Cargo.lock",
];

const SOURCE_EXTENSIONS: &[&str] = &[
    "rs", "py", "pyi", "js", "jsx", "ts", "tsx", "mjs", "cjs", "c", "cc", "cpp", "cxx", "h", "hh",
    "hpp", "hxx", "java", "kt", "kts", "cs", "fs", "vb", "go", "rb", "php", "swift", "m", "mm",
    "scala", "sh", "bash", "zsh", "ps1", "sql", "html", "htm", "css", "scss", "sass", "less",
    "vue", "svelte", "dart", "lua", "pl", "r", "ex",
];

pub fn is_vcs_name(name: &str) -> bool {
    VCS_DIRECTORIES.contains(&name)
}

pub fn is_lockfile(name: &str) -> bool {
    name.ends_with(".lock") || LOCK_FILE_NAMES.contains(&name)
}

pub fn is_essential_config(name: &str) -> bool {
    ESSENTIAL_CONFIG_FILES.contains(&name)
        || [".csproj", ".fsproj", ".vbproj", ".sln"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

pub fn is_source_file_name(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            SOURCE_EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(extension))
        })
}

pub fn is_source_directory_name(name: &str) -> bool {
    SOURCE_DIRECTORIES
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(name))
}

pub fn protected_reason(
    relative: &Path,
    is_dir: bool,
    is_target: bool,
    protection: &ProtectionConfig,
) -> Option<String> {
    let components: Vec<&str> = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(value) => value.to_str(),
            _ => None,
        })
        .collect();
    if components.is_empty() {
        return Some("project root".to_string());
    }
    if components.iter().any(|component| is_vcs_name(component)) {
        return Some("version-control metadata".to_string());
    }
    let name = *components.last().unwrap();
    if !is_dir && is_lockfile(name) {
        return Some("lockfile".to_string());
    }
    if components.len() == 1 && is_essential_config(name) {
        return Some("essential project configuration".to_string());
    }
    if protection
        .markers
        .iter()
        .any(|marker| marker.matches(relative, is_dir))
    {
        return Some("ecosystem detection marker".to_string());
    }
    if is_target {
        if !is_dir && is_source_file_name(name) {
            return Some("source file".to_string());
        }
        if is_dir && is_source_directory_name(name) {
            return Some("source directory".to_string());
        }
    }
    None
}

pub fn ensure_safe_relative(relative: &Path) -> Result<()> {
    if relative.as_os_str().is_empty() {
        bail!("cleanup path cannot be the project root");
    }
    for component in relative.components() {
        match component {
            Component::Normal(_) => {}
            Component::CurDir => {
                bail!(
                    "cleanup paths must not contain '.' components: {}",
                    relative.display()
                )
            }
            Component::ParentDir => {
                bail!(
                    "cleanup paths must not contain parent traversal ('..'): {}",
                    relative.display()
                )
            }
            Component::RootDir | Component::Prefix(_) => {
                bail!(
                    "cleanup paths must be relative to the project root: {}",
                    relative.display()
                )
            }
        }
    }
    Ok(())
}

pub fn find_symlink_ancestor(root: &Path, relative: &Path) -> Result<Option<PathBuf>> {
    ensure_safe_relative(relative)?;
    let components: Vec<_> = relative.components().collect();
    let mut current = root.to_path_buf();
    for (index, component) in components.iter().enumerate() {
        if index + 1 == components.len() {
            break;
        }
        current.push(component);
        let metadata = match fs::symlink_metadata(&current) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "Failed to inspect cleanup path component {}",
                        current.display()
                    )
                })
            }
        };
        if metadata.file_type().is_symlink() {
            return Ok(Some(current));
        }
    }
    Ok(None)
}

pub fn validate_contained_path(root: &Path, relative: &Path) -> Result<PathBuf> {
    ensure_safe_relative(relative)?;
    let absolute = root.join(relative);
    if absolute == root || !absolute.starts_with(root) {
        bail!(
            "cleanup path {} is outside the project root {}",
            relative.display(),
            root.display()
        );
    }
    if let Some(link) = find_symlink_ancestor(root, relative)? {
        bail!(
            "refusing to follow symbolic link inside cleanup path: {}",
            link.display()
        );
    }
    if let Some(parent) = absolute.parent() {
        if let Ok(canonical_parent) = parent.canonicalize() {
            if !canonical_parent.starts_with(root) {
                bail!(
                    "cleanup path {} resolves outside the project root {}",
                    relative.display(),
                    root.display()
                );
            }
        }
    }
    Ok(absolute)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn protection_with_markers(markers: &[&str]) -> ProtectionConfig {
        ProtectionConfig {
            markers: markers
                .iter()
                .map(|marker| CleanPattern::parse_marker(marker).unwrap())
                .collect(),
        }
    }

    #[test]
    fn protects_sources_lockfiles_vcs_and_configuration() {
        let protection = protection_with_markers(&["framework.toml"]);

        assert_eq!(
            protected_reason(Path::new("src"), true, true, &protection).as_deref(),
            Some("source directory")
        );
        assert_eq!(
            protected_reason(Path::new("src/main.rs"), false, true, &protection).as_deref(),
            Some("source file")
        );
        assert_eq!(
            protected_reason(Path::new("main.rs"), false, true, &protection).as_deref(),
            Some("source file")
        );
        assert_eq!(
            protected_reason(Path::new("Cargo.lock"), false, true, &protection).as_deref(),
            Some("lockfile")
        );
        assert_eq!(
            protected_reason(Path::new(".git"), true, true, &protection).as_deref(),
            Some("version-control metadata")
        );
        assert_eq!(
            protected_reason(Path::new("Cargo.toml"), false, true, &protection).as_deref(),
            Some("essential project configuration")
        );
        assert_eq!(
            protected_reason(Path::new("framework.toml"), false, true, &protection).as_deref(),
            Some("ecosystem detection marker")
        );
        assert!(protected_reason(Path::new("dist"), true, true, &protection).is_none());
        assert!(
            protected_reason(Path::new("dist/package.json"), false, false, &protection).is_none()
        );
        assert!(protected_reason(Path::new("target"), true, false, &protection).is_none());
    }

    #[test]
    fn rejects_unsafe_relative_paths() {
        assert!(ensure_safe_relative(Path::new("dist")).is_ok());
        for path in ["", ".", "../outside", "a/../b", "/abs/path"] {
            assert!(
                ensure_safe_relative(Path::new(path)).is_err(),
                "expected {path:?} to be rejected"
            );
        }
    }
}

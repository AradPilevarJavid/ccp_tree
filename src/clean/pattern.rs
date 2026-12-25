use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanPattern {
    display: String,
    segments: Vec<String>,
    directory_only: bool,
    recursive: bool,
    wildcard: bool,
}

impl CleanPattern {
    pub fn parse(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            bail!("cleanup pattern cannot be empty");
        }
        if trimmed.contains('\0') {
            bail!("cleanup pattern cannot contain NUL bytes");
        }
        let normalized = trimmed.replace('\\', "/");
        if normalized.starts_with('/') || is_windows_absolute(&normalized) {
            bail!("cleanup paths must be relative to the project root, not absolute: {raw:?}");
        }
        let directory_only = normalized.ends_with('/');
        let body = normalized.trim_end_matches('/');
        if body.is_empty() {
            bail!("cleanup pattern cannot refer to the project root: {raw:?}");
        }

        let mut parts = Vec::new();
        for segment in body.split('/') {
            if segment.is_empty() {
                bail!("cleanup pattern contains an empty path segment: {raw:?}");
            }
            if segment == ".." {
                bail!("cleanup paths must not traverse to parent directories ('..'): {raw:?}");
            }
            if segment == "." {
                continue;
            }
            if segment
                .chars()
                .any(|character| matches!(character, '?' | '[' | ']' | '{' | '}'))
            {
                bail!(
                    "cleanup pattern uses unsupported wildcard syntax (only '*' is allowed): {raw:?}"
                );
            }
            parts.push(segment.to_string());
        }
        if parts.is_empty() {
            bail!("cleanup pattern cannot refer to the project root: {raw:?}");
        }

        let mut recursive = false;
        if parts.first().map(String::as_str) == Some("**") {
            recursive = true;
            parts.remove(0);
            if parts.is_empty() {
                bail!(
                    "cleanup pattern '{}' is too broad; include a concrete name or extension",
                    raw
                );
            }
        }
        for segment in &parts {
            if segment == "**" {
                bail!("cleanup pattern uses '**' outside the leading '**/' prefix: {raw:?}");
            }
            if segment.contains("**") {
                bail!("cleanup pattern uses consecutive '*' wildcards: {raw:?}");
            }
            if segment == "*" {
                bail!(
                    "cleanup pattern segment '*' is too broad; include a name or extension: {raw:?}"
                );
            }
        }
        if !parts.iter().any(|segment| {
            segment
                .chars()
                .any(|character| character.is_ascii_alphanumeric())
        }) {
            bail!(
                "cleanup pattern '{}' is too broad; include a literal name or extension",
                raw
            );
        }

        let wildcard = parts.iter().any(|segment| segment.contains('*'));
        let mut display_parts = Vec::new();
        if recursive {
            display_parts.push("**".to_string());
        }
        display_parts.extend(parts.iter().cloned());
        let mut display = display_parts.join("/");
        if directory_only {
            display.push('/');
        }
        Ok(Self {
            display,
            segments: parts,
            directory_only,
            recursive,
            wildcard,
        })
    }

    pub fn parse_marker(raw: &str) -> Result<Self> {
        let pattern = Self::parse(raw)?;
        if pattern.recursive {
            bail!(
                "detection markers must be relative to the project root and cannot start with '**/': {raw:?}"
            );
        }
        Ok(pattern)
    }

    pub fn display(&self) -> &str {
        &self.display
    }

    pub fn is_directory_only(&self) -> bool {
        self.directory_only
    }

    pub fn is_recursive(&self) -> bool {
        self.recursive
    }

    pub fn has_wildcard(&self) -> bool {
        self.wildcard
    }

    pub fn depth(&self) -> usize {
        self.segments.len()
    }

    pub fn literal_path(&self) -> Option<PathBuf> {
        if self.wildcard {
            return None;
        }
        let mut path = PathBuf::new();
        for segment in &self.segments {
            path.push(segment);
        }
        Some(path)
    }

    pub fn matches(&self, relative: &Path, is_dir: bool) -> bool {
        if self.directory_only && !is_dir {
            return false;
        }
        let components: Vec<String> = relative
            .components()
            .filter_map(|component| match component {
                std::path::Component::Normal(value) => Some(value.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        self.matches_components(&components, is_dir)
    }

    pub fn matches_components(&self, components: &[String], is_dir: bool) -> bool {
        if self.directory_only && !is_dir {
            return false;
        }
        if self.segments.is_empty() || components.len() < self.segments.len() {
            return false;
        }
        if self.recursive {
            let length = self.segments.len();
            (0..=components.len() - length).any(|start| {
                self.segments
                    .iter()
                    .enumerate()
                    .all(|(offset, segment)| segment_matches(segment, &components[start + offset]))
            })
        } else {
            components.len() == self.segments.len()
                && self
                    .segments
                    .iter()
                    .enumerate()
                    .all(|(index, segment)| segment_matches(segment, &components[index]))
        }
    }

    pub fn matches_display_path(&self, relative: &str, is_dir: bool) -> bool {
        let components = relative
            .split('/')
            .filter(|component| !component.is_empty() && *component != ".")
            .map(str::to_owned)
            .collect::<Vec<_>>();
        self.matches_components(&components, is_dir)
    }
}

fn is_windows_absolute(normalized: &str) -> bool {
    let bytes = normalized.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn segment_matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let mut pattern_index = 0;
    let mut name_index = 0;
    let mut star_index: Option<usize> = None;
    let mut star_name_index = 0;

    while name_index < name.len() {
        if pattern_index < pattern.len() && pattern[pattern_index] == name[name_index] {
            pattern_index += 1;
            name_index += 1;
        } else if pattern_index < pattern.len() && pattern[pattern_index] == '*' {
            star_index = Some(pattern_index);
            pattern_index += 1;
            star_name_index = name_index;
        } else if let Some(star) = star_index {
            pattern_index = star + 1;
            star_name_index += 1;
            name_index = star_name_index;
        } else {
            return false;
        }
    }
    while pattern_index < pattern.len() && pattern[pattern_index] == '*' {
        pattern_index += 1;
    }
    pattern_index == pattern.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_and_globs_match_project_relative_paths() {
        let dir = CleanPattern::parse("dist/").unwrap();
        assert!(dir.matches(Path::new("dist"), true));
        assert!(!dir.matches(Path::new("dist"), false));
        assert!(!dir.matches(Path::new("packages/a/dist"), true));

        let recursive = CleanPattern::parse("**/*.pyc").unwrap();
        assert!(recursive.matches(Path::new("a.pyc"), false));
        assert!(recursive.matches(Path::new("pkg/a.pyc"), false));
        assert!(!recursive.matches(Path::new("pkg/a.py"), false));

        let glob = CleanPattern::parse("cmake-build-*/").unwrap();
        assert!(glob.matches(Path::new("cmake-build-debug"), true));
        assert!(!glob.matches(Path::new("cmake-build-debug/file"), true));
    }

    #[test]
    fn rejects_absolute_parent_and_broad_patterns() {
        for pattern in [
            "/dist/",
            "C:\\dist\\",
            "../outside/",
            "a/../b/",
            "*",
            "**/",
            "**/*",
            "*/",
            "dist/**",
            "foo/*",
            "*.???",
            "dist//build/",
        ] {
            assert!(
                CleanPattern::parse(pattern).is_err(),
                "expected {pattern:?} to be rejected"
            );
        }
    }

    #[test]
    fn normalizes_separators_and_allows_leading_dot_segments() {
        let pattern = CleanPattern::parse(".\\dist\\").unwrap();
        assert_eq!(pattern.display(), "dist/");
        assert!(pattern.matches(Path::new("dist"), true));

        let dot = CleanPattern::parse("./output/").unwrap();
        assert_eq!(dot.display(), "output/");
    }

    #[test]
    fn detection_markers_cannot_be_recursive() {
        assert!(CleanPattern::parse_marker("framework.toml").is_ok());
        assert!(CleanPattern::parse_marker("**/framework.toml").is_err());
    }
}

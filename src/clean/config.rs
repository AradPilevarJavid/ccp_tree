use crate::clean::pattern::CleanPattern;
use crate::clean::rules::{builtin_alias_list, builtin_canonical, builtin_display_names};
use anyhow::{bail, Result};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CleanConfig {
    #[serde(default)]
    pub languages: BTreeMap<String, CleanLanguageRule>,
    #[serde(default)]
    pub custom: BTreeMap<String, CleanCustomRule>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CleanLanguageRule {
    pub enabled: Option<bool>,
    pub additional_targets: Option<Vec<String>>,
    pub exclude: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CleanCustomRule {
    pub enabled: Option<bool>,
    pub detect: Option<Vec<String>>,
    pub targets: Option<Vec<String>>,
    pub exclude: Option<Vec<String>>,
}

impl CleanConfig {
    pub fn normalize_and_validate(&mut self) -> Result<()> {
        self.normalize_language_keys()?;
        self.validate()
    }

    pub fn normalize_language_keys(&mut self) -> Result<()> {
        let original = std::mem::take(&mut self.languages);
        let mut normalized = BTreeMap::new();
        let mut origins: BTreeMap<String, String> = BTreeMap::new();
        for (key, rule) in original {
            let canonical = builtin_canonical(&key).ok_or_else(|| {
                anyhow::anyhow!(
                    "unknown built-in ecosystem '{}' in [clean.languages]; supported ecosystems and aliases: {}",
                    key,
                    builtin_alias_list()
                )
            })?;
            if let Some(previous) = origins.get(canonical) {
                bail!(
                    "conflicting cleanup configuration: [clean.languages.{previous}] and [clean.languages.{key}] both refer to ecosystem '{canonical}'"
                );
            }
            origins.insert(canonical.to_string(), key);
            normalized.insert(canonical.to_string(), rule);
        }
        self.languages = normalized;
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        let mut seen_languages = BTreeSet::new();
        for (name, rule) in &self.languages {
            let canonical = builtin_canonical(name).ok_or_else(|| {
                anyhow::anyhow!(
                    "unknown built-in ecosystem '{}' in [clean.languages]; supported ecosystems and aliases: {}",
                    name,
                    builtin_alias_list()
                )
            })?;
            if !seen_languages.insert(canonical.to_string()) {
                bail!(
                    "conflicting cleanup configuration: multiple [clean.languages] entries refer to ecosystem '{canonical}'"
                );
            }
            if let Some(targets) = &rule.additional_targets {
                validate_pattern_list(
                    "additional_targets",
                    canonical,
                    targets,
                    PatternKind::Target,
                )?;
            }
            if let Some(excludes) = &rule.exclude {
                validate_pattern_list("exclude", canonical, excludes, PatternKind::Target)?;
            }
        }

        for (name, rule) in &self.custom {
            validate_custom_name(name)?;
            if let Some(targets) = &rule.targets {
                validate_pattern_list("targets", name, targets, PatternKind::Target)?;
            } else if rule.enabled != Some(false) {
                bail!("custom ecosystem '{name}' must define at least one entry in 'targets'");
            }
            if let Some(markers) = &rule.detect {
                validate_pattern_list("detect", name, markers, PatternKind::Marker)?;
            } else if rule.enabled != Some(false) {
                bail!("custom ecosystem '{name}' must define at least one entry in 'detect'");
            }
            if let Some(excludes) = &rule.exclude {
                validate_pattern_list("exclude", name, excludes, PatternKind::Target)?;
            }
            if rule.enabled != Some(false) {
                ensure_non_empty("targets", name, rule.targets.as_deref())?;
                ensure_non_empty("detect", name, rule.detect.as_deref())?;
            }
        }
        Ok(())
    }

    pub fn merge(&mut self, higher_priority: CleanConfig) {
        for (name, rule) in higher_priority.languages {
            self.languages
                .entry(name)
                .and_modify(|existing| existing.merge(rule.clone()))
                .or_insert(rule);
        }
        for (name, rule) in higher_priority.custom {
            self.custom
                .entry(name)
                .and_modify(|existing| existing.merge(rule.clone()))
                .or_insert(rule);
        }
    }
}

impl CleanLanguageRule {
    fn merge(&mut self, higher_priority: Self) {
        let Self {
            enabled,
            additional_targets,
            exclude,
        } = higher_priority;
        if enabled.is_some() {
            self.enabled = enabled;
        }
        if additional_targets.is_some() {
            self.additional_targets = additional_targets;
        }
        if exclude.is_some() {
            self.exclude = exclude;
        }
    }
}

impl CleanCustomRule {
    fn merge(&mut self, higher_priority: Self) {
        let Self {
            enabled,
            detect,
            targets,
            exclude,
        } = higher_priority;
        if enabled.is_some() {
            self.enabled = enabled;
        }
        if detect.is_some() {
            self.detect = detect;
        }
        if targets.is_some() {
            self.targets = targets;
        }
        if exclude.is_some() {
            self.exclude = exclude;
        }
    }
}

enum PatternKind {
    Target,
    Marker,
}

fn validate_pattern_list(
    field: &str,
    ecosystem: &str,
    patterns: &[String],
    kind: PatternKind,
) -> Result<()> {
    for value in patterns {
        let result = match kind {
            PatternKind::Target => CleanPattern::parse(value),
            PatternKind::Marker => CleanPattern::parse_marker(value),
        };
        result.map_err(|error| {
            anyhow::anyhow!(
                "invalid '{field}' entry {value:?} for ecosystem '{ecosystem}': {error}"
            )
        })?;
    }
    Ok(())
}

fn ensure_non_empty(field: &str, ecosystem: &str, values: Option<&[String]>) -> Result<()> {
    if values.is_none_or(|values| values.is_empty()) {
        bail!("custom ecosystem '{ecosystem}' must define at least one entry in '{field}'");
    }
    Ok(())
}

fn validate_custom_name(name: &str) -> Result<()> {
    if name.is_empty() {
        bail!("custom ecosystem names cannot be empty");
    }
    if !name
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '-')
    {
        bail!("custom ecosystem name '{name}' must contain only ASCII letters, digits, '_' or '-'");
    }
    if builtin_canonical(name).is_some() {
        bail!(
            "custom ecosystem '{name}' conflicts with the built-in {} ecosystem; use [clean.languages] to extend it",
            builtin_display_names()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<CleanConfig> {
        let mut config: CleanConfig = toml::from_str(text)?;
        config.normalize_and_validate()?;
        Ok(config)
    }

    #[test]
    fn parses_typed_cleanup_configuration() {
        let config = parse(
            r#"
            [languages.js]
            enabled = true
            additional_targets = [".turbo/", "coverage/"]
            exclude = ["dist/important/"]

            [custom.godot]
            detect = ["project.godot"]
            targets = [".godot/"]

            [custom.my_framework]
            detect = ["framework.toml"]
            targets = [".generated/", "output/"]
            exclude = ["output/keep/"]
            enabled = false
            "#,
        )
        .unwrap();

        assert_eq!(
            config.languages["js"].additional_targets.as_deref(),
            Some([".turbo/".to_string(), "coverage/".to_string()].as_slice())
        );
        assert_eq!(config.custom["godot"].targets.as_deref().unwrap().len(), 1);
        assert_eq!(config.custom["my_framework"].enabled, Some(false));
    }

    #[test]
    fn normalizes_builtin_aliases_and_rejects_alias_conflicts() {
        let config = parse("[languages.javascript]\nadditional_targets = [\".turbo/\"]\n")
            .expect("alias should normalize");
        assert!(config.languages.contains_key("js"));

        let error = parse(
            "[languages.js]\nadditional_targets = [\"a/\"]\n[languages.javascript]\nadditional_targets = [\"b/\"]\n",
        )
        .expect_err("alias conflict should be rejected");
        assert!(error
            .to_string()
            .contains("conflicting cleanup configuration"));
    }

    #[test]
    fn rejects_unknown_and_malformed_entries_with_context() {
        for (text, needle) in [
            (
                "[languages.cobol]\nexclude = [\"x/\"]\n",
                "unknown built-in ecosystem",
            ),
            (
                "[languages.js]\nadditional_targets = [\"../outside/\"]\n",
                "parent directories",
            ),
            (
                "[languages.js]\nadditional_targets = [\"/tmp/x\"]\n",
                "absolute",
            ),
            (
                "[languages.js]\nadditional_targets = [\"*\"]\n",
                "too broad",
            ),
            ("[custom.godot]\ndetect = [\"project.godot\"]\n", "targets"),
            ("[custom.godot]\ntargets = [\".godot/\"]\n", "detect"),
            (
                "[custom.rust]\ndetect = [\"x\"]\ntargets = [\"y/\"]\n",
                "conflicts with",
            ),
            (
                "[custom.\"bad/name\"]\ndetect = [\"x\"]\ntargets = [\"y/\"]\n",
                "ASCII",
            ),
            (
                "[custom.godot]\ndetect = [\"**/x\"]\ntargets = [\"y/\"]\n",
                "detection markers",
            ),
            ("[languages.js]\nunknown = true\n", "unknown field"),
        ] {
            let error = parse(text).expect_err("config should be rejected");
            assert!(
                error.to_string().contains(needle),
                "expected {needle:?} in error for {text:?}, got {error:#}"
            );
        }
    }

    #[test]
    fn merge_overrides_per_field_and_replaces_arrays() {
        let mut lower: CleanConfig = toml::from_str(
            r#"
            [languages.js]
            additional_targets = ["local/"]
            exclude = ["local-keep/"]
            enabled = true

            [custom.godot]
            detect = ["local.godot"]
            targets = ["local-godot/"]
            "#,
        )
        .unwrap();
        let higher: CleanConfig = toml::from_str(
            r#"
            [languages.js]
            additional_targets = ["global/"]

            [custom.godot]
            exclude = ["global-keep/"]
            "#,
        )
        .unwrap();
        lower.merge(higher);

        assert_eq!(
            lower.languages["js"].additional_targets,
            Some(vec!["global/".to_string()])
        );
        assert_eq!(
            lower.languages["js"].exclude,
            Some(vec!["local-keep/".to_string()])
        );
        assert_eq!(lower.languages["js"].enabled, Some(true));
        assert_eq!(
            lower.custom["godot"].detect,
            Some(vec!["local.godot".to_string()])
        );
        assert_eq!(
            lower.custom["godot"].targets,
            Some(vec!["local-godot/".to_string()])
        );
        assert_eq!(
            lower.custom["godot"].exclude,
            Some(vec!["global-keep/".to_string()])
        );
    }

    #[test]
    fn default_configuration_is_backward_compatible() {
        let config = parse("").unwrap();
        assert!(config.languages.is_empty());
        assert!(config.custom.is_empty());
    }
}

use crate::clean::config::CleanConfig;
use crate::clean::pattern::CleanPattern;
use anyhow::{bail, Result};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy)]
pub struct BuiltinEcosystem {
    pub canonical: &'static str,
    pub aliases: &'static [&'static str],
    pub display: &'static str,
    pub detect: &'static [&'static str],
    pub targets: &'static [&'static str],
    pub dependency_targets: &'static [&'static str],
}

pub const BUILTIN_ECOSYSTEMS: &[BuiltinEcosystem] = &[
    BuiltinEcosystem {
        canonical: "js",
        aliases: &["js", "javascript", "typescript", "ts", "node", "nodejs"],
        display: "JavaScript / TypeScript",
        detect: &[
            "package.json",
            "tsconfig.json",
            "jsconfig.json",
            "deno.json",
            "deno.jsonc",
            "package-lock.json",
            "yarn.lock",
            "pnpm-lock.yaml",
            "bun.lockb",
            "vite.config.*",
            "next.config.*",
            "nuxt.config.*",
            "svelte.config.*",
            "webpack.config.*",
            "rollup.config.*",
        ],
        targets: &["dist/", "build/", ".next/", ".vite/"],
        dependency_targets: &["node_modules/"],
    },
    BuiltinEcosystem {
        canonical: "rust",
        aliases: &["rust", "rs", "cargo"],
        display: "Rust",
        detect: &["Cargo.toml"],
        targets: &["target/"],
        dependency_targets: &[],
    },
    BuiltinEcosystem {
        canonical: "python",
        aliases: &["python", "py", "python3"],
        display: "Python",
        detect: &[
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "requirements.txt",
            "Pipfile",
            "poetry.lock",
            "uv.lock",
            "tox.ini",
            "manage.py",
        ],
        targets: &[
            "**/__pycache__/",
            "**/.pytest_cache/",
            "**/.mypy_cache/",
            "**/.ruff_cache/",
            "**/*.pyc",
            "build/",
            "dist/",
            "**/*.egg-info/",
        ],
        dependency_targets: &[".venv/", "venv/", ".tox/"],
    },
    BuiltinEcosystem {
        canonical: "java",
        aliases: &["java", "jvm", "maven", "gradle"],
        display: "Java",
        detect: &[
            "pom.xml",
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ],
        targets: &["target/", "build/"],
        dependency_targets: &[".gradle/"],
    },
    BuiltinEcosystem {
        canonical: "c",
        aliases: &["c", "cpp", "cxx", "c++", "cc", "c-cpp"],
        display: "C/C++",
        detect: &[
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
        ],
        targets: &[
            "build/",
            "cmake-build-*/",
            "CMakeFiles/",
            "*.o",
            "*.obj",
            "*.a",
            "*.so",
            "*.dylib",
            "*.exe",
        ],
        dependency_targets: &[],
    },
    BuiltinEcosystem {
        canonical: "dotnet",
        aliases: &["dotnet", "cs", "csharp", "c_sharp", "c#"],
        display: ".NET / C#",
        detect: &[
            "*.csproj",
            "*.fsproj",
            "*.vbproj",
            "*.sln",
            "global.json",
            "Directory.Build.props",
            "Directory.Build.targets",
        ],
        targets: &["bin/", "obj/"],
        dependency_targets: &[],
    },
];

pub fn builtin_canonical(name: &str) -> Option<&'static str> {
    let normalized = name.trim().to_ascii_lowercase();
    BUILTIN_ECOSYSTEMS
        .iter()
        .find(|ecosystem| {
            ecosystem.canonical == normalized
                || ecosystem
                    .aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(&normalized))
        })
        .map(|ecosystem| ecosystem.canonical)
}

pub fn builtin_by_canonical(canonical: &str) -> Option<&'static BuiltinEcosystem> {
    BUILTIN_ECOSYSTEMS
        .iter()
        .find(|ecosystem| ecosystem.canonical == canonical)
}

pub fn builtin_alias_list() -> String {
    BUILTIN_ECOSYSTEMS
        .iter()
        .map(|ecosystem| format!("{} ({})", ecosystem.canonical, ecosystem.aliases.join(", ")))
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn builtin_display_names() -> String {
    BUILTIN_ECOSYSTEMS
        .iter()
        .map(|ecosystem| ecosystem.canonical)
        .collect::<Vec<_>>()
        .join(", ")
}

#[derive(Debug, Clone)]
pub struct ResolvedEcosystem {
    pub name: String,
    pub display: String,
    pub builtin: bool,
    pub enabled: bool,
    pub detect: Vec<CleanPattern>,
    pub targets: Vec<CleanPattern>,
    pub dependency_targets: Vec<CleanPattern>,
    pub exclude: Vec<CleanPattern>,
}

#[derive(Debug, Clone)]
pub struct ResolvedRules {
    pub ecosystems: Vec<ResolvedEcosystem>,
}

impl ResolvedRules {
    pub fn resolve(config: &CleanConfig) -> Result<Self> {
        let language_rules = canonical_language_rules(config)?;
        let mut ecosystems = Vec::new();

        for builtin in BUILTIN_ECOSYSTEMS {
            let rule = language_rules.get(builtin.canonical);
            let enabled = rule.and_then(|rule| rule.enabled).unwrap_or(true);
            let detect = parse_list(
                "detect",
                builtin.canonical,
                builtin.detect.iter().copied(),
                true,
            )?;
            let mut targets = parse_list(
                "targets",
                builtin.canonical,
                builtin.targets.iter().copied(),
                false,
            )?;
            if let Some(additional) = rule.and_then(|rule| rule.additional_targets.as_deref()) {
                targets.extend(parse_owned(
                    "additional_targets",
                    builtin.canonical,
                    additional,
                    false,
                )?);
            }
            let dependency_targets = parse_list(
                "dependency targets",
                builtin.canonical,
                builtin.dependency_targets.iter().copied(),
                false,
            )?;
            let exclude = match rule.and_then(|rule| rule.exclude.as_deref()) {
                Some(values) => parse_owned("exclude", builtin.canonical, values, false)?,
                None => Vec::new(),
            };
            ecosystems.push(ResolvedEcosystem {
                name: builtin.canonical.to_string(),
                display: builtin.display.to_string(),
                builtin: true,
                enabled,
                detect,
                targets: dedupe_patterns(targets),
                dependency_targets,
                exclude,
            });
        }

        for (name, rule) in &config.custom {
            let enabled = rule.enabled.unwrap_or(true);
            let detect = rule
                .detect
                .as_deref()
                .map(|values| parse_owned("detect", name, values, true))
                .transpose()?
                .unwrap_or_default();
            let targets = rule
                .targets
                .as_deref()
                .map(|values| parse_owned("targets", name, values, false))
                .transpose()?
                .unwrap_or_default();
            let exclude = rule
                .exclude
                .as_deref()
                .map(|values| parse_owned("exclude", name, values, false))
                .transpose()?
                .unwrap_or_default();
            ecosystems.push(ResolvedEcosystem {
                name: name.clone(),
                display: name.clone(),
                builtin: false,
                enabled,
                detect,
                targets: dedupe_patterns(targets),
                dependency_targets: Vec::new(),
                exclude,
            });
        }

        Ok(Self { ecosystems })
    }

    pub fn find(&self, input: &str) -> Option<&ResolvedEcosystem> {
        if let Some(canonical) = builtin_canonical(input) {
            return self
                .ecosystems
                .iter()
                .find(|ecosystem| ecosystem.builtin && ecosystem.name == canonical);
        }
        self.ecosystems
            .iter()
            .find(|ecosystem| !ecosystem.builtin && ecosystem.name == input)
            .or_else(|| {
                self.ecosystems.iter().find(|ecosystem| {
                    !ecosystem.builtin && ecosystem.name.eq_ignore_ascii_case(input)
                })
            })
    }

    pub fn resolve_requested(&self, inputs: &[String]) -> Result<Vec<&ResolvedEcosystem>> {
        let mut selected = Vec::new();
        let mut seen = BTreeSet::new();
        for input in inputs {
            let ecosystem = self.find(input).ok_or_else(|| {
                anyhow::anyhow!(
                    "unknown ecosystem '{}'; available: {}",
                    input,
                    self.available_names()
                )
            })?;
            if !ecosystem.enabled {
                bail!(
                    "ecosystem '{}' is disabled by cleanup configuration (enabled = false)",
                    ecosystem.name
                );
            }
            if seen.insert(ecosystem.name.clone()) {
                selected.push(ecosystem);
            }
        }
        Ok(selected)
    }

    pub fn available_names(&self) -> String {
        self.ecosystems
            .iter()
            .map(|ecosystem| {
                if ecosystem.enabled {
                    format!("{} ({})", ecosystem.name, ecosystem.display)
                } else {
                    format!("{} ({}, disabled)", ecosystem.name, ecosystem.display)
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn canonical_language_rules(
    config: &CleanConfig,
) -> Result<BTreeMap<String, crate::clean::config::CleanLanguageRule>> {
    let mut result = BTreeMap::new();
    for (key, rule) in &config.languages {
        let canonical = builtin_canonical(key).ok_or_else(|| {
            anyhow::anyhow!(
                "unknown built-in ecosystem '{}' in [clean.languages]; supported ecosystems and aliases: {}",
                key,
                builtin_alias_list()
            )
        })?;
        if result.insert(canonical.to_string(), rule.clone()).is_some() {
            bail!(
                "conflicting cleanup configuration: multiple [clean.languages] entries refer to ecosystem '{canonical}'"
            );
        }
    }
    for name in config.custom.keys() {
        if builtin_canonical(name).is_some() {
            bail!("custom ecosystem '{name}' conflicts with a built-in ecosystem name or alias");
        }
    }
    Ok(result)
}

fn parse_list(
    field: &str,
    ecosystem: &str,
    values: impl Iterator<Item = &'static str>,
    marker: bool,
) -> Result<Vec<CleanPattern>> {
    values
        .map(|value| {
            if marker {
                CleanPattern::parse_marker(value)
            } else {
                CleanPattern::parse(value)
            }
            .map_err(|error| {
                anyhow::anyhow!(
                    "invalid {field} entry {value:?} for ecosystem '{ecosystem}': {error}"
                )
            })
        })
        .collect()
}

fn parse_owned(
    field: &str,
    ecosystem: &str,
    values: &[String],
    marker: bool,
) -> Result<Vec<CleanPattern>> {
    values
        .iter()
        .map(|value| {
            if marker {
                CleanPattern::parse_marker(value)
            } else {
                CleanPattern::parse(value)
            }
            .map_err(|error| {
                anyhow::anyhow!(
                    "invalid {field} entry {value:?} for ecosystem '{ecosystem}': {error}"
                )
            })
        })
        .collect()
}

fn dedupe_patterns(patterns: Vec<CleanPattern>) -> Vec<CleanPattern> {
    let mut seen = BTreeSet::new();
    patterns
        .into_iter()
        .filter(|pattern| seen.insert(pattern.display().to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_ecosystem_has_targets_detection_and_aliases() {
        for ecosystem in BUILTIN_ECOSYSTEMS {
            assert!(!ecosystem.targets.is_empty(), "{}", ecosystem.canonical);
            assert!(!ecosystem.detect.is_empty(), "{}", ecosystem.canonical);
            assert!(builtin_canonical(ecosystem.canonical) == Some(ecosystem.canonical));
            for alias in ecosystem.aliases {
                assert_eq!(builtin_canonical(alias), Some(ecosystem.canonical));
            }
        }
        for alias in [
            "javascript",
            "typescript",
            "ts",
            "node",
            "rs",
            "cargo",
            "py",
            "python3",
            "jvm",
            "cpp",
            "cxx",
            "c++",
            "cs",
            "csharp",
        ] {
            assert!(builtin_canonical(alias).is_some(), "{alias}");
        }
    }

    #[test]
    fn resolves_extensions_custom_rules_and_disabled_ecosystems() {
        let config: CleanConfig = toml::from_str(
            r#"
            [languages.js]
            additional_targets = [".turbo/"]
            exclude = ["dist/important/"]

            [languages.python]
            enabled = false

            [custom.godot]
            detect = ["project.godot"]
            targets = [".godot/"]
            exclude = [".godot/keep/"]
            "#,
        )
        .unwrap();
        let rules = ResolvedRules::resolve(&config).unwrap();
        let js = rules.find("javascript").unwrap();
        assert!(js.enabled);
        assert!(js
            .targets
            .iter()
            .any(|pattern| pattern.display() == ".turbo/"));
        assert!(js
            .exclude
            .iter()
            .any(|pattern| pattern.display() == "dist/important/"));
        let python = rules.find("py").unwrap();
        assert!(!python.enabled);
        assert!(rules
            .resolve_requested(&["python".to_string()])
            .unwrap_err()
            .to_string()
            .contains("disabled"));
        let godot = rules.find("godot").unwrap();
        assert_eq!(godot.targets[0].display(), ".godot/");
    }

    #[test]
    fn requested_aliases_deduplicate_and_report_unknown_names() {
        let rules = ResolvedRules::resolve(&CleanConfig::default()).unwrap();
        let selected = rules
            .resolve_requested(&["js".to_string(), "typescript".to_string()])
            .unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].name, "js");
        let error = rules
            .resolve_requested(&["missing".to_string()])
            .unwrap_err();
        assert!(error.to_string().contains("unknown ecosystem 'missing'"));
    }
}

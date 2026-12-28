use crate::clean::CleanConfig;
use crate::cli::{Cli, Command, LlmOptions, LocalModelArgs};
use crate::tree::normalize_file_type;
use anyhow::{Context, Result};
use clap::parser::ValueSource;
use clap::ArgMatches;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

pub const CONFIG_FILE_NAME: &str = ".ccprc";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub templates_dir: Option<PathBuf>,
    pub index_dir: Option<PathBuf>,
    #[serde(default)]
    pub clean: CleanConfig,
    #[serde(default)]
    pub llm: LlmOptions,
    #[serde(default)]
    pub search: LocalModelArgs,
    pub clipboard: Option<bool>,
    pub include_hidden: Option<bool>,
    pub no_ignore: Option<bool>,
    pub all: Option<bool>,
    pub file_type: Option<String>,
    pub exclude: Option<Vec<String>>,
    pub max_size: Option<u64>,
    pub max_chars: Option<u64>,
    pub head: Option<usize>,
    pub tail: Option<usize>,
    pub from_end: Option<bool>,
    pub tokens: Option<bool>,
    pub no_content: Option<bool>,
    pub structure: Option<bool>,
    pub reverse: Option<bool>,
    pub raw: Option<bool>,
    pub xml: Option<bool>,
    pub json: Option<bool>,
    pub dry_run: Option<bool>,
    pub verbose: Option<bool>,
    pub quiet: Option<bool>,
    pub security_scan: Option<bool>,
    pub force: Option<bool>,
}

pub fn load_default_config() -> Result<Config> {
    load_config_for_directory(
        &std::env::current_dir().context("Failed to determine current directory")?,
    )
}

pub fn load_config_for_directory(directory: &Path) -> Result<Config> {
    let global = global_config_path();
    let local = directory.join(CONFIG_FILE_NAME);
    load_config_files(global.as_deref(), Some(&local))
}

pub fn load_config_files(global: Option<&Path>, local: Option<&Path>) -> Result<Config> {
    let mut config = Config::default();

    if let Some(path) = local.filter(|path| path.is_file()) {
        let same_file = global.is_some_and(|global| paths_refer_to_same_file(global, path));
        if !same_file {
            let mut project = read_config(path)?;
            project.llm.keyring_id = None;
            project.search = LocalModelArgs::default();
            config.merge(project);
        }
    }
    if let Some(path) = global.filter(|path| path.is_file()) {
        config.merge(read_config(path)?);
    }

    config.validate()?;
    Ok(config)
}

fn apply_model_config(model: &mut LocalModelArgs, saved: &LocalModelArgs) {
    if model.model_dir.is_none() {
        model.model_dir = saved.model_dir.clone();
    }
    if model.runtime.is_none() {
        model.runtime = saved.runtime.clone();
    }
}

pub fn apply_config(cli: &mut Cli, matches: &ArgMatches, config: &Config) -> Result<()> {
    #[cfg(not(feature = "clipboard"))]
    if config.clipboard == Some(true) && matches!(cli.command, None | Some(Command::Reverse(_))) {
        anyhow::bail!(
            "Config enables 'clipboard', but this ccp build does not include clipboard support"
        );
    }

    match &mut cli.command {
        None => apply_copy_config(cli, matches, config),
        Some(Command::Index(command)) => {
            apply_model_config(&mut command.model, &config.search);
            let matches = matches
                .subcommand_matches("index")
                .expect("index matches should exist");
            set_optional_if_not_cli(
                matches,
                "index_dir",
                &mut command.index_dir,
                config.index_dir.clone(),
            );
            set_if_not_cli(
                matches,
                "include_hidden",
                &mut command.include_hidden,
                config.include_hidden,
            );
            set_if_not_cli(
                matches,
                "exclude",
                &mut command.exclude,
                config.exclude.clone(),
            );
            set_if_not_cli(matches, "max_size", &mut command.max_size, config.max_size);
            set_if_not_cli(matches, "quiet", &mut command.quiet, config.quiet);
            Ok(())
        }
        Some(Command::Search(command)) => {
            apply_model_config(&mut command.model, &config.search);
            let matches = matches
                .subcommand_matches("search")
                .expect("search matches should exist");
            set_optional_if_not_cli(
                matches,
                "index_dir",
                &mut command.index_dir,
                config.index_dir.clone(),
            );
            Ok(())
        }
        Some(Command::Explain(command)) => {
            apply_model_config(&mut command.model, &config.search);
            if command.index_dir.is_none() {
                command.index_dir = config.index_dir.clone();
            }
            command.llm = config
                .llm
                .clone()
                .with_overrides(std::mem::take(&mut command.llm));
            command.llm.validate()
        }
        Some(Command::Reverse(command)) => {
            let matches = matches
                .subcommand_matches("reverse")
                .expect("reverse matches should exist");
            set_if_not_cli(
                matches,
                "include_hidden",
                &mut command.include_hidden,
                config.include_hidden,
            );
            set_if_not_cli(
                matches,
                "no_ignore",
                &mut command.no_ignore,
                config.no_ignore,
            );
            set_if_not_cli(matches, "all", &mut command.all, config.all);
            set_optional_if_not_cli(
                matches,
                "file_type",
                &mut command.file_type,
                config.file_type.clone(),
            );
            if let Some(file_type) = &command.file_type {
                normalize_file_type(file_type)?;
            }
            set_if_not_cli(
                matches,
                "exclude",
                &mut command.exclude,
                config.exclude.clone(),
            );
            set_if_not_cli(matches, "max_size", &mut command.max_size, config.max_size);
            set_optional_if_not_cli(
                matches,
                "max_chars",
                &mut command.max_chars,
                config.max_chars,
            );
            let line_limit_on_cli =
                is_command_line(matches, "head") || is_command_line(matches, "tail");
            if !line_limit_on_cli {
                if let Some(head) = config.head {
                    command.head = Some(head);
                }
                if let Some(tail) = config.tail {
                    command.tail = Some(tail);
                }
            }
            set_if_not_cli(matches, "from_end", &mut command.from_end, config.from_end);
            set_if_not_cli(
                matches,
                "no_content",
                &mut command.no_content,
                config.no_content,
            );
            set_if_not_cli(matches, "dry_run", &mut command.dry_run, config.dry_run);
            set_if_not_cli(matches, "verbose", &mut command.verbose, config.verbose);
            set_if_not_cli(matches, "quiet", &mut command.quiet, config.quiet);
            set_if_not_cli(
                matches,
                "security_scan",
                &mut command.security_scan,
                config.security_scan,
            );
            #[cfg(feature = "clipboard")]
            apply_clipboard_config(
                matches,
                &mut command.clipboard,
                command.no_clipboard,
                config.clipboard,
            );

            validate_content_options(
                command.head,
                command.tail,
                command.from_end,
                command.max_chars,
            )?;
            Ok(())
        }
        Some(Command::Generate(command)) | Some(Command::Create(command)) => {
            let name = if matches.subcommand_matches("generate").is_some() {
                "generate"
            } else {
                "create"
            };
            let matches = matches
                .subcommand_matches(name)
                .expect("generate/create matches should exist");
            set_if_not_cli(
                matches,
                "templates_dir",
                &mut command.templates_dir,
                config.templates_dir.clone(),
            );
            set_if_not_cli(matches, "force", &mut command.force, config.force);
            set_if_not_cli(matches, "dry_run", &mut command.dry_run, config.dry_run);
            set_if_not_cli(matches, "verbose", &mut command.verbose, config.verbose);
            set_if_not_cli(matches, "quiet", &mut command.quiet, config.quiet);
            Ok(())
        }
        Some(Command::Templates(command)) => {
            let matches = matches
                .subcommand_matches("templates")
                .expect("templates matches should exist");
            set_if_not_cli(
                matches,
                "templates_dir",
                &mut command.templates_dir,
                config.templates_dir.clone(),
            );
            Ok(())
        }
        Some(Command::Clean(command)) => {
            let matches = matches
                .subcommand_matches("clean")
                .expect("clean matches should exist");
            set_if_not_cli(matches, "dry_run", &mut command.dry_run, config.dry_run);
            Ok(())
        }
        Some(Command::Launcher(_)) => Ok(()),
        Some(Command::Setup(_) | Command::Doctor(_) | Command::Mcp(_) | Command::Edit(_)) => Ok(()),
        Some(Command::Update) => Ok(()),
    }
}

fn apply_copy_config(cli: &mut Cli, matches: &ArgMatches, config: &Config) -> Result<()> {
    set_if_not_cli(
        matches,
        "include_hidden",
        &mut cli.include_hidden,
        config.include_hidden,
    );
    set_if_not_cli(matches, "no_ignore", &mut cli.no_ignore, config.no_ignore);
    set_if_not_cli(matches, "all", &mut cli.all, config.all);
    set_optional_if_not_cli(
        matches,
        "file_type",
        &mut cli.file_type,
        config.file_type.clone(),
    );
    if let Some(file_type) = &cli.file_type {
        normalize_file_type(file_type)?;
    }
    set_if_not_cli(matches, "exclude", &mut cli.exclude, config.exclude.clone());
    set_if_not_cli(matches, "max_size", &mut cli.max_size, config.max_size);
    set_optional_if_not_cli(matches, "max_chars", &mut cli.max_chars, config.max_chars);
    let line_limit_on_cli = is_command_line(matches, "head") || is_command_line(matches, "tail");
    if !line_limit_on_cli {
        if let Some(head) = config.head {
            cli.head = Some(head);
        }
        if let Some(tail) = config.tail {
            cli.tail = Some(tail);
        }
    }
    set_if_not_cli(matches, "from_end", &mut cli.from_end, config.from_end);
    set_if_not_cli(
        matches,
        "no_content",
        &mut cli.no_content,
        config.no_content,
    );
    let output_mode_on_cli = ["structure", "reverse", "raw", "xml", "json"]
        .iter()
        .any(|id| is_command_line(matches, id));
    if !output_mode_on_cli {
        if let Some(structure) = config.structure {
            cli.structure = structure;
        }
        if let Some(reverse) = config.reverse {
            cli.reverse = reverse;
        }
        if let Some(raw) = config.raw {
            cli.raw = raw;
        }
        if let Some(xml) = config.xml {
            cli.xml = xml;
        }
        if let Some(json) = config.json {
            cli.json = json;
        }
    }
    set_if_not_cli(matches, "dry_run", &mut cli.dry_run, config.dry_run);
    set_if_not_cli(matches, "verbose", &mut cli.verbose, config.verbose);
    set_if_not_cli(matches, "quiet", &mut cli.quiet, config.quiet);
    set_if_not_cli(
        matches,
        "security_scan",
        &mut cli.security_scan,
        config.security_scan,
    );
    #[cfg(feature = "clipboard")]
    apply_clipboard_config(
        matches,
        &mut cli.clipboard,
        cli.no_clipboard,
        config.clipboard,
    );

    validate_content_options(cli.head, cli.tail, cli.from_end, cli.max_chars)?;
    if cli.raw && cli.structure {
        anyhow::bail!("Config enables both 'raw' and 'structure'; choose only one output mode");
    }
    if cli.xml && (cli.raw || cli.reverse || cli.structure || cli.json) {
        anyhow::bail!("Config enables 'xml' alongside another output mode; choose only one");
    }
    if cli.json && (cli.raw || cli.reverse || cli.structure) {
        anyhow::bail!("Config enables 'json' alongside another output mode; choose only one");
    }
    Ok(())
}

#[cfg(feature = "clipboard")]
fn apply_clipboard_config(
    matches: &ArgMatches,
    clipboard: &mut bool,
    no_clipboard: bool,
    configured: Option<bool>,
) {
    if matches.value_source("no_clipboard") == Some(ValueSource::CommandLine) && no_clipboard {
        *clipboard = false;
    } else {
        set_if_not_cli(matches, "clipboard", clipboard, configured);
    }
}

fn set_if_not_cli<T: Clone>(matches: &ArgMatches, id: &str, target: &mut T, configured: Option<T>) {
    if matches.value_source(id) != Some(ValueSource::CommandLine) {
        if let Some(value) = configured {
            *target = value;
        }
    }
}

fn set_optional_if_not_cli<T>(
    matches: &ArgMatches,
    id: &str,
    target: &mut Option<T>,
    configured: Option<T>,
) {
    if !is_command_line(matches, id) {
        if let Some(value) = configured {
            *target = Some(value);
        }
    }
}

fn is_command_line(matches: &ArgMatches, id: &str) -> bool {
    matches.value_source(id) == Some(ValueSource::CommandLine)
}

fn validate_content_options(
    head: Option<usize>,
    tail: Option<usize>,
    from_end: bool,
    max_chars: Option<u64>,
) -> Result<()> {
    if head.is_some() && tail.is_some() {
        anyhow::bail!("Config enables both 'head' and 'tail'; choose only one");
    }
    if from_end && max_chars.is_none() {
        anyhow::bail!("Config enables 'from_end' without setting 'max_chars'");
    }
    Ok(())
}

fn read_config(path: &Path) -> Result<Config> {
    let contents = fs::read_to_string(path)
        .with_context(|| format!("Failed to read config {}", path.display()))?;
    let mut config: Config = toml::from_str(&contents).map_err(|error| {
        let line = error.span().map_or(1, |span| {
            contents.as_bytes()[..span.start.min(contents.len())]
                .iter()
                .filter(|&&byte| byte == b'\n')
                .count()
                + 1
        });
        anyhow::anyhow!(
            "Failed to parse config {} at line {line}; check setting names and value types",
            path.display()
        )
    })?;
    for directory in [
        &mut config.templates_dir,
        &mut config.index_dir,
        &mut config.search.model_dir,
        &mut config.search.runtime,
    ] {
        if let Some(relative) = directory.as_ref().filter(|path| path.is_relative()) {
            *directory = Some(
                path.parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(relative),
            );
        }
    }
    config
        .clean
        .normalize_and_validate()
        .with_context(|| format!("Invalid cleanup configuration in {}", path.display()))?;
    Ok(config)
}

pub fn global_config_path() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .map(|home| home.join(CONFIG_FILE_NAME))
}

fn paths_refer_to_same_file(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

impl Config {
    fn merge(&mut self, higher_priority: Config) {
        self.llm = std::mem::take(&mut self.llm).with_overrides(higher_priority.llm);
        apply_model_config(&mut self.search, &higher_priority.search);
        self.clean.merge(higher_priority.clean);
        if higher_priority.head.is_some() || higher_priority.tail.is_some() {
            self.head = None;
            self.tail = None;
        }
        if higher_priority.structure.is_some()
            || higher_priority.reverse.is_some()
            || higher_priority.raw.is_some()
            || higher_priority.xml.is_some()
            || higher_priority.json.is_some()
        {
            self.structure = None;
            self.reverse = None;
            self.raw = None;
            self.xml = None;
            self.json = None;
        }

        macro_rules! merge_fields {
            ($($field:ident),+ $(,)?) => {
                $(if higher_priority.$field.is_some() {
                    self.$field = higher_priority.$field;
                })+
            };
        }
        merge_fields!(
            templates_dir,
            index_dir,
            clipboard,
            include_hidden,
            no_ignore,
            all,
            file_type,
            exclude,
            max_size,
            max_chars,
            head,
            tail,
            from_end,
            no_content,
            structure,
            reverse,
            raw,
            xml,
            json,
            dry_run,
            verbose,
            quiet,
            security_scan,
            force,
        );
    }

    pub fn validate(&self) -> Result<()> {
        self.clean.validate()?;
        validate_content_options(
            self.head,
            self.tail,
            self.from_end.unwrap_or(false),
            self.max_chars,
        )
    }
}

impl LlmOptions {
    fn with_overrides(mut self, higher: Self) -> Self {
        if higher.provider.is_some() && higher.provider != self.provider && self.provider.is_some()
        {
            self.model = None;
            self.endpoint = None;
            self.api_key_env = None;
            self.keyring_id = None;
        }
        Self {
            provider: higher.provider.or(self.provider),
            model: higher.model.or(self.model),
            endpoint: higher.endpoint.or(self.endpoint),
            keyring_id: if higher.api_key_env.is_some() {
                None
            } else {
                higher.keyring_id.or(self.keyring_id)
            },
            api_key_env: higher.api_key_env.or(self.api_key_env),
            timeout_secs: higher.timeout_secs.or(self.timeout_secs),
            limit: higher.limit.or(self.limit),
            context_tokens: higher.context_tokens.or(self.context_tokens),
        }
    }

    pub fn validate(&self) -> Result<()> {
        use crate::explain::{MAX_CHUNKS, MAX_CONTEXT_TOKENS};
        anyhow::ensure!(
            self.timeout_secs
                .is_none_or(|value| (1..=600).contains(&value)),
            "LLM timeout must be between 1 and 600 seconds"
        );
        anyhow::ensure!(
            self.limit
                .is_none_or(|value| (1..=MAX_CHUNKS).contains(&value)),
            "Explanation limit must be between 1 and {MAX_CHUNKS}"
        );
        anyhow::ensure!(
            self.context_tokens
                .is_none_or(|value| (1..=MAX_CONTEXT_TOKENS).contains(&value)),
            "Context budget must be between 1 and {MAX_CONTEXT_TOKENS} tokens"
        );
        if let Some(name) = &self.api_key_env {
            validate_api_key_env(name)?;
        }
        Ok(())
    }
}

pub fn validate_api_key_env(name: &str) -> Result<()> {
    anyhow::ensure!(
        name.bytes()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == b'_')
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'),
        "LLM credential configuration must name an environment variable"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::{CommandFactory, FromArgMatches};

    fn parse(args: &[&str]) -> (Cli, ArgMatches) {
        let matches = Cli::command()
            .try_get_matches_from(args)
            .expect("arguments should parse");
        let cli = Cli::from_arg_matches(&matches).expect("CLI should be constructed");
        (cli, matches)
    }

    #[test]
    fn search_paths_are_global_only_and_explicit_flags_win_for_all_commands() {
        let temp = tempfile::tempdir().unwrap();
        let user = temp.path().join("user.ccprc");
        let project = temp.path().join("project.ccprc");
        fs::write(
            &project,
            "[search]\nruntime = 'untrusted-library'\nmodel_dir = 'untrusted-model'\n",
        )
        .unwrap();
        let config = load_config_files(None, Some(&project)).unwrap();
        assert!(config.search.runtime.is_none());
        assert!(config.search.model_dir.is_none());
        fs::write(
            &user,
            "[search]\nruntime = 'trusted-library'\nmodel_dir = 'trusted-model'\n",
        )
        .unwrap();
        let config = load_config_files(Some(&user), Some(&project)).unwrap();
        for args in [
            vec!["ccp", "index", "--runtime", "explicit"],
            vec!["ccp", "search", "query", "--runtime", "explicit"],
            vec!["ccp", "explain", "query", "--runtime", "explicit"],
        ] {
            let (mut cli, matches) = parse(&args);
            apply_config(&mut cli, &matches, &config).unwrap();
            let model = match cli.command.unwrap() {
                Command::Index(command) => command.model,
                Command::Search(command) => command.model,
                Command::Explain(command) => command.model,
                _ => unreachable!(),
            };
            assert_eq!(model.runtime.as_deref(), Some(Path::new("explicit")));
            assert_eq!(
                model.model_dir.as_deref(),
                Some(temp.path().join("trusted-model").as_path())
            );
        }
    }

    #[test]
    fn global_config_overrides_local_and_paths_are_relative_to_each_file() {
        let root = std::env::temp_dir().join(format!("ccp-config-test-{}", std::process::id()));
        let global_dir = root.join("home");
        let local_dir = root.join("project");
        let global_path = global_dir.join(CONFIG_FILE_NAME);
        let local_path = local_dir.join(CONFIG_FILE_NAME);

        fs::create_dir_all(&global_dir).expect("global directory should be created");
        fs::create_dir_all(&local_dir).expect("local directory should be created");
        fs::write(
            &global_path,
            "clipboard = true\nmax_size = 2000\ntemplates_dir = \"global-templates\"\n",
        )
        .expect("global config should be written");
        fs::write(
            &local_path,
            "clipboard = false\nmax_size = 3000\ntemplates_dir = \"local-templates\"\n",
        )
        .expect("local config should be written");

        let config =
            load_config_files(Some(&global_path), Some(&local_path)).expect("configs should load");

        assert_eq!(config.clipboard, Some(true));
        assert_eq!(config.max_size, Some(2000));
        assert_eq!(
            config.templates_dir,
            Some(global_dir.join("global-templates"))
        );

        fs::remove_dir_all(root).expect("test root should be removed");
    }

    #[test]
    fn explicit_cli_values_override_config_values() {
        let (mut cli, matches) = parse(&["ccp", "--max-size", "1048576", "--raw"]);
        let config = Config {
            max_size: Some(42),
            raw: Some(false),
            structure: Some(true),
            ..Config::default()
        };

        apply_config(&mut cli, &matches, &config).expect("config should apply");

        assert_eq!(cli.max_size, 1_048_576);
        assert!(cli.raw);
        assert!(!cli.structure);
    }

    #[test]
    fn file_type_config_is_used_unless_cli_overrides_it() {
        let (mut cli, matches) = parse(&["ccp"]);
        let config = Config {
            file_type: Some(".MP4".to_string()),
            ..Config::default()
        };

        apply_config(&mut cli, &matches, &config).expect("config should apply");
        assert_eq!(cli.file_type.as_deref(), Some(".MP4"));

        let (mut cli, matches) = parse(&["ccp", "--file-type", "rs"]);
        apply_config(&mut cli, &matches, &config).expect("config should apply");
        assert_eq!(cli.file_type.as_deref(), Some("rs"));
    }

    #[test]
    fn reverse_file_type_config_is_used_unless_cli_overrides_it() {
        let (mut cli, matches) = parse(&["ccp", "reverse"]);
        let config = Config {
            file_type: Some(".MP4".to_string()),
            ..Config::default()
        };

        apply_config(&mut cli, &matches, &config).expect("config should apply");
        let Some(Command::Reverse(command)) = cli.command else {
            panic!("reverse command should parse");
        };
        assert_eq!(command.file_type.as_deref(), Some(".MP4"));

        let (mut cli, matches) = parse(&["ccp", "reverse", "--file-type", "rs"]);
        apply_config(&mut cli, &matches, &config).expect("config should apply");
        let Some(Command::Reverse(command)) = cli.command else {
            panic!("reverse command should parse");
        };
        assert_eq!(command.file_type.as_deref(), Some("rs"));
    }

    #[test]
    fn generate_uses_configured_templates_dir_unless_cli_overrides_it() {
        let (mut cli, matches) = parse(&["ccp", "create", "demo"]);
        let config = Config {
            templates_dir: Some(PathBuf::from("/configured/templates")),
            ..Config::default()
        };

        apply_config(&mut cli, &matches, &config).expect("config should apply");

        let Some(Command::Create(command)) = cli.command else {
            panic!("create command should parse");
        };
        assert_eq!(
            command.templates_dir,
            PathBuf::from("/configured/templates")
        );
    }

    #[cfg(feature = "clipboard")]
    #[test]
    fn no_clipboard_overrides_configured_clipboard() {
        let (mut cli, matches) = parse(&["ccp", "--no-clipboard"]);
        let config = Config {
            clipboard: Some(true),
            ..Config::default()
        };

        apply_config(&mut cli, &matches, &config).expect("config should apply");

        assert!(!cli.clipboard);
    }

    #[test]
    fn configured_xml_mode_applies_unless_another_output_mode_is_on_the_cli() {
        let config = Config {
            xml: Some(true),
            ..Config::default()
        };

        let (mut cli, matches) = parse(&["ccp"]);
        apply_config(&mut cli, &matches, &config).expect("xml config should apply");
        assert!(cli.xml);

        let (mut cli, matches) = parse(&["ccp", "--raw"]);
        apply_config(&mut cli, &matches, &config).expect("config should apply");
        assert!(!cli.xml);
        assert!(cli.raw);
    }

    #[test]
    fn configured_json_mode_applies_unless_another_output_mode_is_on_the_cli() {
        let config = Config {
            json: Some(true),
            ..Config::default()
        };

        let (mut cli, matches) = parse(&["ccp"]);
        apply_config(&mut cli, &matches, &config).expect("json config should apply");
        assert!(cli.json);
        assert!(!cli.xml);

        let (mut cli, matches) = parse(&["ccp", "--xml"]);
        apply_config(&mut cli, &matches, &config).expect("config should apply");
        assert!(!cli.json);
        assert!(cli.xml);
    }

    #[test]
    fn explicit_tail_replaces_configured_head() {
        let (mut cli, matches) = parse(&["ccp", "--tail", "5"]);
        let config = Config {
            head: Some(10),
            ..Config::default()
        };

        apply_config(&mut cli, &matches, &config).expect("config should apply");

        assert_eq!(cli.head, None);
        assert_eq!(cli.tail, Some(5));
    }

    #[test]
    fn explicit_from_end_can_use_configured_max_chars() {
        let (mut cli, matches) = parse(&["ccp", "-r"]);
        let config = Config {
            max_chars: Some(80),
            ..Config::default()
        };

        apply_config(&mut cli, &matches, &config).expect("config should apply");

        assert!(cli.from_end);
        assert_eq!(cli.max_chars, Some(80));
    }

    #[test]
    fn higher_priority_line_limit_replaces_lower_priority_limit() {
        let mut lower = Config {
            tail: Some(20),
            ..Config::default()
        };
        lower.merge(Config {
            head: Some(10),
            ..Config::default()
        });

        assert_eq!(lower.head, Some(10));
        assert_eq!(lower.tail, None);
    }

    #[test]
    fn unknown_config_fields_report_the_file_path() {
        let root =
            std::env::temp_dir().join(format!("ccp-config-error-test-{}", std::process::id()));
        let path = root.join(CONFIG_FILE_NAME);

        fs::create_dir_all(&root).expect("test root should be created");
        fs::write(&path, "not_a_real_setting = true\n").expect("config should be written");

        let error =
            load_config_files(None, Some(&path)).expect_err("unknown field should be rejected");

        assert!(error.to_string().contains(&path.display().to_string()));

        fs::remove_dir_all(root).expect("test root should be removed");
    }

    #[test]
    fn explanation_settings_merge_per_field_and_validate_after_cli_overrides() {
        use crate::llm::ProviderKind;
        let local: Config = toml::from_str(
            "[llm]\nprovider = 'ollama'\nmodel = 'local-model'\ntimeout_secs = 40\nlimit = 5\n",
        )
        .unwrap();
        let global: Config = toml::from_str(
            "[llm]\nprovider = 'openai-compatible'\nendpoint = 'https://example.test/v1'\napi_key_env = 'MY_LLM_KEY'\nlimit = 21\n",
        ).unwrap();
        let mut config = local;
        config.merge(global);
        let (mut cli, matches) = parse(&["ccp", "explain", "question"]);
        assert!(apply_config(&mut cli, &matches, &config)
            .unwrap_err()
            .to_string()
            .contains("Explanation limit"));
        let (mut cli, matches) = parse(&[
            "ccp",
            "explain",
            "question",
            "--limit",
            "2",
            "--llm-model",
            "cli-model",
            "--context-tokens",
            "1000",
        ]);
        apply_config(&mut cli, &matches, &config).unwrap();
        let Some(Command::Explain(command)) = cli.command else {
            panic!("expected explain");
        };
        assert_eq!(command.llm.provider, Some(ProviderKind::OpenaiCompatible));
        assert_eq!(
            command.llm.endpoint.as_deref(),
            Some("https://example.test/v1")
        );
        assert_eq!(command.llm.api_key_env.as_deref(), Some("MY_LLM_KEY"));
        assert_eq!(command.llm.model.as_deref(), Some("cli-model"));
        assert_eq!(command.llm.timeout_secs, Some(40));
        assert_eq!(command.llm.limit, Some(2));
        assert_eq!(command.llm.context_tokens, Some(1000));
        assert!(!command.allow_remote);
        assert!(toml::from_str::<Config>("[llm]\nallow_remote = true\n").is_err());
    }

    #[test]
    fn provider_switches_clear_connection_fields_at_each_precedence_layer() {
        use crate::llm::ProviderKind;
        let mut local: Config = toml::from_str(
            "[llm]\nprovider = 'openai'\nmodel = 'old'\nendpoint = 'https://old.example/v1'\napi_key_env = 'OLD_KEY'\ntimeout_secs = 40",
        ).unwrap();
        let global: Config =
            toml::from_str("[llm]\nprovider = 'gemini'\nmodel = 'gemini-model'\nkeyring_id = '0123456789abcdef0123456789abcdef'").unwrap();
        local.merge(global);
        assert_eq!(local.llm.endpoint, None);
        assert_eq!(local.llm.api_key_env, None);
        assert_eq!(local.llm.model.as_deref(), Some("gemini-model"));
        let (mut cli, matches) = parse(&["ccp", "explain", "question", "--provider", "anthropic"]);
        apply_config(&mut cli, &matches, &local).unwrap();
        let Some(Command::Explain(command)) = cli.command else {
            panic!("expected explain");
        };
        assert_eq!(command.llm.provider, Some(ProviderKind::Anthropic));
        assert_eq!(command.llm.model, None);
        assert_eq!(command.llm.keyring_id, None);
        assert_eq!(command.llm.endpoint, None);
        assert_eq!(command.llm.api_key_env, None);
        assert_eq!(command.llm.timeout_secs, Some(40));
    }

    #[test]
    fn invalid_config_combinations_are_rejected() {
        let config = Config {
            head: Some(10),
            tail: Some(10),
            ..Config::default()
        };

        let error = config.validate().expect_err("config should be invalid");
        assert!(error.to_string().contains("both 'head' and 'tail'"));
    }
}

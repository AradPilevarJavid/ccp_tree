use anstream::println as aprintln;
use anyhow::{Context, Result};
use ccp_tree::search::{
    index::{IndexLocation, IndexOptions, SearchOptions},
    scanner::ScanOptions,
};
use ccp_tree::update;
use ccp_tree::{
    apply_config,
    cli::{
        Cli, Command, GenerateCommand, IndexCommand, LauncherCommand, ReverseCommand,
        SearchCommand, TemplatesCommand,
    },
    compute_stats_with_options, create_launcher, create_tree, estimate_tokens, fmt_colored_tree,
    list_templates, load_template, nodes_to_entries, parse_tree_definition, render_json_with_cache,
    render_markdown_with_cache, render_raw_with_cache, render_structure_with_cache,
    render_tree_definition_with_cache, render_xml_with_cache, scan_snapshot_for_secrets_with_cache,
    snapshot, ContentOptions, FileInspectionCache, GenerateOptions, SecretFinding, Snapshot,
    WalkOptions,
};
#[cfg(feature = "semantic-fastembed")]
use ccp_tree::{
    cli::LocalModelArgs,
    search::{
        embedding::{EmbeddingModel, EmbeddingProvider, FastEmbedProvider},
        index::{EmbeddingUpdate, HybridResult, SemanticResult},
    },
};
#[cfg(test)]
use clap::Parser;
use clap::{parser::ValueSource, Command as ClapCommand, CommandFactory, FromArgMatches};
use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

mod clean_cli;
mod doctor;
#[cfg(feature = "semantic-fastembed")]
mod explain_cli;
mod search_json;
mod setup_cli;
mod setup_preferences;

#[cfg(feature = "clipboard")]
use ccp_tree::set_clipboard;

const COLOR_OPTION: &str = "\x1b[36m";
const COLOR_RESET: &str = "\x1b[0m";

fn main() -> Result<()> {
    if let Some(command) = help_command_from_args() {
        print_compact_help(command);
        return Ok(());
    }
    let matches = compact_help_command(Cli::command()).get_matches();
    let mut cli = Cli::from_arg_matches(&matches)?;
    validate_root_options(&cli, &matches)?;
    if let Some(Command::Setup(command)) = &cli.command {
        return setup_cli::run(command);
    }
    if let Some(Command::Doctor(command)) = &cli.command {
        return doctor::run(&command.root);
    }
    let config = match &cli.command {
        Some(Command::Index(command)) => {
            ccp_tree::config::load_config_for_directory(&command.root)?
        }
        Some(Command::Search(command)) => {
            ccp_tree::config::load_config_for_directory(&command.root)?
        }
        Some(Command::Explain(command)) => {
            ccp_tree::config::load_config_for_directory(&command.root)?
        }
        Some(Command::Clean(command)) => {
            ccp_tree::config::load_config_for_directory(&command.root)?
        }
        _ => ccp_tree::load_default_config()?,
    };
    apply_config(&mut cli, &matches, &config)?;
    if !matches!(
        cli.command,
        Some(
            Command::Update
                | Command::Index(_)
                | Command::Search(_)
                | Command::Explain(_)
                | Command::Clean(_),
        )
    ) {
        update::notify_if_available();
    }
    match cli.command {
        Some(Command::Update) => run_update(),
        Some(Command::Setup(_) | Command::Doctor(_)) => {
            unreachable!("setup and doctor return before config is loaded")
        }
        Some(Command::Index(command)) => run_index(command),
        Some(Command::Search(command)) => run_search(command),
        #[cfg(feature = "semantic-fastembed")]
        Some(Command::Explain(command)) => explain_cli::run(command),
        #[cfg(not(feature = "semantic-fastembed"))]
        Some(Command::Explain(_)) => anyhow::bail!(
            "This build cannot run hybrid explanations; enable the semantic-fastembed feature"
        ),
        Some(Command::Launcher(command)) => run_launcher(command),
        Some(Command::Generate(command)) | Some(Command::Create(command)) => run_generate(command),
        Some(Command::Reverse(command)) => run_reverse(command),
        Some(Command::Templates(command)) => run_templates(command),
        Some(Command::Clean(command)) => clean_cli::run(command, &config.clean),
        None => run_copy(cli),
    }
}

fn run_index(command: IndexCommand) -> Result<()> {
    #[cfg(not(feature = "semantic-fastembed"))]
    if command.embeddings || command.reembed {
        return Err(semantic_feature_error());
    }
    let location = IndexLocation::resolve(&command.root, command.index_dir.as_deref())?;
    if command.status {
        let status = location.status()?;
        println!(
            "Repository: {} ({})",
            status.root.display(),
            status.repository_id
        );
        println!("Index: {}", status.database.display());
        println!("Files: {}", status.file_count);
        println!("Chunks: {}", status.chunk_count);
        println!("Schema version: {}", status.schema_version);
        println!(
            "Last successful indexing: {}",
            status.last_indexed_at.as_deref().unwrap_or("never")
        );
    } else {
        if !command.quiet {
            eprintln!("Indexing {}…", location.root().display());
        }
        let report = location.synchronize(&IndexOptions {
            scan: ScanOptions {
                include_hidden: command.include_hidden,
                exclude: command.exclude,
                max_size: command.max_size,
            },
            rebuild: command.rebuild,
            ..IndexOptions::default()
        })?;
        println!("Index: {}", report.status.database.display());
        println!(
            "{} files, {} chunks ({} added, {} modified, {} removed, {} unchanged; {} processed)",
            report.status.file_count,
            report.status.chunk_count,
            report.added,
            report.modified,
            report.removed,
            report.unchanged,
            report.reprocessed,
        );
        #[cfg(feature = "semantic-fastembed")]
        if command.embeddings || command.reembed {
            let update = if command.reembed {
                EmbeddingUpdate::Reembed
            } else {
                EmbeddingUpdate::Incremental
            };
            let report =
                location.synchronize_embeddings(&mut LocalProvider::new(&command.model), update)?;
            println!(
                "Embeddings: {} generated, {} reused",
                report.generated, report.reused
            );
        }
    }
    Ok(())
}

fn run_search(command: SearchCommand) -> Result<()> {
    let location = IndexLocation::resolve(&command.root, command.index_dir.as_deref())?;
    let options = SearchOptions {
        limit: command.limit,
        path: command.path.clone(),
    };
    if command.lexical_only {
        let results = location.search_lexical(&command.query, &options)?;
        if command.json {
            return search_json::lexical(&results);
        }
        print_no_matches(results.is_empty());
        for hit in results {
            print_hit(
                hit.rank,
                (&hit.display_path, hit.start_line, hit.end_line),
                (
                    &hit.symbol_kind,
                    hit.qualified_name.as_deref().or(hit.symbol_name.as_deref()),
                ),
                None,
            );
            let snippet =
                escape_controls(&hit.snippet.split_whitespace().collect::<Vec<_>>().join(" "));
            println!("   {snippet}");
        }
        return Ok(());
    }
    #[cfg(feature = "semantic-fastembed")]
    {
        let mut provider = LocalProvider::new(&command.model);
        let hits = search_with_embeddings(&command, &location, &options, &mut provider)?;
        if command.json {
            return search_json::embedded(&hits);
        }
        match hits {
            EmbeddedHits::Semantic(results) => {
                print_no_matches(results.is_empty());
                for (index, hit) in results.into_iter().enumerate() {
                    print_hit(
                        index + 1,
                        (&hit.display_path, hit.start_line, hit.end_line),
                        (&hit.symbol_kind, hit.qualified_name.as_deref()),
                        None,
                    );
                    print_source_preview(&hit.content);
                }
            }
            EmbeddedHits::Hybrid(results) => {
                print_no_matches(results.is_empty());
                for hit in results {
                    print_hit(
                        hit.rank,
                        (&hit.display_path, hit.start_line, hit.end_line),
                        (&hit.symbol_kind, hit.qualified_name.as_deref()),
                        Some((hit.lexical_rank, hit.semantic_rank)),
                    );
                    print_source_preview(&hit.content);
                }
            }
        }
        Ok(())
    }
    #[cfg(not(feature = "semantic-fastembed"))]
    {
        Err(semantic_feature_error())
    }
}

#[cfg(feature = "semantic-fastembed")]
enum EmbeddedHits {
    Semantic(Vec<SemanticResult>),
    Hybrid(Vec<HybridResult>),
}

#[cfg(feature = "semantic-fastembed")]
fn search_with_embeddings(
    command: &SearchCommand,
    location: &IndexLocation,
    options: &SearchOptions,
    provider: &mut impl EmbeddingProvider,
) -> Result<EmbeddedHits> {
    if command.semantic_only {
        location
            .search_semantic(provider, &command.query, options)
            .map(EmbeddedHits::Semantic)
    } else {
        location
            .search_hybrid(provider, &command.query, options, command.rrf_k)
            .map(EmbeddedHits::Hybrid)
    }
}

fn print_no_matches(empty: bool) {
    if empty {
        println!("No matching indexed code.");
    }
}

fn print_hit(
    rank: usize,
    (path, start, end): (&str, u32, u32),
    (kind, symbol): (&str, Option<&str>),
    channels: Option<(Option<usize>, Option<usize>)>,
) {
    let path = escape_controls(path);
    let symbol = escape_controls(symbol.unwrap_or("unnamed"));
    print!("{rank}. {path}:{start}-{end}  {kind} {symbol}");
    if let Some((lexical, semantic)) = channels {
        let label = |rank: Option<usize>| rank.map_or_else(|| "-".into(), |rank| rank.to_string());
        print!(
            "  [lexical {}, semantic {}]",
            label(lexical),
            label(semantic)
        );
    }
    println!();
}

#[cfg(feature = "semantic-fastembed")]
fn print_source_preview(text: &str) {
    let text = escape_controls(&text.split_whitespace().collect::<Vec<_>>().join(" "));
    let mut preview = text.chars();
    let display: String = preview.by_ref().take(240).collect();
    let continuation = if preview.next().is_some() { " …" } else { "" };
    println!("   {display}{continuation}");
}

#[cfg(not(feature = "semantic-fastembed"))]
fn semantic_feature_error() -> anyhow::Error {
    anyhow::anyhow!(
        "This build has no local embedding support; enable the semantic-fastembed feature, or use ccp search --lexical-only"
    )
}

#[cfg(feature = "semantic-fastembed")]
struct LocalProvider<'a> {
    args: &'a LocalModelArgs,
    model: EmbeddingModel,
    provider: Option<FastEmbedProvider>,
}

#[cfg(feature = "semantic-fastembed")]
impl<'a> LocalProvider<'a> {
    fn new(args: &'a LocalModelArgs) -> Self {
        Self {
            args,
            model: FastEmbedProvider::model_info(),
            provider: None,
        }
    }
}

#[cfg(feature = "semantic-fastembed")]
impl EmbeddingProvider for LocalProvider<'_> {
    fn model(&self) -> &EmbeddingModel {
        &self.model
    }

    fn embed_batch(&mut self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
        if self.provider.is_none() {
            let directory = match &self.args.model_dir {
                Some(path) => path.clone(),
                None => FastEmbedProvider::default_model_dir()?,
            };
            let runtime = self.args.runtime.as_deref().context(
                "Pass --runtime /path/to/libonnxruntime.so to use local embeddings (see README)",
            )?;
            self.provider = Some(FastEmbedProvider::load(&directory, runtime)?);
        }
        self.provider.as_mut().unwrap().embed_batch(inputs)
    }
}

fn escape_controls(text: &str) -> String {
    let mut escaped = String::new();
    for character in text.chars() {
        if character.is_control() {
            escaped.extend(character.escape_default());
        } else {
            escaped.push(character);
        }
    }
    escaped
}

fn validate_root_options(cli: &Cli, matches: &clap::ArgMatches) -> Result<()> {
    if cli.command.is_none() && matches.value_source("verbose") == Some(ValueSource::CommandLine) {
        anyhow::bail!(
            "the -v/--verbose option cannot be used with the root command; \
             verbose mode is available only for supported subcommands such as `ccp create`"
        );
    }

    Ok(())
}

fn run_update() -> Result<()> {
    let status = ProcessCommand::new("cargo")
        .args(["install", "ccp_tree", "--force"])
        .status()
        .context("failed to start cargo; ensure Rust and Cargo are installed")?;

    if !status.success() {
        anyhow::bail!("cargo install ccp_tree --force failed with status {status}");
    }

    println!("ccp_tree was updated successfully.");
    Ok(())
}

fn help_command_from_args() -> Option<ClapCommand> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let help_index = args.iter().position(|arg| arg == "--help" || arg == "-h")?;
    let mut command = Cli::command();

    for arg in args[..help_index]
        .iter()
        .map(|arg| arg.to_str().unwrap_or_default())
        .filter(|arg| !arg.starts_with('-'))
    {
        let subcommand = command
            .find_subcommand_mut(arg)
            .map(|subcommand| subcommand.clone())?;
        let bin_name = format!(
            "{} {}",
            command.get_bin_name().unwrap_or(command.get_name()),
            subcommand.get_name()
        );
        command = subcommand.bin_name(bin_name);
    }

    Some(command)
}

fn print_compact_help(mut command: ClapCommand) {
    command = compact_help_command(command);
    let rendered = command.render_help().to_string();
    for line in rendered.lines() {
        if let Some((label, description)) = line.trim_start().split_once("  ") {
            if label.starts_with('-') || label.starts_with('[') {
                println!(
                    "  {COLOR_OPTION}{}{COLOR_RESET}: {}",
                    label.trim_end(),
                    description.trim()
                );
                continue;
            }
        }
        println!("{line}");
    }
}

/// Keep interactive help dense without changing the CLI definition used to
/// generate the full man pages.
fn compact_help_command(command: ClapCommand) -> ClapCommand {
    command.next_line_help(false).term_width(200)
}

fn run_templates(command: TemplatesCommand) -> Result<()> {
    for template in list_templates(&command.templates_dir)? {
        match template.source {
            ccp_tree::TemplateSource::Builtin => println!("{} (built-in)", template.name),
            ccp_tree::TemplateSource::Custom(path) => {
                println!("{} (custom: {})", template.name, path.display())
            }
        }
    }
    Ok(())
}

fn run_launcher(command: LauncherCommand) -> Result<()> {
    let launcher = create_launcher(&command.root, command.force)?;
    println!("Created launcher at {}", launcher.display());
    Ok(())
}

fn run_copy(cli: Cli) -> Result<()> {
    validate_copy_options(&cli)?;

    let options = WalkOptions {
        include_hidden: cli.include_hidden || cli.all,
        no_ignore: cli.no_ignore || cli.all,
        include_useless: cli.all,
        exclude: cli.exclude,
        mktree_ignore: true,
        max_size: cli.max_size,
        file_type: cli.file_type,
    };
    let scan = snapshot(&cli.root, &options)?;

    if cli.dry_run && !cli.tokens && !cli.lines {
        aprintln!("{}", fmt_colored_tree(&scan.tree, ""));
        return Ok(());
    }

    let content_options = ContentOptions {
        max_chars: cli.max_chars,
        head: cli.head,
        tail: cli.tail,
        from_end: cli.from_end,
    };
    if cli.lines {
        let stats = compute_stats_with_options(&scan, cli.max_size, &content_options);
        println!("{}", stats.lines);
        return Ok(());
    }
    let skips_content_export = cli.tokens || cli.structure || cli.reverse && cli.no_content;
    let mut cache = FileInspectionCache::new();
    if cli.security_scan && !skips_content_export {
        warn_about_secrets(&scan, cli.max_size, &content_options, &mut cache);
    }
    let output = if cli.raw {
        render_raw_with_cache(&scan, cli.max_size, &content_options, &mut cache)
    } else if cli.xml {
        render_xml_with_cache(
            &scan,
            cli.max_size,
            &content_options,
            cli.tokens,
            &mut cache,
        )
    } else if cli.json {
        render_json_with_cache(
            &scan,
            cli.max_size,
            &content_options,
            cli.tokens,
            &mut cache,
        )
    } else if cli.reverse {
        render_tree_definition_with_cache(
            &scan,
            cli.max_size,
            cli.no_content,
            &content_options,
            &mut cache,
        )
    } else if cli.structure {
        render_structure_with_cache(
            &scan,
            cli.max_size,
            &content_options,
            cli.tokens,
            &mut cache,
        )
    } else {
        render_markdown_with_cache(
            &scan,
            cli.max_size,
            &content_options,
            cli.tokens,
            &mut cache,
        )
    };

    if cli.tokens {
        println!("Tokens (o200k_base): {}", estimate_tokens(&output));
        return Ok(());
    }

    #[cfg(feature = "clipboard")]
    if cli.clipboard {
        set_clipboard(&output)?;
        if !cli.quiet {
            let message = if cli.raw {
                if cli.all {
                    "Full raw project snapshot copied to clipboard."
                } else {
                    "Raw project snapshot copied to clipboard."
                }
            } else if cli.xml {
                if cli.all {
                    "XML snapshot (all files) copied to clipboard."
                } else {
                    "XML snapshot copied to clipboard."
                }
            } else if cli.json {
                if cli.all {
                    "JSON snapshot (all files) copied to clipboard."
                } else {
                    "JSON snapshot copied to clipboard."
                }
            } else if cli.reverse {
                if cli.all {
                    "Tree definition (all files) copied to clipboard."
                } else {
                    "Tree definition copied to clipboard."
                }
            } else if cli.structure {
                if cli.all {
                    "Full project structure copied to clipboard."
                } else {
                    "Project structure copied to clipboard."
                }
            } else {
                if cli.all {
                    "Full project snapshot copied to clipboard."
                } else {
                    "Project snapshot copied to clipboard."
                }
            };
            println!("{}", message);
        }
        return Ok(());
    }
    if cli.reverse && !cli.raw {
        let output_path = cli
            .output
            .unwrap_or_else(|| default_tree_output_path(&cli.root));
        return write_output(Some(output_path), &output);
    }

    write_output(cli.output, &output)
}

fn validate_copy_options(cli: &Cli) -> Result<()> {
    if cli.raw && cli.structure {
        anyhow::bail!("Options --raw and -s (structure with statistics) cannot be used together.");
    }
    if cli.xml && (cli.raw || cli.reverse || cli.structure || cli.json) {
        anyhow::bail!(
            "Option --xml cannot be combined with --raw, --reverse, -s (structure with statistics), \
             or --json."
        );
    }
    if cli.json && (cli.raw || cli.reverse || cli.structure) {
        anyhow::bail!(
            "Option --json cannot be combined with --raw, --reverse, or -s (structure with \
             statistics)."
        );
    }

    Ok(())
}

fn run_reverse(command: ReverseCommand) -> Result<()> {
    let options = WalkOptions {
        include_hidden: command.include_hidden || command.all,
        no_ignore: command.no_ignore || command.all,
        include_useless: command.all,
        exclude: command.exclude,
        mktree_ignore: true,
        max_size: command.max_size,
        file_type: command.file_type,
    };

    let scan = snapshot(&command.root, &options)?;
    if command.dry_run && !command.quiet && !command.tokens {
        aprintln!("{}", fmt_colored_tree(&scan.tree, ""));
    }
    if command.verbose && !command.quiet && !command.tokens {
        eprintln!("Scanned {}", command.root.display());
    }

    let content_options = ContentOptions {
        max_chars: command.max_chars,
        head: command.head,
        tail: command.tail,
        from_end: command.from_end,
    };
    let mut cache = FileInspectionCache::new();
    if command.security_scan && !command.tokens && !command.no_content {
        warn_about_secrets(&scan, command.max_size, &content_options, &mut cache);
    }
    let output = render_tree_definition_with_cache(
        &scan,
        command.max_size,
        command.no_content,
        &content_options,
        &mut cache,
    );

    if command.tokens {
        println!("Tokens (o200k_base): {}", estimate_tokens(&output));
        return Ok(());
    }

    #[cfg(feature = "clipboard")]
    if command.clipboard {
        set_clipboard(&output)?;
        if !command.quiet {
            let message = if command.all {
                "Tree definition (all files) copied to clipboard."
            } else {
                "Tree definition copied to clipboard."
            };
            println!("{}", message);
        }
        return Ok(());
    }

    let output_path = command
        .output
        .unwrap_or_else(|| default_tree_output_path(&command.root));
    write_output(Some(output_path), &output)
}

fn warn_about_secrets(
    snapshot: &Snapshot,
    max_size: u64,
    options: &ContentOptions,
    cache: &mut FileInspectionCache,
) {
    let findings = scan_snapshot_for_secrets_with_cache(snapshot, max_size, options, cache);
    if findings.is_empty() {
        return;
    }

    eprintln!(
        "Warning: {} potential secret{} detected in content about to be exported:",
        findings.len(),
        if findings.len() == 1 { "" } else { "s" }
    );
    for SecretFinding { path, line, kind } in findings {
        eprintln!("  {}:{} — {}", path.display(), line, kind);
    }
    eprintln!(
        "Review the files or exclude them with --exclude. Security analysis is opt-in via --security-scan."
    );
}

fn default_tree_output_path(root: &Path) -> PathBuf {
    let name = root
        .file_name()
        .filter(|name| !name.is_empty() && *name != "." && *name != "..")
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "ccp".to_string());

    PathBuf::from(format!("{name}.tree"))
}

fn run_generate(command: GenerateCommand) -> Result<()> {
    let input = load_generate_input(&command)?;
    let nodes = parse_tree_definition(&input)?;
    let options = GenerateOptions {
        force: command.force,
        dry_run: command.dry_run,
        verbose: command.verbose,
        quiet: command.quiet,
    };

    if command.dry_run && !command.quiet {
        let preview = Snapshot {
            root: command.root.clone(),
            tree: nodes_to_entries(&nodes),
        };
        aprintln!("{}", fmt_colored_tree(&preview.tree, ""));
    }

    let events = create_tree(&command.root, &nodes, &options)?;
    if (command.verbose || command.dry_run) && !command.quiet {
        for event in events {
            let suffix = if event.is_dir { "/" } else { "" };
            eprintln!("{} {}{}", event.action, event.path.display(), suffix);
        }
    }
    Ok(())
}

fn load_generate_input(command: &GenerateCommand) -> Result<String> {
    if let Some(inline) = &command.inline {
        return Ok(inline.replace("\\n", "\n"));
    }
    if let Some(template) = &command.template {
        return load_template(&command.templates_dir, template);
    }
    if let Some(input) = &command.input {
        return fs::read_to_string(input)
            .with_context(|| format!("Failed to read {}", input.display()));
    }

    let mut buffer = String::new();
    io::stdin()
        .read_to_string(&mut buffer)
        .context("Failed to read .tree definition from stdin")?;
    Ok(buffer)
}

fn write_output(output_path: Option<PathBuf>, output: &str) -> Result<()> {
    if let Some(path) = output_path {
        fs::write(&path, output).with_context(|| format!("Failed to write {}", path.display()))?;
    } else {
        use std::io::Write;

        io::stdout()
            .write_all(output.as_bytes())
            .context("Failed to write to stdout")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_commands_parse_without_changing_snapshot_mode() {
        assert!(matches!(
            Cli::try_parse_from(["ccp", "setup"]).unwrap().command,
            Some(Command::Setup(_))
        ));
        assert!(matches!(
            Cli::try_parse_from(["ccp", "setup", "llm"])
                .unwrap()
                .command,
            Some(Command::Setup(_))
        ));
        assert!(Cli::try_parse_from(["ccp"]).unwrap().command.is_none());
    }

    #[test]
    fn generation_rejects_multiple_inputs_as_usage_errors() {
        for command in ["create", "generate"] {
            for options in [
                ["--input", "file.tree", "--template", "rust"],
                ["--input", "file.tree", "--inline", "main.rs"],
                ["--template", "rust", "--inline", "main.rs"],
            ] {
                let result = Cli::try_parse_from(["ccp", command].into_iter().chain(options));
                assert!(matches!(
                    result,
                    Err(error) if error.kind() == clap::error::ErrorKind::ArgumentConflict
                ));
            }
        }
    }

    #[cfg(feature = "semantic-fastembed")]
    #[test]
    fn semantic_only_returns_a_hit_for_a_query_fts_cannot_parse() -> Result<()> {
        struct TempIndex(PathBuf);
        impl Drop for TempIndex {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        struct MockProvider {
            model: EmbeddingModel,
            inputs: Vec<String>,
        }
        impl EmbeddingProvider for MockProvider {
            fn model(&self) -> &EmbeddingModel {
                &self.model
            }

            fn embed_batch(&mut self, inputs: &[String]) -> Result<Vec<Vec<f32>>> {
                self.inputs.extend_from_slice(inputs);
                Ok(inputs
                    .iter()
                    .map(|input| {
                        if input.contains("check_token") || input.starts_with('"') {
                            vec![1.0, 0.0]
                        } else {
                            vec![0.0, 1.0]
                        }
                    })
                    .collect())
            }
        }

        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let directory =
            env::temp_dir().join(format!("ccp-semantic-{}-{stamp}", std::process::id()));
        fs::create_dir(&directory)?;
        let directory = TempIndex(directory);
        let root = directory.0.join("repo");
        fs::create_dir(&root)?;
        fs::write(
            root.join("auth.rs"),
            "fn unrelated() {}\n\nfn check_token() {}\n",
        )?;
        let location = IndexLocation::resolve(&root, Some(&directory.0.join("index")))?;
        location.synchronize(&IndexOptions::default())?;
        let mut provider = MockProvider {
            model: EmbeddingModel {
                id: "test".into(),
                revision: "1".into(),
                dimensions: 2,
            },
            inputs: Vec::new(),
        };
        location.synchronize_embeddings(&mut provider, EmbeddingUpdate::Incremental)?;
        provider.inputs.clear();

        let query = "\"where is authentication enforced?";
        let cli = Cli::try_parse_from(["ccp", "search", "--semantic-only", query])?;
        let Some(Command::Search(command)) = cli.command else {
            panic!("expected a search command");
        };
        let options = SearchOptions {
            limit: 1,
            path: None,
        };
        let EmbeddedHits::Semantic(hits) =
            search_with_embeddings(&command, &location, &options, &mut provider)?
        else {
            panic!("expected semantic-only results");
        };
        assert_eq!(provider.inputs, [query]);
        assert_eq!(hits.len(), 1);
        let hit = &hits[0];
        assert_eq!(hit.display_path, "auth.rs");
        assert_eq!(hit.qualified_name.as_deref(), Some("check_token"));
        assert_eq!((hit.start_line, hit.end_line), (3, 3));
        assert_eq!(hit.content, "fn check_token() {}");
        Ok(())
    }

    #[test]
    fn xml_output_mode_parses() {
        let cli = Cli::try_parse_from(["ccp", "--xml"]).expect("--xml should parse");

        assert!(cli.xml);
    }

    #[test]
    fn xml_output_mode_conflicts_with_other_output_modes() {
        assert!(Cli::try_parse_from(["ccp", "--xml", "--raw"]).is_err());
        assert!(Cli::try_parse_from(["ccp", "--xml", "--reverse"]).is_err());
        assert!(Cli::try_parse_from(["ccp", "--xml", "-s"]).is_err());
        assert!(Cli::try_parse_from(["ccp", "--xml", "--json"]).is_err());
    }

    #[test]
    fn json_output_mode_parses() {
        let cli = Cli::try_parse_from(["ccp", "--json"]).expect("--json should parse");

        assert!(cli.json);
        assert!(!cli.xml);
    }

    #[test]
    fn json_output_mode_conflicts_with_other_output_modes() {
        assert!(Cli::try_parse_from(["ccp", "--json", "--raw"]).is_err());
        assert!(Cli::try_parse_from(["ccp", "--json", "--reverse"]).is_err());
        assert!(Cli::try_parse_from(["ccp", "--json", "-s"]).is_err());
        assert!(Cli::try_parse_from(["ccp", "--json", "--xml"]).is_err());
    }

    #[test]
    fn raw_and_structure_together_error() {
        let cli = Cli::try_parse_from(["ccp", "--raw", "-s"]).expect("--raw -s should parse");

        let error = validate_copy_options(&cli).expect_err("--raw -s should fail validation");

        assert_eq!(
            error.to_string(),
            "Options --raw and -s (structure with statistics) cannot be used together."
        );
    }

    #[test]
    fn root_verbose_option_errors() {
        let matches = Cli::command()
            .try_get_matches_from(["ccp", "-v"])
            .expect("-v should parse for the root-option validation");
        let cli = Cli::from_arg_matches(&matches).expect("CLI should be constructed");

        let error =
            validate_root_options(&cli, &matches).expect_err("root verbose should be rejected");

        assert_eq!(
            error.to_string(),
            "the -v/--verbose option cannot be used with the root command; verbose mode is available only for supported subcommands such as `ccp create`"
        );
    }

    #[test]
    fn subcommand_verbose_option_remains_valid() {
        let matches = Cli::command()
            .try_get_matches_from(["ccp", "create", "-v"])
            .expect("create verbose should parse");
        let cli = Cli::from_arg_matches(&matches).expect("CLI should be constructed");

        validate_root_options(&cli, &matches).expect("subcommand verbose should be valid");
    }

    #[test]
    fn structure_with_raw_long_flag_errors() {
        let cli = Cli::try_parse_from(["ccp", "-s", "--raw"]).expect("-s --raw should parse");

        let error = validate_copy_options(&cli).expect_err("-s --raw should fail validation");

        assert_eq!(
            error.to_string(),
            "Options --raw and -s (structure with statistics) cannot be used together."
        );
    }

    #[cfg(feature = "clipboard")]
    #[test]
    fn clipboard_and_reverse_direction_short_flags_combine() {
        let cli =
            Cli::try_parse_from(["ccp", "-cr", "--max-chars", "120"]).expect("-cr should parse");

        assert!(cli.clipboard);
        assert!(!cli.no_clipboard);
        assert!(cli.from_end);
        assert_eq!(cli.max_chars, Some(120));
        assert!(!cli.raw);
    }

    #[cfg(feature = "clipboard")]
    #[test]
    fn no_clipboard_flag_parses() {
        let cli =
            Cli::try_parse_from(["ccp", "--no-clipboard"]).expect("--no-clipboard should parse");

        assert!(cli.no_clipboard);
        assert!(!cli.clipboard);
    }

    #[test]
    fn head_and_tail_conflict() {
        let result = Cli::try_parse_from(["ccp", "--head", "10", "--tail", "10"]);

        assert!(result.is_err());
    }

    #[test]
    fn reverse_direction_requires_max_chars() {
        let matches = Cli::command()
            .try_get_matches_from(["ccp", "-r"])
            .expect("-r should parse before config is applied");
        let mut cli = Cli::from_arg_matches(&matches).expect("CLI should be constructed");

        let error = apply_config(&mut cli, &matches, &ccp_tree::Config::default())
            .expect_err("-r without max_chars should fail");

        assert!(error.to_string().contains("'from_end'"));
    }

    #[test]
    fn tokens_short_flag_parses_for_snapshot() {
        let cli = Cli::try_parse_from(["ccp", "-t"]).expect("-t should parse");

        assert!(cli.tokens);
    }

    #[test]
    fn tokens_long_flag_parses_for_reverse_subcommand() {
        let cli =
            Cli::try_parse_from(["ccp", "reverse", "--tokens"]).expect("--tokens should parse");

        let Some(Command::Reverse(command)) = cli.command else {
            panic!("reverse command should parse");
        };
        assert!(command.tokens);
    }

    #[test]
    fn security_scan_is_opt_in_for_snapshot() {
        let cli =
            Cli::try_parse_from(["ccp", "--security-scan"]).expect("--security-scan should parse");

        assert!(cli.security_scan);
    }

    #[test]
    fn security_scan_is_opt_in_for_reverse_subcommand() {
        let cli = Cli::try_parse_from(["ccp", "reverse", "--security-scan"])
            .expect("--security-scan should parse");

        let Some(Command::Reverse(command)) = cli.command else {
            panic!("reverse command should parse");
        };
        assert!(command.security_scan);
    }

    #[test]
    fn templates_subcommand_accepts_custom_directory() {
        let cli =
            Cli::try_parse_from(["ccp", "templates", "--templates-dir", "./custom-templates"])
                .expect("templates command should parse");

        let Some(Command::Templates(command)) = cli.command else {
            panic!("templates command should parse");
        };
        assert_eq!(command.templates_dir, PathBuf::from("./custom-templates"));
    }

    #[test]
    fn launcher_subcommand_defaults_to_current_directory() {
        let cli = Cli::try_parse_from(["ccp", "launcher"]).expect("launcher command should parse");

        let Some(Command::Launcher(command)) = cli.command else {
            panic!("launcher command should parse");
        };
        assert_eq!(command.root, PathBuf::from("."));
        assert!(!command.force);
    }

    #[test]
    fn launcher_subcommand_accepts_target_directory_and_force() {
        let cli = Cli::try_parse_from(["ccp", "launcher", "./my project", "--force"])
            .expect("launcher command should parse");

        let Some(Command::Launcher(command)) = cli.command else {
            panic!("launcher command should parse");
        };
        assert_eq!(command.root, PathBuf::from("./my project"));
        assert!(command.force);
    }

    #[test]
    fn existing_reverse_and_templates_subcommands_still_parse() {
        let reverse = Cli::try_parse_from(["ccp", "reverse", "."]).expect("reverse should parse");
        assert!(matches!(reverse.command, Some(Command::Reverse(_))));

        let templates = Cli::try_parse_from(["ccp", "templates"]).expect("templates should parse");
        assert!(matches!(templates.command, Some(Command::Templates(_))));
    }
}

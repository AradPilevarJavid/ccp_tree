use ccp_tree::cli::Cli;
use clap::{CommandFactory, Parser};
use clap_mangen::Man;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

const MANUAL_SECTIONS: &str = r#"
EXAMPLES:
  ccp
      Snapshot the current directory as Markdown.

  ccp ./my-project --structure
      Print the project tree and statistics without file contents.

  ccp ./my-project --raw --max-chars 4000
      Emit delimited raw contents, truncating each file to 4,000 characters.

  ccp reverse ./my-project -o my-project.tree
      Save a reusable .tree blueprint.

  ccp edit my-project.tree
      Edit a blueprint in a private workspace on Linux, then preview and save.

  ccp create ./new-project --template rust
      Create a project from a built-in template.

  ccp generate ./new-project --input project.tree
      Create files from a .tree definition.

  ccp index ./my-project
      Build a local index.

  ccp search "request validation" --root ./my-project --lexical-only
      Search without an embedding model or ONNX Runtime.

  ccp setup llm
      Save LLM provider settings in ~/.ccprc, with optional discovery and verification.

  ccp setup search
      Configure local model and runtime paths in the global preferences.

  ccp doctor
      Diagnose provider and search readiness offline.

  ccp mcp --root /absolute/path/to/project
      Serve project context over stdio in a Unix build with the mcp feature.

  ccp clean ./my-project --dry-run
      Preview auto-detected generated-artifact cleanup without changing files.

  ccp clean ./my-project --lang js --yes
      Remove JavaScript/TypeScript build outputs without a prompt.

TREE FORMAT:
  Directories end with '/'. File content follows ':'; multiline content uses ':|'
  and is indented by two additional spaces.

  src/
    main.rs:|
      fn main() {
          println!("Hello");
      }

CONFIGURATION:
  ccp reads ./.ccprc and ~/.ccprc as TOML. Global settings take priority over
  local settings, and explicit command-line arguments take priority over both.

SEE ALSO:
  ccp-index(1), ccp-search(1), ccp-explain(1), ccp-setup(1), ccp-doctor(1), ccp-mcp(1), ccp-clean(1),
  ccp-generate(1), ccp-create(1), ccp-reverse(1), ccp-edit(1), ccp-templates(1), ccp-launcher(1),
  ccp-update(1)"#;

fn command_notes(name: &str) -> Option<&'static str> {
    match name {
        "setup" => Some(
            "The menu offers Set up automatically (Recommended), Configure manually, and Skip for now. Automatic setup lists installed models from the default local Ollama service and asks before saving. Manual setup opens the provider and search wizards, also available as ccp setup llm and ccp setup search. Manual model discovery and fixed-prompt verification require separate consent. Environment variables and OS keyring credentials are supported. Esc goes back, Ctrl-C cancels, and redirected streams are refused. Remote explanations still require --allow-remote on each invocation.",
        ),
        "doctor" => Some(
            "Read-only offline checks for provider settings, credentials, pinned embedding files, runtime presence, the saved index, and vector consistency. Runtime compatibility and working tree freshness are unknown without loading or scanning. Exit 0 for healthy or intentionally unconfigured features, 1 for a failed configured check, or 2 for usage errors.",
        ),
        "mcp" => Some(
            "Requires a Unix build installed with cargo install ccp_tree --locked --features mcp. Start the command from an MCP client. It uses stdio and exits when the client closes its input. ROOT and any optional model, runtime, and cache locations must be absolute paths. The server uses workspace ignore rules and blocks recognized credentials. Clients decide how returned source is used or shared. The index directory must already exist outside the workspace. Only --allow-index enables index writes, which stay in that directory.",
        ),
        "edit" => Some(
            "Linux only. Opens a private temporary workspace through xdg-open. Use --no-open to print the workspace path for manual editing. By default, moving and copying placeholder files preserves their original blueprint content. Use --with-content to edit supported UTF-8 text, or --structure-only to export names and directories after explicit confirmation. Type preview to review changes, save to replace the original, save-as to create a new file, or discard to exit. Closing the file manager leaves the session open. If the original changes, save to a new path or discard.",
        ),
        "index" => Some(
            "The index is stored under the user cache unless --index-dir or index_dir in .ccprc is set. Local configuration comes from ROOT. Unchanged source is reused unless --rebuild is set. Retry after other writers finish. For a corrupt or incompatible index, preserve it and rebuild in a fresh --index-dir.\n\nWith --embeddings or --reembed, supply the provisioned local model and --runtime; the lexical update commits first. Indexing never contacts an LLM or downloads models.",
        ),
        "search" => Some(
            "Use the same repository and --index-dir as index. Search reads stored source; reindex to pick up changes. Hybrid is the default. Run index --embeddings and supply --runtime before hybrid or semantic search. Use --lexical-only to search without either. Search does not contact an LLM or download models.\n\n--json emits an object with schema_version (1), mode (lexical, semantic, or hybrid), and results in ranked order. Hits include path, start_line, end_line, symbol_kind, symbol, rank, score, lexical_rank, and semantic_rank. Lines and ranks are one-based; end_line is inclusive. Missing symbols or channel ranks are null. Score is negated BM25, cosine similarity, or RRF respectively.",
        ),
        "explain" => Some(
            "This command requires a provisioned local embedding model and an index built with index --embeddings. It retrieves bounded evidence through hybrid search. Ollama uses a trusted loopback daemon with an installed model and cloud features disabled. Hosted providers (openai, anthropic, gemini, groq, deepseek, openrouter, openai-compatible) require HTTPS, an API key from the selected environment variable or OS keyring, and --allow-remote on each invocation. Named providers use their official base URLs and provider-specific key variables by default. The custom openai-compatible provider requires an explicit base URL. It lists the destination, ranges, and estimated size before sending the question and selected code. Never put a key in .ccprc.\n\nLocal .ccprc is read from --root. Set reusable provider options under [llm]; explicit command options override global configuration, which overrides local configuration. Changing providers clears inherited model, endpoint and credential settings. Citations refer to indexed ranges. Check the cited code before relying on model prose.",
        ),
        "clean" => Some(
            "Scans ROOT and removes generated artifacts for selected ecosystems. Without --lang, ecosystems are detected from marker files; --auto states this behavior explicitly and conflicts with --lang. Repeat --lang for multiple built-in aliases or custom ecosystems. --recursive discovers nested projects under ROOT. Dependency directories such as node_modules and virtual environments are removed only with --deps.\n\nDestructive cleanup requires interactive confirmation. Redirected or piped input is refused unless --yes (-y) is explicit. --dry-run never changes files; dry_run = true in .ccprc also enables preview mode. Paths must remain inside the project root: absolute paths, parent traversal, and overly broad patterns are rejected, and symlinks are never followed. Source files/directories targeted directly, lockfiles, VCS metadata, essential project configuration, ecosystem detection markers, and configured exclusions are kept. Remaining excluded or protected entries produce partial results. Scan and deletion errors are reported and cause a nonzero exit status.\n\nConfigure [clean.languages.NAME] with enabled, additional_targets, and exclude, and [clean.custom.NAME] with enabled, detect, targets, and exclude. Local .ccprc is read from ROOT; global configuration overrides it per field, and higher-priority arrays replace lower-priority arrays. Decision flags such as --yes and --deps are command-line only.",
        ),
        _ => None,
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "ccp-mangen",
    version,
    about = "Generate ccp manual pages from the CLI definition"
)]
struct Args {
    /// Directory where ccp(1) and its subcommand pages are written
    #[arg(short, long, default_value = "target/man", value_name = "DIR")]
    output_dir: PathBuf,

    /// Write only the main ccp(1) page to standard output
    #[arg(long, conflicts_with = "output_dir")]
    stdout: bool,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    run(Args::parse(), &mut io::stdout())
}

fn run(args: Args, stdout: &mut dyn Write) -> Result<(), Box<dyn std::error::Error>> {
    // Keep the executable's `--help` concise while placing the complete
    // reference sections in the generated manual page.
    let command = Cli::command().name("ccp").after_long_help(MANUAL_SECTIONS);

    if args.stdout {
        render_combined_manual(command, stdout)?;
        return Ok(());
    }

    fs::create_dir_all(&args.output_dir)?;
    for (name, page) in subcommand_manuals(&command) {
        let mut file = fs::File::create(args.output_dir.join(format!("{name}.1")))?;
        Man::new(page).render(&mut file)?;
    }

    // Keep standalone pages for direct lookup, but make `man ccp` a complete
    // manual by embedding each subcommand's page after the main page.
    let mut combined = Vec::new();
    render_combined_manual(command, &mut combined)?;
    fs::write(args.output_dir.join("ccp.1"), combined)?;

    writeln!(
        stdout,
        "Generated manual pages in {}",
        args.output_dir.display()
    )?;
    Ok(())
}

fn render_combined_manual(
    command: clap::Command,
    output: &mut dyn Write,
) -> Result<(), Box<dyn std::error::Error>> {
    Man::new(command.clone()).render(output)?;

    for (name, page) in subcommand_manuals(&command) {
        let mut rendered = Vec::new();
        Man::new(page).render(&mut rendered)?;
        let body = String::from_utf8(rendered)?
            .lines()
            .filter(|line| {
                !line.starts_with(".TH ") && !line.starts_with(".ie ") && !line.starts_with(".el ")
            })
            .collect::<Vec<_>>()
            .join("\n");
        writeln!(output, "\n.SH SUBCOMMAND MANUAL: {}\n{}", name, body)?;
    }
    Ok(())
}

fn subcommand_manuals(
    command: &clap::Command,
) -> impl Iterator<Item = (String, clap::Command)> + '_ {
    command
        .get_subcommands()
        .filter(|subcommand| subcommand.get_name() != "help")
        .map(|subcommand| {
            let name = format!("ccp-{}", subcommand.get_name());
            let mut page = subcommand
                .clone()
                .display_name(name.clone())
                .bin_name(format!("ccp {}", subcommand.get_name()));
            if let Some(notes) = command_notes(subcommand.get_name()) {
                page = page.after_long_help(notes);
            }
            (name, page)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_target_man() {
        let args = Args::try_parse_from(["ccp-mangen"]).expect("arguments should parse");

        assert_eq!(args.output_dir, PathBuf::from("target/man"));
        assert!(!args.stdout);
    }

    #[test]
    fn stdout_renders_the_main_manual() {
        let args =
            Args::try_parse_from(["ccp-mangen", "--stdout"]).expect("arguments should parse");
        let mut output = Vec::new();

        run(args, &mut output).expect("manual should render");
        let output = String::from_utf8(output).expect("manual should be UTF-8");

        assert!(output.contains(".TH ccp 1"));
        assert!(output.contains(".SH OPTIONS"));
        assert!(output.contains(".SH EXTRA"));
        assert!(output.contains("EXAMPLES:"));
        assert!(output.contains(".SH SUBCOMMAND MANUAL: ccp-generate"));
        for name in [
            "index", "search", "explain", "setup", "doctor", "update", "clean",
        ] {
            assert!(output.contains(&format!(".SH SUBCOMMAND MANUAL: ccp-{name}")));
        }
        assert!(output.contains("Create files and directories from an indented .tree definition"));
    }

    #[test]
    fn output_directory_contains_standalone_and_combined_pages() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);

        let output_dir = std::env::temp_dir().join(format!(
            "ccp-mangen-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let args = Args {
            output_dir: output_dir.clone(),
            stdout: false,
        };
        let mut output = Vec::new();

        run(args, &mut output).expect("manual pages should generate");
        let output = String::from_utf8(output).expect("output should be UTF-8");
        assert!(output.contains(&format!(
            "Generated manual pages in {}",
            output_dir.display()
        )));

        for name in [
            "ccp",
            "ccp-index",
            "ccp-search",
            "ccp-explain",
            "ccp-setup",
            "ccp-doctor",
            "ccp-update",
            "ccp-generate",
            "ccp-create",
            "ccp-reverse",
            "ccp-templates",
            "ccp-launcher",
            "ccp-clean",
        ] {
            let path = output_dir.join(format!("{name}.1"));
            assert!(path.is_file(), "missing {}", path.display());
        }

        let read = |name: &str| {
            fs::read_to_string(output_dir.join(format!("{name}.1")))
                .expect("manual page should be readable")
        };
        let index = read("ccp-index");
        assert!(index.contains(".TH ccp-index 1"));
        assert!(index.contains("Create, update, or inspect a local code index"));
        assert!(index.contains("\\-\\-rebuild"));
        assert!(index.contains("\\-\\-embeddings"));
        let search = read("ccp-search");
        assert!(search.contains(".TH ccp-search 1"));
        assert!(search.contains("Search the local code index (hybrid by default)"));
        assert!(search.contains("\\-\\-lexical\\-only"));
        assert!(search.contains("\\-\\-json"));
        let explain = read("ccp-explain");
        assert!(explain.contains(".TH ccp-explain 1"));
        assert!(explain
            .contains("Explain code using hybrid retrieval and an explicitly configured LLM"));
        assert!(explain.contains("\\-\\-allow\\-remote"));
        let clean = read("ccp-clean");
        assert!(clean.contains(".TH ccp-clean 1"));
        assert!(clean.contains("Remove generated build artifacts"));
        assert!(clean.contains("\\-\\-lang"));
        assert!(clean.contains("\\-\\-dry\\-run"));
        let combined = read("ccp");
        assert!(combined.contains(".TH ccp 1"));
        assert!(combined.contains(".SH SUBCOMMAND MANUAL: ccp-search"));
        assert!(combined.contains(".SH SUBCOMMAND MANUAL: ccp-clean"));
        assert!(combined.contains("Search the local code index (hybrid by default)"));

        fs::remove_dir_all(&output_dir).expect("temporary output should be removed");
    }
}

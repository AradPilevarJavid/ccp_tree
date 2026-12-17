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

  ccp create ./new-project --template rust
      Create a project from a built-in template.

  ccp generate ./new-project --input project.tree
      Create files from a .tree definition.

  ccp index ./my-project
      Build a local index.

  ccp search "request validation" --root ./my-project --lexical-only
      Search without an embedding model or ONNX Runtime.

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
  ccp-index(1), ccp-search(1), ccp-explain(1), ccp-generate(1),
  ccp-create(1), ccp-reverse(1), ccp-templates(1), ccp-launcher(1), ccp-update(1)"#;

fn command_notes(name: &str) -> Option<&'static str> {
    match name {
        "index" => Some(
            "The index is stored under the user cache unless --index-dir or index_dir in .ccprc is set. Local configuration comes from ROOT. Unchanged source is reused unless --rebuild is set. Retry after other writers finish. For a corrupt or incompatible index, preserve it and rebuild in a fresh --index-dir.\n\nWith --embeddings or --reembed, supply the provisioned local model and --runtime; the lexical update commits first. Indexing never contacts an LLM or downloads models.",
        ),
        "search" => Some(
            "Use the same repository and --index-dir as index. Search reads stored source; reindex to pick up changes. Hybrid is the default. Run index --embeddings and supply --runtime before hybrid or semantic search. Use --lexical-only to search without either. Search does not contact an LLM or download models.\n\n--json emits an object with schema_version (1), mode (lexical, semantic, or hybrid), and results in ranked order. Hits include path, start_line, end_line, symbol_kind, symbol, rank, score, lexical_rank, and semantic_rank. Lines and ranks are one-based; end_line is inclusive. Missing symbols or channel ranks are null. Score is negated BM25, cosine similarity, or RRF respectively.",
        ),
        "explain" => Some(
            "This command requires a provisioned local embedding model and an index built with index --embeddings. It retrieves bounded evidence through hybrid search. Ollama uses a trusted loopback daemon with an installed model and cloud features disabled. The OpenAI-compatible adapter requires an HTTPS endpoint, a key in the selected environment variable, and --allow-remote on each invocation. It lists the destination, ranges, and estimated size before sending the question and selected code. Never put a key in .ccprc.\n\nLocal .ccprc is read from --root. Set reusable provider options under [llm]; explicit command options override global configuration, which overrides local configuration. Citations refer to indexed ranges. Check the cited code before relying on model prose.",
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
        for name in ["index", "search", "explain", "update"] {
            assert!(output.contains(&format!(".SH SUBCOMMAND MANUAL: ccp-{name}")));
        }
        assert!(output.contains("Create files and directories from an indented .tree definition"));
    }
}

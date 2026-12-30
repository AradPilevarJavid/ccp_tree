use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "ccp")]
#[command(version)]
#[command(about = "Snapshot, scaffold, and search projects")]
#[command(long_about = "\
Create AI-friendly project snapshots, inspect directory structures, produce \
reusable .tree blueprints, scaffold projects, and search a local code index.")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Root directory to scan (defaults to current directory)
    #[arg(default_value = ".")]
    pub root: PathBuf,

    /// Write output to this file instead of stdout
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Copy the result to the system clipboard (requires the 'clipboard' feature)
    #[cfg(feature = "clipboard")]
    #[arg(long, short = 'c', conflicts_with = "no_clipboard")]
    pub clipboard: bool,

    /// Do not copy to the clipboard, overriding .ccprc
    #[cfg(feature = "clipboard")]
    #[arg(long)]
    pub no_clipboard: bool,

    /// Include hidden files and directories (those starting with a dot)
    #[arg(long)]
    pub include_hidden: bool,

    /// Do not respect .gitignore / .ignore files
    #[arg(long)]
    pub no_ignore: bool,

    /// Include generated/cache folders that are skipped by default
    #[arg(short = 'a', long = "all")]
    pub all: bool,

    /// Include only files with this extension
    #[arg(long)]
    pub file_type: Option<String>,

    /// Glob patterns to exclude (can be repeated)
    #[arg(short = 'e', long = "exclude")]
    pub exclude: Vec<String>,

    /// Maximum file size in bytes (larger files are skipped)
    #[arg(long, default_value = "1048576")]
    pub max_size: u64,

    /// Limit the number of characters read from each file (for AI context windows)
    #[arg(long)]
    pub max_chars: Option<u64>,

    /// Include only the first number of lines from each file
    #[arg(long, conflicts_with = "tail")]
    pub head: Option<usize>,

    /// Include only the last number of lines from each file
    #[arg(long, conflicts_with = "head")]
    pub tail: Option<usize>,

    /// Apply character limits from the end of each file
    #[arg(short = 'r')]
    pub from_end: bool,

    /// Count o200k_base tokens and exit
    #[arg(short = 't', long = "tokens")]
    pub tokens: bool,

    /// Output only the number of lines of code and exit; with -v, show lines per language
    #[arg(short = 'l', long = "lines")]
    pub lines: bool,

    /// Omit file contents from reverse .tree output
    #[arg(long)]
    pub no_content: bool,

    /// Output only the project structure, without file contents
    #[arg(long, short = 's')]
    pub structure: bool,

    /// Output a reusable .tree definition instead of Markdown
    #[arg(long)]
    pub reverse: bool,

    /// Output raw concatenated file contents (no Markdown, no tree)
    #[arg(long)]
    pub raw: bool,

    /// Output a structured XML snapshot instead of Markdown
    #[arg(long, conflicts_with_all = ["raw", "reverse", "structure", "json"])]
    pub xml: bool,

    /// Output a structured JSON snapshot instead of Markdown
    #[arg(long, conflicts_with_all = ["raw", "reverse", "structure", "xml"])]
    pub json: bool,

    /// Preview filesystem operations or scan output only
    #[arg(long)]
    pub dry_run: bool,

    /// Print more progress details
    #[arg(long, short, hide = true)]
    pub verbose: bool,

    /// Suppress non-essential messages
    #[arg(long, short)]
    pub quiet: bool,

    /// Analyze exported file contents for potential credentials
    #[arg(long)]
    pub security_scan: bool,
}

#[derive(Subcommand)]
pub enum Command {
    /// Set up local Ollama automatically or configure providers and search manually
    Setup(SetupCommand),
    /// Diagnose provider and local search readiness without changing files
    Doctor(DoctorCommand),
    /// Serve project context to a local MCP client over stdio
    Mcp(McpCommand),
    /// Create, update, or inspect a local code index
    Index(IndexCommand),
    /// Search the local code index (hybrid by default)
    Search(SearchCommand),
    /// Explain code using hybrid retrieval and an explicitly configured LLM
    Explain(ExplainCommand),
    /// Install the latest version from crates.io
    Update,
    /// Create a desktop launcher that runs `ccp -c` for its folder
    Launcher(LauncherCommand),
    /// Create files and directories from an indented .tree definition
    Generate(GenerateCommand),
    /// Alias for generate
    Create(GenerateCommand),
    /// Output a reusable .tree definition for a directory
    Reverse(ReverseCommand),
    /// Edit a .tree blueprint in a private workspace using a Linux file manager
    Edit(EditCommand),
    /// List built-in and custom .tree templates
    Templates(TemplatesCommand),
    /// Remove generated build artifacts with ecosystem-aware safety checks
    Clean(CleanCommand),
}

#[derive(Parser)]
pub struct SetupCommand {
    #[command(subcommand)]
    pub action: Option<SetupAction>,
}

#[derive(Subcommand)]
pub enum SetupAction {
    /// Configure a local or hosted LLM provider
    Llm,
    /// Configure local semantic search paths
    Search,
}

#[derive(Parser)]
pub struct DoctorCommand {
    /// Repository to diagnose
    #[arg(default_value = ".")]
    pub root: PathBuf,
}

#[derive(Parser)]
pub struct McpCommand {
    /// Absolute path to the approved project directory
    #[arg(long)]
    pub root: PathBuf,

    /// Absolute path to an existing trusted index directory outside the project
    #[arg(long)]
    pub index_dir: Option<PathBuf>,

    /// Allow clients to create or update a policy-scoped index in the approved directory
    #[arg(long, requires = "index_dir")]
    pub allow_index: bool,

    /// Absolute path to the provisioned local embedding model directory
    #[arg(long, requires_all = ["runtime", "index_dir"])]
    pub model_dir: Option<PathBuf>,

    /// Absolute path to the provisioned ONNX Runtime library
    #[arg(long, requires_all = ["model_dir", "index_dir"])]
    pub runtime: Option<PathBuf>,
}

#[derive(Parser)]
pub struct IndexCommand {
    /// Repository directory to index
    #[arg(default_value = ".")]
    pub root: PathBuf,

    /// Show the existing index without scanning or writing
    #[arg(long, conflicts_with = "rebuild")]
    pub status: bool,

    /// Reprocess all eligible files, even if unchanged
    #[arg(long)]
    pub rebuild: bool,

    /// Directory containing per-repository index directories
    #[arg(long)]
    pub index_dir: Option<PathBuf>,

    /// Include hidden entries, subject to ignore rules
    #[arg(long)]
    pub include_hidden: bool,

    /// Glob patterns to exclude (can be repeated)
    #[arg(short, long)]
    pub exclude: Vec<String>,

    /// Maximum file size in bytes
    #[arg(long, default_value_t = crate::search::scanner::ScanOptions::default().max_size)]
    pub max_size: u64,

    /// Suppress indexing progress on stderr
    #[arg(short, long)]
    pub quiet: bool,

    /// Synchronize local embeddings after updating the lexical index
    #[arg(long, conflicts_with = "status")]
    pub embeddings: bool,

    /// Synchronize embeddings and regenerate all vectors
    #[arg(long, conflicts_with = "status")]
    pub reembed: bool,

    #[command(flatten)]
    pub model: LocalModelArgs,
}

#[derive(Parser)]
pub struct SearchCommand {
    /// Natural-language question, keywords, or double-quoted phrases
    pub query: String,

    /// Repository directory whose index to search
    #[arg(long, default_value = ".")]
    pub root: PathBuf,

    /// Maximum number of results (1–100)
    #[arg(long, default_value_t = crate::search::index::DEFAULT_SEARCH_LIMIT)]
    pub limit: usize,

    /// Restrict results to a repository-relative file or directory
    #[arg(long)]
    pub path: Option<PathBuf>,

    /// Write versioned JSON results instead of terminal output
    #[arg(long)]
    pub json: bool,

    /// Directory containing per-repository index directories
    #[arg(long)]
    pub index_dir: Option<PathBuf>,

    /// Search using full-text BM25 only, without a model
    #[arg(long, conflicts_with = "semantic_only")]
    pub lexical_only: bool,

    /// Search using local cosine similarity only
    #[arg(long)]
    pub semantic_only: bool,

    /// Adjust RRF smoothing: smaller values emphasize top ranks; larger values flatten rank differences
    #[arg(long, default_value_t = crate::search::index::DEFAULT_RRF_K, conflicts_with_all = ["lexical_only", "semantic_only"])]
    pub rrf_k: std::num::NonZeroU32,

    #[command(flatten)]
    pub model: LocalModelArgs,
}

#[derive(clap::Args, Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalModelArgs {
    /// Directory holding the pinned local model files (defaults to the user cache)
    #[arg(long)]
    pub model_dir: Option<PathBuf>,

    /// Path to the installed ONNX Runtime shared library for embeddings
    #[arg(long)]
    pub runtime: Option<PathBuf>,
}

#[derive(Parser)]
pub struct ExplainCommand {
    /// Question about indexed repository code
    pub query: String,

    /// Repository directory whose index to search
    #[arg(long, default_value = ".")]
    pub root: PathBuf,

    /// Restrict evidence to a repository-relative file or directory
    #[arg(long)]
    pub path: Option<PathBuf>,

    /// Directory containing per-repository index directories
    #[arg(long)]
    pub index_dir: Option<PathBuf>,

    /// Permit this invocation to send the question and evidence to the remote endpoint
    #[arg(long)]
    pub allow_remote: bool,

    #[command(flatten)]
    pub model: LocalModelArgs,

    #[command(flatten)]
    pub llm: LlmOptions,
}

#[derive(clap::Args, Debug, Clone, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LlmOptions {
    /// LLM provider; an explicit selection is required
    #[arg(long, value_enum)]
    pub provider: Option<crate::llm::ProviderKind>,

    /// Model name as configured by the LLM provider
    #[arg(long = "llm-model")]
    pub model: Option<String>,

    /// LLM base URL (defaults to the selected provider’s official endpoint, except custom)
    #[arg(long)]
    pub endpoint: Option<String>,

    /// Name of the environment variable holding the remote API key (provider-specific default)
    #[arg(long)]
    pub api_key_env: Option<String>,

    /// User keyring credential identifier, managed by setup
    #[arg(skip)]
    pub keyring_id: Option<String>,

    /// HTTP request timeout in seconds (default: 60)
    #[arg(long)]
    pub timeout_secs: Option<u64>,

    /// Maximum number of retrieved chunks (default: 6, maximum: 20)
    #[arg(long)]
    pub limit: Option<usize>,

    /// Estimated input token budget, including the question (default: 4096)
    #[arg(long)]
    pub context_tokens: Option<usize>,
}

#[derive(Parser)]
pub struct GenerateCommand {
    /// Target directory to create into
    #[arg(default_value = ".")]
    pub root: PathBuf,

    /// Read structure from a .tree file
    #[arg(short, long, conflicts_with_all = ["template", "inline"])]
    pub input: Option<PathBuf>,

    /// Load a .tree file from the templates directory
    #[arg(long, conflicts_with = "inline")]
    pub template: Option<String>,

    /// Directory containing .tree templates
    #[arg(long, default_value = "templates")]
    pub templates_dir: PathBuf,

    /// Inline .tree structure text
    #[arg(long)]
    pub inline: Option<String>,

    /// Overwrite existing files without prompting
    #[arg(long)]
    pub force: bool,

    /// Preview only, without writing files
    #[arg(long)]
    pub dry_run: bool,

    /// Print more progress details
    #[arg(long, short)]
    pub verbose: bool,

    /// Suppress non-essential messages and decline overwrite prompts
    #[arg(long, short)]
    pub quiet: bool,
}

#[derive(Parser)]
pub struct TemplatesCommand {
    /// Directory containing custom .tree templates
    #[arg(long, default_value = "templates")]
    pub templates_dir: PathBuf,
}

#[derive(Parser)]
pub struct CleanCommand {
    /// Project directory to clean
    #[arg(default_value = ".")]
    pub root: PathBuf,

    /// Built-in or custom ecosystem to clean (repeatable; e.g. js, rust, python)
    #[arg(long = "lang", value_name = "ECOSYSTEM", conflicts_with = "auto")]
    pub languages: Vec<String>,

    /// Detect ecosystems automatically (the default when --lang is omitted)
    #[arg(long)]
    pub auto: bool,

    /// Preview cleanup without deleting files or asking for confirmation
    #[arg(long)]
    pub dry_run: bool,

    /// Also remove ecosystem dependency directories
    #[arg(long)]
    pub deps: bool,

    /// Discover and plan nested projects under the root
    #[arg(long)]
    pub recursive: bool,

    /// Delete without asking for confirmation
    #[arg(long, short = 'y')]
    pub yes: bool,
}

#[derive(Parser)]
pub struct LauncherCommand {
    /// Directory where the launcher file is created
    #[arg(default_value = ".")]
    pub root: PathBuf,

    /// Replace an existing CCP launcher file in the target directory
    #[arg(long)]
    pub force: bool,
}

#[derive(Parser)]
pub struct EditCommand {
    /// Input .tree blueprint
    pub blueprint: PathBuf,

    /// Stage supported text so it can be edited in place
    #[arg(long, conflicts_with = "structure_only")]
    pub with_content: bool,

    /// Export the edited hierarchy without file content
    #[arg(long)]
    pub structure_only: bool,

    /// Print the workspace path without opening a file manager
    #[arg(long)]
    pub no_open: bool,
}

#[derive(Parser)]
pub struct ReverseCommand {
    /// Root directory to scan
    #[arg(default_value = ".")]
    pub root: PathBuf,

    /// Write output to this file instead of stdout
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Copy the result to the system clipboard (requires the 'clipboard' feature)
    #[cfg(feature = "clipboard")]
    #[arg(long, short = 'c', conflicts_with = "no_clipboard")]
    pub clipboard: bool,

    /// Do not copy to the clipboard, overriding .ccprc
    #[cfg(feature = "clipboard")]
    #[arg(long)]
    pub no_clipboard: bool,

    /// Include hidden files and directories
    #[arg(long)]
    pub include_hidden: bool,

    /// Do not respect .gitignore / .ignore files
    #[arg(long)]
    pub no_ignore: bool,

    /// Include generated/cache folders that are skipped by default
    #[arg(short = 'a', long = "all")]
    pub all: bool,

    /// Include only files with this extension
    #[arg(long)]
    pub file_type: Option<String>,

    /// Glob patterns to exclude (can be repeated)
    #[arg(short = 'e', long = "exclude")]
    pub exclude: Vec<String>,

    /// Maximum file size in bytes
    #[arg(long, default_value = "1048576")]
    pub max_size: u64,

    /// Limit the number of characters read from each file (for AI context windows)
    #[arg(long)]
    pub max_chars: Option<u64>,

    /// Include only the first number of lines from each file
    #[arg(long, conflicts_with = "tail")]
    pub head: Option<usize>,

    /// Include only the last number of lines from each file
    #[arg(long, conflicts_with = "head")]
    pub tail: Option<usize>,

    /// Apply character limits from the end of each file
    #[arg(short = 'r')]
    pub from_end: bool,

    /// Count o200k_base tokens and exit
    #[arg(short = 't', long = "tokens")]
    pub tokens: bool,

    /// Omit file contents
    #[arg(long)]
    pub no_content: bool,

    /// Preview tree in color before emitting .tree output
    #[arg(long)]
    pub dry_run: bool,

    /// Print more progress details
    #[arg(long, short)]
    pub verbose: bool,

    /// Suppress non-essential messages
    #[arg(long, short)]
    pub quiet: bool,

    /// Analyze exported file contents for potential credentials
    #[arg(long)]
    pub security_scan: bool,
}

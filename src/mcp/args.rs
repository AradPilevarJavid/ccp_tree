use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub(super) struct Filters {
    /// Include hidden paths that the workspace policy permits.
    pub include_hidden: bool,
    /// Additional exclusion globs. At most eight, each at most 256 bytes.
    pub exclude: Vec<String>,
    /// Restrict to a single file extension.
    pub file_type: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Structure {
    /// Root-relative directory. Omit for the project root.
    pub directory: Option<String>,
    /// Maximum relative directory depth. Defaults to 4.
    #[schemars(range(min = 1, max = 64))]
    pub depth: Option<usize>,
    /// Exclusive path cursor returned by the previous page.
    pub cursor: Option<String>,
    /// Optional repository filters.
    #[serde(default)]
    pub filters: Filters,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Stats {
    /// Include an estimate for the rendered Markdown snapshot.
    #[serde(default)]
    pub include_tokens: bool,
    /// Optional repository filters.
    #[serde(default)]
    pub filters: Filters,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ReadFile {
    /// Root-relative file path using forward slashes.
    pub path: String,
    /// First line, inclusive and one-based. Defaults to 1.
    #[schemars(range(min = 1))]
    pub start_line: Option<usize>,
    /// Last line, inclusive. Defaults to at most 100 lines from the start.
    #[schemars(range(min = 1))]
    pub end_line: Option<usize>,
    /// Optional repository filters. Hidden files require include_hidden.
    #[serde(default)]
    pub filters: Filters,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum Format {
    Markdown,
    Xml,
    Json,
    Tree,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Capture {
    /// Snapshot output format.
    pub format: Format,
    /// Maximum bytes of output. Defaults to 2 MiB.
    #[schemars(range(min = 1, max = 2097152))]
    pub max_bytes: Option<usize>,
    /// Optional repository filters.
    #[serde(default)]
    pub filters: Filters,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Reverse {
    /// Include eligible file contents in the blueprint. Defaults to false.
    #[serde(default)]
    pub include_content: bool,
    /// Optional repository filters.
    #[serde(default)]
    pub filters: Filters,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ReadArtifact {
    /// Session-scoped artifact ID provided by snapshot or reverse_tree.
    pub artifact_id: String,
    /// Zero-based UTF-8 byte offset. Defaults to 0 when no line is supplied.
    pub offset: Option<usize>,
    /// First line, one-based. Mutually exclusive with offset.
    #[schemars(range(min = 1))]
    pub start_line: Option<usize>,
    /// Maximum lines per page in line mode. Defaults to 100.
    #[schemars(range(min = 1, max = 100))]
    pub line_count: Option<usize>,
    /// Maximum output bytes per page. Defaults to 8192.
    #[schemars(range(min = 4, max = 8192))]
    pub max_bytes: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct SearchArtifact {
    /// Session-scoped artifact ID provided by snapshot or reverse_tree.
    pub artifact_id: String,
    /// Case-sensitive literal to match within a line, up to 256 bytes.
    pub literal: String,
    /// First line to search, one-based. Defaults to 1.
    #[schemars(range(min = 1))]
    pub start_line: Option<usize>,
    /// Neighboring lines on each side of a result. Defaults to 0.
    #[schemars(range(max = 2))]
    pub context: Option<usize>,
    /// Maximum matching lines per page. Defaults to 10.
    #[schemars(range(min = 1, max = 10))]
    pub limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Validate {
    /// Blueprint source text, up to 64 KiB.
    pub text: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Empty {}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Index {
    /// Also generate embeddings using the provisioned model and runtime.
    #[serde(default)]
    pub embeddings: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Search {
    /// Search query, up to 4096 bytes.
    pub query: String,
    /// Root-relative file or directory filter.
    pub path: Option<String>,
    /// Maximum number of ranked hits. Defaults to 5.
    #[schemars(range(min = 1, max = 10))]
    pub limit: Option<usize>,
}

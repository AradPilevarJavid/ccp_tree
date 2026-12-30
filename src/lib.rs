pub mod clean;
pub mod cli;
pub mod config;
#[cfg(target_os = "linux")]
pub mod edit;
pub mod exclude;
pub mod explain;
pub mod file;
pub mod git;
pub mod launcher;
pub mod llm;
#[cfg(all(feature = "mcp", unix))]
pub mod mcp;
pub mod parser;
pub mod render;
pub mod scaffold;
pub mod search;
pub mod secret;
pub mod services;
pub mod stats;
pub mod template;
pub mod tree;
pub mod update;

#[cfg(feature = "clipboard")]
pub mod clipboard;

#[cfg(feature = "clipboard")]
pub use clipboard::set_clipboard;
pub use config::{apply_config, load_config_files, load_default_config, Config, CONFIG_FILE_NAME};
pub use exclude::{
    is_useless_dir, is_useless_dir_name, load_default_exclude_patterns, load_ignore_patterns,
    should_exclude, ExcludePattern, DEFAULT_EXCLUDES,
};
pub use file::{
    file_content, file_content_with_options, inspect_file, inspect_file_with_options,
    read_file_text, read_file_text_with_options, ContentOptions, FileInspectionCache, FileMetadata,
    FileText, InspectedFile, MimeDetection,
};
pub use git::{detect_git_metadata, GitMetadata};
pub use launcher::{create_launcher, LAUNCHER_FILE_NAME};
pub use parser::{nodes_to_entries, parse_tree_definition, TreeNode};
pub use render::{
    fmt_colored_tree, render_json, render_json_with_cache, render_json_with_options,
    render_json_with_options_and_tokens, render_markdown, render_markdown_with_cache,
    render_markdown_with_options, render_markdown_with_options_and_tokens, render_raw,
    render_raw_with_cache, render_raw_with_options, render_structure, render_structure_with_cache,
    render_structure_with_options, render_structure_with_options_and_tokens,
    render_tree_definition, render_tree_definition_with_cache, render_tree_definition_with_options,
    render_xml, render_xml_with_cache, render_xml_with_options, render_xml_with_options_and_tokens,
};
pub use scaffold::{create_tree, GenerateEvent, GenerateOptions};
pub use secret::{scan_snapshot_for_secrets, scan_snapshot_for_secrets_with_cache, SecretFinding};
pub use stats::{
    compute_language_line_stats, compute_language_line_stats_with_cache, compute_stats,
    compute_stats_with_cache, compute_stats_with_options, estimate_tokens, format_count,
    language_name, LanguageLineCount, ProjectStats,
};
pub use template::{list_templates, load_template, AvailableTemplate, TemplateSource};
pub use tree::{
    collect_files, fmt_tree, insert_entry, normalize_file_type, snapshot, Entry, Snapshot,
    WalkOptions,
};

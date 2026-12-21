//! Tree-sitter grammar selection and parsing of UTF-8 source.

use super::scanner::{canonical_repository_root, check_path, FileInventory, ScanOptions};
use anyhow::{ensure, Context, Result};
use ring::digest::{digest, SHA256};
use std::fs::{self, File};
use std::io::Read;
use std::ops::Range;
use std::path::{Component, Path};
use tree_sitter::{Node, Parser, Tree};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Rust,
    Python,
    TypeScript,
    Tsx,
    JavaScript,
    Jsx,
}

impl Language {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "rs" => Some(Self::Rust),
            "py" | "pyi" => Some(Self::Python),
            "ts" => Some(Self::TypeScript),
            "tsx" => Some(Self::Tsx),
            "js" | "mjs" | "cjs" => Some(Self::JavaScript),
            "jsx" => Some(Self::Jsx),
            _ => None,
        }
    }

    fn grammar(self) -> tree_sitter::Language {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::JavaScript | Self::Jsx => tree_sitter_javascript::LANGUAGE.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyntaxIssueKind {
    Unexpected,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxIssue {
    pub kind: SyntaxIssueKind,
    pub bytes: Range<usize>,
    /// One-based line where Tree-sitter reported the issue.
    pub line: usize,
    pub node_kind: String,
}

/// Fatal parser and source-loading failures are returned separately as errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseStatus {
    Parsed,
    Recovered(Vec<SyntaxIssue>),
    Unsupported,
}

#[derive(Debug)]
pub struct ParsedSource<'source> {
    pub(super) path: &'source Path,
    pub(super) source: &'source str,
    pub(super) language: Option<Language>,
    pub(super) status: ParseStatus,
    pub(super) tree: Option<Tree>,
}

impl ParsedSource<'_> {
    pub fn status(&self) -> &ParseStatus {
        &self.status
    }

    pub fn language(&self) -> Option<Language> {
        self.language
    }

    pub fn tree(&self) -> Option<&Tree> {
        self.tree.as_ref()
    }
}

/// Reuse one parser across multiple files without retaining their source.
pub struct SourceParser {
    parser: Parser,
    language: Option<Language>,
}

impl Default for SourceParser {
    fn default() -> Self {
        Self::new()
    }
}

impl SourceParser {
    pub fn new() -> Self {
        Self {
            parser: Parser::new(),
            language: None,
        }
    }

    /// Parse in-memory source with a repository-relative path used for language detection.
    pub fn parse<'source>(
        &mut self,
        path: &'source Path,
        source: &'source str,
    ) -> Result<ParsedSource<'source>> {
        ensure!(
            is_relative_file(path),
            "Expected a repository-relative file path"
        );
        let Some(language) = Language::from_path(path) else {
            return Ok(ParsedSource {
                path,
                source,
                language: None,
                status: ParseStatus::Unsupported,
                tree: None,
            });
        };
        ensure!(
            u32::try_from(source.len()).is_ok(),
            "Source exceeds Tree-sitter's byte limit: {}",
            path.display()
        );
        if self.language != Some(language) {
            self.parser
                .set_language(&language.grammar())
                .with_context(|| format!("Load Tree-sitter grammar for {language:?}"))?;
            self.language = Some(language);
        }
        let tree = self
            .parser
            .parse(source, None)
            .with_context(|| format!("Tree-sitter returned no tree for {}", path.display()))?;
        let root = tree.root_node();
        let status = if root.has_error() {
            ParseStatus::Recovered(
                preorder(root)
                    .filter_map(|(node, _)| {
                        let kind = if node.is_missing() {
                            SyntaxIssueKind::Missing
                        } else if node.is_error() {
                            SyntaxIssueKind::Unexpected
                        } else {
                            return None;
                        };
                        Some(SyntaxIssue {
                            kind,
                            bytes: node.byte_range(),
                            line: node.start_position().row + 1,
                            node_kind: node.kind().to_owned(),
                        })
                    })
                    .collect(),
            )
        } else {
            ParseStatus::Parsed
        };
        Ok(ParsedSource {
            path,
            source,
            language: Some(language),
            status,
            tree: Some(tree),
        })
    }
}

/// Load one inventoried file under the original scan policy. Rescan on a stale
/// inventory error. Hash validation applies to the exact bytes returned here.
/// As with the scanner, pathname checks assume paths are not being adversarially replaced.
pub fn read_inventory_source(
    root: &Path,
    path: &Path,
    inventory: &FileInventory,
    scan_options: &ScanOptions,
) -> Result<String> {
    ensure!(
        is_relative_file(path),
        "Expected a repository-relative file path"
    );
    let record = inventory
        .get(path)
        .with_context(|| format!("File is not in the inventory: {}", path.display()))?;
    ensure!(
        record.size_bytes <= scan_options.max_size,
        "File exceeds the configured scan size limit: {}",
        path.display()
    );
    let full_path = canonical_repository_root(root)?.join(path);
    check_path(&full_path).with_context(|| {
        format!(
            "Verify inventoried path {}; rescan the repository",
            path.display()
        )
    })?;
    let metadata = fs::symlink_metadata(&full_path).with_context(|| {
        format!(
            "Inspect inventoried file {}; rescan the repository",
            path.display()
        )
    })?;
    ensure!(
        metadata.is_file() && metadata.len() == record.size_bytes,
        "Stale inventory for {}; rescan the repository",
        path.display()
    );
    let mut bytes = Vec::new();
    File::open(&full_path)
        .with_context(|| format!("Open {}", path.display()))?
        .take(record.size_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .with_context(|| format!("Read {}", path.display()))?;
    ensure!(
        bytes.len() as u64 == record.size_bytes
            && digest(&SHA256, &bytes).as_ref() == record.content_hash,
        "Stale inventory for {}; rescan the repository",
        path.display()
    );
    String::from_utf8(bytes).with_context(|| format!("Invalid UTF-8 in {}", path.display()))
}

fn is_relative_file(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

pub(super) fn preorder(root: Node<'_>) -> impl Iterator<Item = (Node<'_>, usize)> {
    let mut cursor = root.walk();
    let mut depth = 0;
    let mut next = Some((root, depth));
    std::iter::from_fn(move || {
        let current = next.take()?;
        if cursor.goto_first_child() {
            depth += 1;
            next = Some((cursor.node(), depth));
        } else {
            while depth > 0 {
                if cursor.goto_next_sibling() {
                    next = Some((cursor.node(), depth));
                    break;
                }
                cursor.goto_parent();
                depth -= 1;
            }
        }
        Some(current)
    })
}

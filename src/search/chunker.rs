//! Extract declarations and exact source ranges from parsed files.

use super::parser::{
    preorder, read_inventory_source, Language, ParseStatus, ParsedSource, SourceParser,
};
use super::scanner::{FileInventory, ScanOptions};
use anyhow::{ensure, Result};
use ring::digest::{self, SHA256};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use tree_sitter::Node;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkOptions {
    max_bytes: usize,
}

impl ChunkOptions {
    /// Set an inclusive byte limit. At least four bytes fit any UTF-8 scalar.
    pub fn new(max_bytes: usize) -> Result<Self> {
        ensure!(max_bytes >= 4, "Chunk byte limit must be at least four");
        Ok(Self { max_bytes })
    }

    pub fn max_bytes(self) -> usize {
        self.max_bytes
    }
}

impl Default for ChunkOptions {
    fn default() -> Self {
        Self { max_bytes: 4096 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    File,
    Function,
    Method,
    Class,
    Struct,
    Enum,
    Trait,
    Impl,
    Interface,
    Module,
    TypeAlias,
    Constant,
    Static,
    Variable,
    Macro,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRange {
    /// Zero-based half-open byte range within the original UTF-8 file.
    pub bytes: Range<usize>,
    /// One-based line containing the first byte.
    pub start_line: usize,
    /// One-based line containing the last included byte.
    pub end_line: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeChunk {
    /// SHA-256 over a version tag, native path, byte range, and content digest.
    pub id: [u8; 32],
    pub file_path: PathBuf,
    pub language: Option<Language>,
    pub symbol_kind: SymbolKind,
    pub symbol_name: Option<String>,
    pub qualified_name: Option<String>,
    /// Qualified name of the closest enclosing extracted declaration.
    pub parent_symbol: Option<String>,
    pub is_async: bool,
    pub range: SourceRange,
    /// Spans of attached documentation within this chunk, in source order.
    pub documentation: Vec<SourceRange>,
    pub content: String,
    pub content_hash: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkedFile {
    pub status: ParseStatus,
    pub chunks: Vec<CodeChunk>,
}

/// Load, verify, and chunk one file from an inventory produced by the scanner.
pub fn chunk_inventory_file(
    parser: &mut SourceParser,
    root: &Path,
    path: &Path,
    inventory: &FileInventory,
    scan_options: &ScanOptions,
    options: ChunkOptions,
) -> Result<ChunkedFile> {
    let source = read_inventory_source(root, path, inventory, scan_options)?;
    Ok(chunk_parsed(parser.parse(path, &source)?, options))
}

/// Return chunks in byte order. Nested symbols may overlap their containers.
/// If spans coincide exactly, the innermost declaration takes precedence.
pub fn chunk_parsed(parsed: ParsedSource<'_>, options: ChunkOptions) -> ChunkedFile {
    let source = parsed.source;
    let mut drafts = BTreeMap::new();
    if let (Some(tree), Some(language)) = (parsed.tree(), parsed.language()) {
        extract_declarations(source, tree.root_node(), language, options, &mut drafts);
    }
    if drafts.is_empty() {
        add_fallback(source, 0..source.len(), options, &mut drafts);
    } else if matches!(parsed.status(), ParseStatus::Recovered(_)) {
        let mut covered_end = 0;
        let mut gaps = Vec::new();
        for &(start, end) in drafts.keys() {
            if start > covered_end {
                gaps.push(covered_end..start);
            }
            covered_end = covered_end.max(end);
        }
        gaps.push(covered_end..source.len());
        for gap in gaps {
            if !source[gap.clone()].trim().is_empty() {
                add_fallback(source, gap, options, &mut drafts);
            }
        }
    }

    let lines = LineMap::new(source);
    let chunks = drafts
        .into_iter()
        .map(|((start, end), draft)| {
            let content = source[start..end].to_owned();
            let content_hash = sha256(content.as_bytes());
            let (kind, name, qualified, parent, is_async, documentation) = match draft {
                Some(symbol) => (
                    symbol.kind,
                    Some(symbol.name.clone()),
                    Some(symbol.qualified.clone()),
                    symbol.parent.clone(),
                    symbol.is_async,
                    symbol
                        .documentation
                        .iter()
                        .filter_map(|doc| {
                            let intersection = doc.start.max(start)..doc.end.min(end);
                            (!intersection.is_empty()).then(|| lines.range(intersection))
                        })
                        .collect(),
                ),
                None => (SymbolKind::File, None, None, None, false, Vec::new()),
            };
            CodeChunk {
                id: chunk_id(parsed.path, start..end, &content_hash),
                file_path: parsed.path.to_owned(),
                language: parsed.language,
                symbol_kind: kind,
                symbol_name: name,
                qualified_name: qualified,
                parent_symbol: parent,
                is_async,
                range: lines.range(start..end),
                documentation,
                content,
                content_hash,
            }
        })
        .collect();
    ChunkedFile {
        status: parsed.status,
        chunks,
    }
}

#[derive(Debug)]
struct Symbol {
    kind: SymbolKind,
    name: String,
    qualified: String,
    parent: Option<String>,
    is_async: bool,
    documentation: Vec<Range<usize>>,
}

type Drafts = BTreeMap<(usize, usize), Option<std::rc::Rc<Symbol>>>;

fn extract_declarations(
    source: &str,
    root: Node<'_>,
    language: Language,
    options: ChunkOptions,
    drafts: &mut Drafts,
) {
    use std::rc::Rc;

    let mut scopes: Vec<(usize, Rc<Symbol>)> = Vec::new();
    for (node, depth) in preorder(root) {
        while scopes
            .last()
            .is_some_and(|(scope_depth, _)| *scope_depth >= depth)
        {
            scopes.pop();
        }
        if !node.is_named() || node.is_missing() {
            continue;
        }
        let parent = scopes.last().map(|(_, symbol)| symbol.as_ref());
        let declaration = match language {
            Language::Rust => rust_declaration(node, parent, source),
            Language::Python => python_declaration(node, parent, source),
            _ => ecmascript_declaration(node, parent, source),
        };
        let Some(declaration) = declaration else {
            continue;
        };
        let qualified = parent.map_or_else(
            || declaration.name.clone(),
            |parent| {
                format!(
                    "{}{}{}",
                    parent.qualified,
                    if language == Language::Rust {
                        "::"
                    } else {
                        "."
                    },
                    declaration.name
                )
            },
        );
        let (range, documentation) = declaration.source_span(language, source);
        let symbol = Rc::new(Symbol {
            kind: declaration.kind,
            name: declaration.name,
            qualified,
            parent: parent.map(|symbol| symbol.qualified.clone()),
            is_async: declaration.is_async,
            documentation,
        });
        let cuts = if range.len() > options.max_bytes {
            SplitPoints::from_declaration(declaration.syntax)
        } else {
            SplitPoints::default()
        };
        for piece in split_ranges(source, range, &cuts, options.max_bytes) {
            drafts.insert((piece.start, piece.end), Some(Rc::clone(&symbol)));
        }
        scopes.push((depth, symbol));
    }
}

struct Declaration<'tree> {
    name: String,
    kind: SymbolKind,
    syntax: Node<'tree>,
    span: Node<'tree>,
    is_async: bool,
}

impl<'tree> Declaration<'tree> {
    fn named(node: Node<'tree>, kind: SymbolKind, source: &str) -> Option<Self> {
        let name = field_text(node, "name", source)?.to_owned();
        Some(Self {
            name,
            kind,
            syntax: node,
            span: node,
            is_async: has_token(node, "async"),
        })
    }

    fn source_span(&self, language: Language, source: &str) -> (Range<usize>, Vec<Range<usize>>) {
        let mut range = self.span.byte_range();
        let mut docs = Vec::new();
        if language == Language::Python {
            if let Some(docstring) = python_docstring(self.syntax, source) {
                docs.push(docstring.byte_range());
            }
            return (range, docs);
        }
        let mut previous = self.span.prev_named_sibling();
        while let Some(node) = previous {
            let text = &source[node.byte_range()];
            let gap_start = node.start_byte() + text.trim_end_matches(['\r', '\n']).len();
            let gap = &source[gap_start..range.start];
            if gap.bytes().filter(|byte| *byte == b'\n').count() > 1
                || !gap.chars().all(char::is_whitespace)
                || !starts_on_own_line(source, node.start_byte())
            {
                break;
            }
            let is_doc = match (language, node.kind()) {
                (Language::Rust, "line_comment") => {
                    text.starts_with("///") && !text.starts_with("////")
                }
                (Language::Rust, "block_comment") => {
                    text.starts_with("/**") && !text.starts_with("/***")
                }
                (_, "comment") if language != Language::Rust => {
                    text.starts_with("/**") && !text.starts_with("/***")
                }
                _ => false,
            };
            if is_doc {
                docs.push(node.byte_range());
            } else if !(language == Language::Rust && node.kind() == "attribute_item") {
                break;
            }
            range.start = node.start_byte();
            previous = node.prev_named_sibling();
        }
        docs.reverse();
        (range, docs)
    }
}

fn rust_declaration<'tree>(
    node: Node<'tree>,
    parent: Option<&Symbol>,
    source: &str,
) -> Option<Declaration<'tree>> {
    use SymbolKind::*;
    let kind = match node.kind() {
        "function_item" | "function_signature_item"
            if parent.is_some_and(|symbol| matches!(symbol.kind, Impl | Trait)) =>
        {
            Method
        }
        "function_item" | "function_signature_item" => Function,
        "struct_item" => Struct,
        "enum_item" => Enum,
        "trait_item" => Trait,
        "mod_item" => Module,
        "type_item" | "associated_type" => TypeAlias,
        "const_item" => Constant,
        "static_item" => Static,
        "macro_definition" => Macro,
        "impl_item" => {
            let target = field_text(node, "type", source)?;
            let name = match field_text(node, "trait", source) {
                Some(trait_name) => format!("{target} as {trait_name}"),
                None => target.to_owned(),
            };
            return Some(Declaration {
                name,
                kind: Impl,
                syntax: node,
                span: node,
                is_async: false,
            });
        }
        _ => return None,
    };
    let mut declaration = Declaration::named(node, kind, source)?;
    if matches!(kind, Function | Method) {
        let mut cursor = node.walk();
        declaration.is_async = node
            .named_children(&mut cursor)
            .any(|child| child.kind() == "function_modifiers" && has_token(child, "async"));
    }
    Some(declaration)
}

fn python_declaration<'tree>(
    node: Node<'tree>,
    parent: Option<&Symbol>,
    source: &str,
) -> Option<Declaration<'tree>> {
    use SymbolKind::*;
    let kind = match node.kind() {
        "class_definition" => Class,
        "function_definition" if parent.is_some_and(|symbol| symbol.kind == Class) => Method,
        "function_definition" => Function,
        "assignment"
            if node.parent().is_some_and(|statement| {
                statement.kind() == "expression_statement"
                    && statement
                        .parent()
                        .is_some_and(|container| container.kind() == "module")
            }) =>
        {
            let name = node.child_by_field_name("left")?;
            if name.kind() != "identifier" || name.is_missing() {
                return None;
            }
            return Some(Declaration {
                name: source[name.byte_range()].to_owned(),
                kind: Variable,
                syntax: node,
                span: node,
                is_async: false,
            });
        }
        _ => return None,
    };
    let mut declaration = Declaration::named(node, kind, source)?;
    if let Some(wrapper) = node
        .parent()
        .filter(|parent| parent.kind() == "decorated_definition")
    {
        declaration.span = wrapper;
    }
    Some(declaration)
}

fn python_docstring<'tree>(node: Node<'tree>, source: &str) -> Option<Node<'tree>> {
    let body = node.child_by_field_name("body")?;
    let mut cursor = body.walk();
    let first = body
        .named_children(&mut cursor)
        .find(|child| child.kind() != "comment")?;
    if first.kind() != "expression_statement" || first.named_child_count() != 1 {
        return None;
    }
    let value = first.named_child(0)?;
    match value.kind() {
        "string" if is_python_doc_literal(value, source) => Some(value),
        "concatenated_string" => {
            let mut cursor = value.walk();
            let valid = value
                .named_children(&mut cursor)
                .all(|literal| is_python_doc_literal(literal, source));
            valid.then_some(value)
        }
        _ => None,
    }
}

fn is_python_doc_literal(node: Node<'_>, source: &str) -> bool {
    node.kind() == "string"
        && !node.has_error()
        && source[node.byte_range()]
            .chars()
            .take_while(|character| !matches!(character, '\'' | '"'))
            .all(|character| matches!(character, 'r' | 'R' | 'u' | 'U'))
}

fn ecmascript_declaration<'tree>(
    node: Node<'tree>,
    parent: Option<&Symbol>,
    source: &str,
) -> Option<Declaration<'tree>> {
    use SymbolKind::*;
    let kind = match node.kind() {
        "function_declaration" | "generator_function_declaration" | "function_signature" => {
            Function
        }
        "class_declaration" | "abstract_class_declaration" => Class,
        "method_definition" | "method_signature" | "abstract_method_signature" => Method,
        "interface_declaration" => Interface,
        "type_alias_declaration" => TypeAlias,
        "enum_declaration" => Enum,
        "internal_module" | "module" => Module,
        "variable_declarator" => return ecmascript_binding(node, parent, source),
        _ => return None,
    };
    let mut declaration = Declaration::named(node, kind, source)?;
    declaration.span = exported_span(node);
    Some(declaration)
}

fn ecmascript_binding<'tree>(
    node: Node<'tree>,
    parent: Option<&Symbol>,
    source: &str,
) -> Option<Declaration<'tree>> {
    use SymbolKind::*;
    let statement = node.parent()?;
    let value = node.child_by_field_name("value");
    let (syntax, kind) = match value {
        Some(value)
            if matches!(
                value.kind(),
                "arrow_function" | "function_expression" | "generator_function"
            ) =>
        {
            (value, Function)
        }
        Some(value) if value.kind() == "class" => (value, Class),
        _ if parent.is_none_or(|symbol| symbol.kind == Module)
            && statement.parent().is_some_and(|container| {
                matches!(
                    container.kind(),
                    "program" | "export_statement" | "ambient_declaration"
                ) || (container.kind() == "statement_block" && parent.is_some())
            }) =>
        {
            (
                node,
                if has_token(statement, "const") {
                    Constant
                } else {
                    Variable
                },
            )
        }
        _ => return None,
    };
    let name = node.child_by_field_name("name")?;
    if name.kind() != "identifier" || name.is_missing() {
        return None;
    }
    let mut cursor = statement.walk();
    let single = statement
        .named_children(&mut cursor)
        .filter(|child| child.kind() == "variable_declarator")
        .count()
        == 1;
    Some(Declaration {
        name: source[name.byte_range()].to_owned(),
        kind,
        span: if single {
            exported_span(statement)
        } else {
            node
        },
        syntax,
        is_async: has_token(syntax, "async"),
    })
}

fn exported_span(mut node: Node<'_>) -> Node<'_> {
    while let Some(wrapper) = node
        .parent()
        .filter(|parent| matches!(parent.kind(), "export_statement" | "ambient_declaration"))
    {
        node = wrapper;
    }
    node
}

fn field_text<'source>(node: Node<'_>, field: &str, source: &'source str) -> Option<&'source str> {
    let child = node.child_by_field_name(field)?;
    (!child.is_missing() && !child.has_error() && child.start_byte() < child.end_byte())
        .then(|| &source[child.byte_range()])
}

fn has_token(node: Node<'_>, kind: &str) -> bool {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .any(|child| child.kind() == kind && !child.is_missing());
    found
}

fn starts_on_own_line(source: &str, offset: usize) -> bool {
    source[..offset]
        .rsplit('\n')
        .next()
        .is_some_and(|prefix| prefix.trim().is_empty())
}

#[derive(Default)]
struct SplitPoints {
    statements: Vec<usize>,
    nested: Vec<usize>,
}

impl SplitPoints {
    fn from_declaration(node: Node<'_>) -> Self {
        let mut points = Self::default();
        if let Some(body) = node.child_by_field_name("body") {
            let mut cursor = body.walk();
            points.statements.extend(
                body.named_children(&mut cursor)
                    .filter(|child| !child.is_missing())
                    .map(|child| child.end_byte()),
            );
        }
        points.nested.extend(
            preorder(node)
                .filter(|(child, depth)| {
                    *depth > 0 && child.is_named() && child.child_count() > 0 && !child.is_missing()
                })
                .map(|(child, _)| child.end_byte()),
        );
        points.nested.sort_unstable();
        points.nested.dedup();
        points
    }
}

fn split_ranges<'source>(
    source: &'source str,
    range: Range<usize>,
    points: &'source SplitPoints,
    limit: usize,
) -> impl Iterator<Item = Range<usize>> + 'source {
    let mut start = range.start;
    std::iter::from_fn(move || {
        if start >= range.end {
            return None;
        }
        let target = start.saturating_add(limit).min(range.end);
        let end = if target == range.end {
            target
        } else {
            let mut safe_end = target;
            while !source.is_char_boundary(safe_end) {
                safe_end -= 1;
            }
            let best = |offsets: &[usize], earliest| {
                let count = offsets.partition_point(|&offset| offset <= safe_end);
                count
                    .checked_sub(1)
                    .map(|index| offsets[index])
                    .filter(|&offset| offset > earliest)
            };
            best(&points.statements, start)
                .or_else(|| best(&points.nested, start + limit / 2))
                .or_else(|| {
                    source[start..safe_end]
                        .rfind('\n')
                        .map(|offset| start + offset + 1)
                })
                .unwrap_or(safe_end)
        };
        let piece = start..end;
        start = end;
        Some(piece)
    })
}

fn add_fallback(source: &str, range: Range<usize>, options: ChunkOptions, drafts: &mut Drafts) {
    for piece in split_ranges(source, range, &SplitPoints::default(), options.max_bytes) {
        drafts.insert((piece.start, piece.end), None);
    }
}

struct LineMap(Vec<usize>);

impl LineMap {
    fn new(source: &str) -> Self {
        Self(
            std::iter::once(0)
                .chain(source.match_indices('\n').map(|(offset, _)| offset + 1))
                .collect(),
        )
    }

    fn range(&self, bytes: Range<usize>) -> SourceRange {
        SourceRange {
            start_line: self.0.partition_point(|&offset| offset <= bytes.start),
            end_line: self.0.partition_point(|&offset| offset < bytes.end),
            bytes,
        }
    }
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hash = [0; 32];
    hash.copy_from_slice(digest::digest(&SHA256, bytes).as_ref());
    hash
}

fn chunk_id(path: &Path, range: Range<usize>, content_hash: &[u8; 32]) -> [u8; 32] {
    let mut hash = digest::Context::new(&SHA256);
    let path = path.as_os_str().as_encoded_bytes();
    hash.update(b"ccp-code-chunk-v1\0");
    hash.update(&(path.len() as u64).to_le_bytes());
    hash.update(path);
    hash.update(&(range.start as u64).to_le_bytes());
    hash.update(&(range.end as u64).to_le_bytes());
    hash.update(content_hash);
    let mut id = [0; 32];
    id.copy_from_slice(hash.finish().as_ref());
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coincident_container_piece_keeps_child_symbol() {
        let source = "class C{first(){}second(){}third(){}}";
        let path = Path::new("methods.js");
        let parsed = SourceParser::new().parse(path, source).unwrap();
        let result = chunk_parsed(parsed, ChunkOptions::new(17).unwrap());
        assert_eq!(result.status, ParseStatus::Parsed);

        let chunks: Vec<_> = result
            .chunks
            .iter()
            .filter(|chunk| chunk.content == "second(){}")
            .collect();
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].qualified_name.as_deref(), Some("C.second"));
        assert_eq!(chunks[0].parent_symbol.as_deref(), Some("C"));
    }
}

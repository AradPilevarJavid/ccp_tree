use ccp_tree::search::chunker::{
    chunk_inventory_file, chunk_parsed, ChunkOptions, ChunkedFile, CodeChunk, SymbolKind,
};
use ccp_tree::search::parser::{Language, ParseStatus, SourceParser};
use ccp_tree::search::scanner::{scan_repository, ScanOptions};
use ring::digest::{digest, SHA256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

fn chunks(path: &str, source: &str, options: ChunkOptions) -> ChunkedFile {
    let parsed = SourceParser::new().parse(Path::new(path), source).unwrap();
    let result = chunk_parsed(parsed, options);
    let mut ranges = HashSet::new();
    let mut ids = HashSet::new();
    for chunk in &result.chunks {
        let range = &chunk.range.bytes;
        assert!(ranges.insert(range.clone()), "duplicate range {range:?}");
        assert!(ids.insert(chunk.id));
        assert_eq!(chunk.file_path, Path::new(path));
        assert_eq!(chunk.content, source[range.clone()]);
        assert_eq!(
            chunk.content_hash,
            digest(&SHA256, chunk.content.as_bytes()).as_ref()
        );
        assert!(!range.is_empty());
        assert!(range.len() <= options.max_bytes());
        let line = |offset| {
            source.as_bytes()[..offset]
                .iter()
                .filter(|&&byte| byte == b'\n')
                .count()
                + 1
        };
        assert_eq!(chunk.range.start_line, line(range.start));
        assert_eq!(chunk.range.end_line, line(range.end - 1));
        for doc in &chunk.documentation {
            assert!(range.start <= doc.bytes.start && doc.bytes.end <= range.end);
            assert_eq!(doc.start_line, line(doc.bytes.start));
            assert_eq!(doc.end_line, line(doc.bytes.end - 1));
        }
    }
    result
}

fn symbol<'file>(
    result: &'file ChunkedFile,
    qualified_name: &str,
    kind: SymbolKind,
    parent: Option<&str>,
) -> &'file CodeChunk {
    let matches: Vec<_> = result
        .chunks
        .iter()
        .filter(|chunk| {
            chunk.symbol_kind == kind && chunk.qualified_name.as_deref() == Some(qualified_name)
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "Expected {qualified_name} once: {:?}",
        result.chunks
    );
    let chunk = matches[0];
    assert_eq!(chunk.symbol_kind, kind);
    assert_eq!(chunk.parent_symbol.as_deref(), parent);
    chunk
}

#[test]
fn rust_extracts_items_methods_and_associated_symbols() {
    use SymbolKind::*;
    let source = r#"// Unrelated comment.
/// Opens the database.
#[inline]
pub async fn open() {}

/// This comment is detached.

pub struct Database;
enum Status { Ready }
trait Backend {
    type Output;
    fn read(&self);
}
impl Database {
    fn connect(&self) {
        fn retry() {}
    }
}
impl Backend for Database {
    type Output = Status;
    fn read(&self) {}
}
mod storage {
    mod disk {
        type Entry = u64;
        const LIMIT: u64 = 8;
        static SIZE: usize = 8;
    }
}
"#;
    let result = chunks("src/test.RS", source, ChunkOptions::default());
    assert_eq!(result.status, ParseStatus::Parsed);
    let open = symbol(&result, "open", Function, None);
    assert_eq!(open.language, Some(Language::Rust));
    assert!(open.is_async);
    assert_eq!(
        open.content,
        "/// Opens the database.\n#[inline]\npub async fn open() {}"
    );
    assert_eq!((open.range.start_line, open.range.end_line), (2, 4));
    let doc = &open.documentation[0];
    assert_eq!(
        source[doc.bytes.clone()].trim_end(),
        "/// Opens the database."
    );
    assert!(symbol(&result, "Database", Struct, None)
        .documentation
        .is_empty());
    symbol(&result, "Status", Enum, None);
    symbol(&result, "Backend", Trait, None);
    symbol(&result, "Backend::Output", TypeAlias, Some("Backend"));
    symbol(&result, "Backend::read", Method, Some("Backend"));
    let container = symbol(&result, "Database", Impl, None);
    let method = symbol(&result, "Database::connect", Method, Some("Database"));
    assert!(container.range.bytes.start < method.range.bytes.start);
    assert!(container.range.bytes.end > method.range.bytes.end);
    assert_eq!(method.symbol_name.as_deref(), Some("connect"));
    symbol(
        &result,
        "Database::connect::retry",
        Function,
        Some("Database::connect"),
    );
    symbol(
        &result,
        "Database as Backend::read",
        Method,
        Some("Database as Backend"),
    );
    symbol(&result, "storage", Module, None);
    symbol(&result, "storage::disk", Module, Some("storage"));
    symbol(
        &result,
        "storage::disk::Entry",
        TypeAlias,
        Some("storage::disk"),
    );
    symbol(
        &result,
        "storage::disk::LIMIT",
        Constant,
        Some("storage::disk"),
    );
    symbol(
        &result,
        "storage::disk::SIZE",
        Static,
        Some("storage::disk"),
    );
}

#[test]
fn python_preserves_decorators_docstrings_and_nested_scopes() {
    use SymbolKind::*;
    let source = r#"CONFIG = 42

def helper(): return 0

@expose
async def run():
    """Run the helper."""
    def nested():
        return helper()
    return nested()

class Worker:
    r"Worker documentation."
    async def work(self):
        f"Not a docstring: {1}"
        return await run()

def no_docs():
    value = 1
    "Not a docstring."
"#;
    let result = chunks("worker.py", source, ChunkOptions::default());
    assert_eq!(result.status, ParseStatus::Parsed);
    let helper = symbol(&result, "helper", Function, None);
    assert_eq!(helper.content, "def helper(): return 0");
    assert_eq!((helper.range.start_line, helper.range.end_line), (3, 3));
    symbol(&result, "CONFIG", Variable, None);
    let run = symbol(&result, "run", Function, None);
    assert!(run.is_async);
    assert!(run.content.starts_with("@expose\nasync def run():"));
    assert_eq!(
        &source[run.documentation[0].bytes.clone()],
        "\"\"\"Run the helper.\"\"\""
    );
    symbol(&result, "run.nested", Function, Some("run"));
    let class = symbol(&result, "Worker", Class, None);
    assert_eq!(
        &source[class.documentation[0].bytes.clone()],
        "r\"Worker documentation.\""
    );
    let method = symbol(&result, "Worker.work", Method, Some("Worker"));
    assert!(method.is_async && method.documentation.is_empty());
    assert!(symbol(&result, "no_docs", Function, None)
        .documentation
        .is_empty());
}

#[test]
fn typescript_extracts_typed_symbols_exports_and_jsdoc() {
    use SymbolKind::*;
    let source = r#"// An ordinary comment.
/** Public transport contract. */
export interface Transport {
  send(message: string): void;
}
type Message = string;
enum State { Ready, Offline }
export const load = async (): Promise<Message> => "ready";
export class Client {
  send(message: Message) { return message; }
}
function main() {}
const count = 1, label = "é";
namespace Runtime {
  export const enabled = true;
}
"#;
    let result = chunks("client.ts", source, ChunkOptions::default());
    assert_eq!(result.status, ParseStatus::Parsed);
    let contract = symbol(&result, "Transport", Interface, None);
    assert!(contract
        .content
        .starts_with("/** Public transport contract. */\nexport interface"));
    assert_eq!(
        &source[contract.documentation[0].bytes.clone()],
        "/** Public transport contract. */"
    );
    symbol(&result, "Transport.send", Method, Some("Transport"));
    assert_eq!(
        symbol(&result, "Message", TypeAlias, None).content,
        "type Message = string;"
    );
    symbol(&result, "State", Enum, None);
    assert!(symbol(&result, "load", Function, None).is_async);
    symbol(&result, "Client", Class, None);
    symbol(&result, "Client.send", Method, Some("Client"));
    symbol(&result, "main", Function, None);
    assert_eq!(
        symbol(&result, "count", Constant, None).content,
        "count = 1"
    );
    assert_eq!(
        symbol(&result, "label", Constant, None).content,
        "label = \"é\""
    );
    symbol(&result, "Runtime", Module, None);
    symbol(&result, "Runtime.enabled", Constant, Some("Runtime"));
}

#[test]
fn javascript_uses_declaration_and_expression_fields() {
    use SymbolKind::*;
    let source = "function start() {}\nconst task = async () => 1;\nconst Worker = class { run() {} };\nclass Service { stop() {} }\nlet state = 0;\n";
    let result = chunks("worker.mjs", source, ChunkOptions::default());
    assert_eq!(result.status, ParseStatus::Parsed);
    symbol(&result, "start", Function, None);
    assert_eq!(
        symbol(&result, "task", Function, None).content,
        "const task = async () => 1;"
    );
    symbol(&result, "Worker", Class, None);
    symbol(&result, "Worker.run", Method, Some("Worker"));
    symbol(&result, "Service", Class, None);
    symbol(&result, "Service.stop", Method, Some("Service"));
    symbol(&result, "state", Variable, None);
}

#[test]
fn jsx_and_tsx_use_grammars_that_accept_their_syntax() {
    let jsx = "export function View() { return <p>héllo</p>; }\n";
    let tsx = "export const View = (props: {name: string}) => <p>{props.name}</p>;\n";
    let mut parser = SourceParser::new();
    for (path, source, language) in [
        ("View.jsx", jsx, Language::Jsx),
        ("View.tsx", tsx, Language::Tsx),
        ("View.js", jsx, Language::JavaScript),
    ] {
        let parsed = parser.parse(Path::new(path), source).unwrap();
        assert_eq!(parsed.language(), Some(language));
        assert_eq!(parsed.status(), &ParseStatus::Parsed);
        let tree = parsed.tree().unwrap();
        let ast = tree.root_node().to_sexp();
        assert!(ast.contains("jsx_element"), "{ast}");
        let result = chunk_parsed(parsed, ChunkOptions::default());
        assert_eq!(
            symbol(&result, "View", SymbolKind::Function, None).content,
            source.trim_end()
        );
    }
    assert!(matches!(
        parser.parse(Path::new("View.ts"), tsx).unwrap().status(),
        ParseStatus::Recovered(_)
    ));
}

#[test]
fn large_declarations_split_at_statement_boundaries_and_keep_exact_bytes() {
    let source = "fn large() {\r\n    let one = 1;\r\n    let two = 2;\r\n    let three = \"🦀\";\r\n    let four = 4;\r\n}\r\n";
    let options = ChunkOptions::new(34).unwrap();
    let result = chunks("large.rs", source, options);
    assert_eq!(result.status, ParseStatus::Parsed);
    assert_eq!(result, chunks("large.rs", source, options));
    assert_eq!(result.chunks[0].content, "fn large() {\r\n    let one = 1;");
    assert!(result.chunks.len() > 2);
    assert!(result
        .chunks
        .iter()
        .all(|chunk| chunk.qualified_name.as_deref() == Some("large")));
    let reconstructed: String = result
        .chunks
        .iter()
        .map(|chunk| chunk.content.as_str())
        .collect();
    assert_eq!(reconstructed, source.trim_end());
    assert_ne!(
        result.chunks[0].id,
        chunks("other.rs", source, options).chunks[0].id
    );
    let changed = source.replace("one = 1", "one = 9");
    let changed = chunks("large.rs", &changed, options);
    assert_eq!(changed.chunks[0].range, result.chunks[0].range);
    assert_ne!(changed.chunks[0].id, result.chunks[0].id);
}

#[test]
fn oversized_nested_symbols_keep_context_without_duplicate_ranges() {
    let source = "class C {\n  first() { return 1; }\n  second() { return \"🦀🦀🦀🦀🦀🦀\"; }\n}";
    let result = chunks("methods.js", source, ChunkOptions::new(26).unwrap());
    let method: Vec<_> = result
        .chunks
        .iter()
        .filter(|chunk| chunk.qualified_name.as_deref() == Some("C.second"))
        .collect();
    assert!(method.len() > 1);
    assert!(method
        .iter()
        .all(|chunk| chunk.parent_symbol.as_deref() == Some("C")));
    assert_eq!(
        method
            .iter()
            .map(|chunk| chunk.content.as_str())
            .collect::<String>(),
        "second() { return \"🦀🦀🦀🦀🦀🦀\"; }",
    );
    assert!(result
        .chunks
        .iter()
        .any(|chunk| chunk.symbol_kind == SymbolKind::Class));
}

#[test]
fn malformed_and_incomplete_code_keeps_recognized_symbols_and_fallback_text() {
    let source = "fn intact() {}\n\nfn incomplete(";
    let result = chunks("editing.rs", source, ChunkOptions::default());
    let ParseStatus::Recovered(issues) = &result.status else {
        panic!("{result:?}")
    };
    assert!(!issues.is_empty());
    assert!(
        issues
            .iter()
            .any(|issue| issue.line == 3
                && issue.bytes.start >= source.find("fn incomplete").unwrap())
    );
    assert_eq!(
        symbol(&result, "intact", SymbolKind::Function, None).content,
        "fn intact() {}"
    );
    assert!(result
        .chunks
        .iter()
        .any(|chunk| chunk.symbol_kind == SymbolKind::File
            && chunk.content.contains("fn incomplete")));
    let missing = chunks(
        "editing.js",
        "function f() { return 1;",
        ChunkOptions::default(),
    );
    assert!(matches!(missing.status, ParseStatus::Recovered(ref issues) if !issues.is_empty()));
    assert_eq!(missing.chunks.len(), 1);
    assert_eq!(missing.chunks[0].symbol_kind, SymbolKind::File);
    assert_eq!(missing.chunks[0].content, "function f() { return 1;");
}

#[test]
fn unsupported_and_declaration_free_files_use_labeled_fallbacks() {
    let source = "// héllo\r\n🦀🦀\n";
    let options = ChunkOptions::new(5).unwrap();
    let result = chunks("example.go", source, options);
    assert_eq!(result.status, ParseStatus::Unsupported);
    assert!(result.chunks.iter().all(|chunk| chunk.language.is_none()
        && chunk.symbol_kind == SymbolKind::File
        && chunk.symbol_name.is_none()));
    assert_eq!(
        result
            .chunks
            .iter()
            .map(|chunk| chunk.content.as_str())
            .collect::<String>(),
        source
    );
    let parsed = chunks("comment.rs", "// just a comment\n", ChunkOptions::default());
    assert_eq!(parsed.status, ParseStatus::Parsed);
    assert_eq!(parsed.chunks[0].symbol_kind, SymbolKind::File);
    let empty = chunks("empty.py", "", options);
    assert_eq!(empty.status, ParseStatus::Parsed);
    assert!(empty.chunks.is_empty());
    assert!(ChunkOptions::new(3).is_err());
}

struct TempRepo(PathBuf);

impl TempRepo {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "ccp-chunker-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn chunks_only_inventory_members_and_detects_same_size_edits_and_growth() {
    let repo = TempRepo::new("inventory");
    let root = &repo.0;
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/demo.rs"), "fn demo() {}").unwrap();
    fs::write(root.join("src/demo.go"), "package demo\n").unwrap();
    fs::write(root.join("skip.rs"), "fn skip() {}").unwrap();
    let scan = ScanOptions {
        max_size: 32,
        exclude: vec!["skip.rs".into()],
        ..ScanOptions::default()
    };
    let report = scan_repository(root, &scan).unwrap();
    assert!(report.issues.is_empty());
    let mut parser = SourceParser::new();
    let mut chunk = |path: &str| {
        chunk_inventory_file(
            &mut parser,
            root,
            Path::new(path),
            &report.inventory,
            &scan,
            ChunkOptions::default(),
        )
    };

    let result = chunk("src/demo.rs").unwrap();
    assert_eq!(result.chunks[0].file_path, Path::new("src/demo.rs"));
    assert_eq!(
        result.chunks[0].content_hash,
        report.inventory[Path::new("src/demo.rs")].content_hash
    );
    assert_eq!(
        chunk("src/demo.go").unwrap().status,
        ParseStatus::Unsupported
    );
    assert!(chunk("skip.rs")
        .unwrap_err()
        .to_string()
        .contains("not in the inventory"));
    assert!(chunk("../demo.rs").is_err());
    fs::write(root.join("src/demo.rs"), "fn edit() {}").unwrap();
    assert!(chunk("src/demo.rs")
        .unwrap_err()
        .to_string()
        .contains("Stale inventory"));
    fs::write(root.join("src/demo.rs"), "x".repeat(33)).unwrap();
    assert!(chunk("src/demo.rs")
        .unwrap_err()
        .to_string()
        .contains("Stale inventory"));
}

#[cfg(unix)]
#[test]
fn rejects_symlink_replacements_even_with_identical_inventoried_content() {
    use std::os::unix::fs::symlink;
    let repo = TempRepo::new("link");
    let external = TempRepo::new("external");
    let source = "fn same() {}";
    fs::write(external.0.join("same.rs"), source).unwrap();
    fs::create_dir(repo.0.join("src")).unwrap();
    fs::write(repo.0.join("src/same.rs"), source).unwrap();
    let scan = ScanOptions::default();
    let report = scan_repository(&repo.0, &scan).unwrap();
    let check = || {
        chunk_inventory_file(
            &mut SourceParser::new(),
            &repo.0,
            Path::new("src/same.rs"),
            &report.inventory,
            &scan,
            ChunkOptions::default(),
        )
    };

    fs::remove_file(repo.0.join("src/same.rs")).unwrap();
    symlink(external.0.join("same.rs"), repo.0.join("src/same.rs")).unwrap();
    assert!(check().is_err());
    fs::remove_file(repo.0.join("src/same.rs")).unwrap();
    fs::remove_dir(repo.0.join("src")).unwrap();
    symlink(&external.0, repo.0.join("src")).unwrap();
    assert!(check().is_err());
}

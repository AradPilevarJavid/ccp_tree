#![cfg(all(feature = "mcp", unix))]

use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::fs::symlink,
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};
use tempfile::TempDir;

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    messages: Receiver<Value>,
    next_id: usize,
}

impl Client {
    fn start(root: &Path, config: &Path, cache: Option<&Path>, writer: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ccp"));
        command
            .args(["mcp", "--root"])
            .arg(root)
            .env("HOME", config)
            .env("XDG_CONFIG_HOME", config)
            .env("XDG_CACHE_HOME", config)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if let Some(cache) = cache {
            command.arg("--index-dir").arg(cache);
        }
        if writer {
            command.arg("--allow-index");
        }
        let mut child = command.spawn().unwrap();
        let input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (send, messages) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let line = line.unwrap();
                let message =
                    serde_json::from_str::<Value>(&line).expect("stdout is exclusively JSON-RPC");
                assert_eq!(message["jsonrpc"], "2.0");
                if send.send(message).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            child,
            input: Some(input),
            messages,
            next_id: 0,
        };
        let id = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "CCP integration test", "version": "1"}
            }),
        );
        let initialize = client.receive(id);
        assert_eq!(
            initialize["result"]["serverInfo"]["name"], "ccp",
            "{initialize}"
        );
        client.write(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string());
        client
    }

    fn write(&mut self, message: &str) {
        writeln!(self.input.as_mut().unwrap(), "{message}").unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> usize {
        self.next_id += 1;
        self.write(
            &json!({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params})
                .to_string(),
        );
        self.next_id
    }

    fn next(&self) -> Value {
        self.messages
            .recv_timeout(Duration::from_secs(15))
            .expect("MCP response")
    }

    fn receive(&self, id: usize) -> Value {
        let message = self.next();
        assert_eq!(message["id"], id, "{message}");
        message
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let id = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        self.receive(id)
    }

    fn data(&mut self, name: &str, arguments: Value) -> Value {
        let message = self.call(name, arguments);
        assert_eq!(message["result"]["isError"], false, "{message}");
        let structured = &message["result"]["structuredContent"];
        assert_eq!(structured["schema_version"], 1);
        let fallback: Value =
            serde_json::from_str(message["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(&fallback, structured);
        structured["data"].clone()
    }

    fn denied(&mut self, name: &str, arguments: Value, code: &str) {
        let message = self.call(name, arguments);
        assert_eq!(message["result"]["isError"], true, "{message}");
        assert_eq!(
            message["result"]["structuredContent"]["error"]["code"], code,
            "{message}"
        );
    }

    fn finish(mut self) {
        self.finish_allowing_cancelled(None);
    }

    fn finish_allowing_cancelled(&mut self, cancelled: Option<usize>) {
        self.input.take();
        loop {
            match self.messages.recv_timeout(Duration::from_secs(10)) {
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(message) if cancelled.is_some_and(|id| message["id"] == id) => (),
                message => panic!("Unexpected message or timeout at EOF: {message:?}"),
            }
        }
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Fixture {
    _temporary: TempDir,
    root: std::path::PathBuf,
    config: std::path::PathBuf,
    cache: std::path::PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temporary = TempDir::new().unwrap();
        let root = temporary.path().join("project");
        let config = temporary.path().join("config");
        let cache = temporary.path().join("index");
        for path in [&root, &config, &cache] {
            fs::create_dir(path).unwrap();
        }
        fs::create_dir_all(root.join("src/empty")).unwrap();
        fs::write(root.join("src/main.rs"), "// café\nfn only_needle() {}\n").unwrap();
        fs::write(root.join(".gitignore"), "ignored.rs\n").unwrap();
        fs::write(root.join("ignored.rs"), "ignored_payload").unwrap();
        fs::write(root.join(".env"), "env_payload").unwrap();
        fs::write(
            root.join("secret.rs"),
            "let api_key = \"sk-proj-abcdefghijklmnopqrstuvwxyz0123456789\";",
        )
        .unwrap();
        fs::write(root.join(".ccprc"), "invalid config = [").unwrap();
        fs::write(config.join(".ccprc"), "also invalid = [").unwrap();
        fs::write(root.join("binary.bin"), [0, 1, 2, 3]).unwrap();
        let outside = temporary.path().join("outside.rs");
        fs::write(&outside, "outside_payload").unwrap();
        symlink(&outside, root.join("symlink.rs")).unwrap();
        fs::hard_link(outside, root.join("hardlink.rs")).unwrap();
        Self {
            _temporary: temporary,
            root,
            config,
            cache,
        }
    }

    fn client(&self) -> Client {
        Client::start(&self.root, &self.config, None, false)
    }
}

#[test]
fn serves_bounded_workspace_context_over_stdio() {
    let fixture = Fixture::new();
    let mut client = fixture.client();
    let list = client.request("tools/list", json!({}));
    let reply = client.receive(list);
    let tools = reply["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 12);
    assert!(reply.to_string().len() < 20_000);
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert_eq!(
            tool["outputSchema"]["properties"]["schema_version"]["const"],
            1
        );
        assert!(tool["title"].is_string());
    }
    let structure = client.data(
        "repository_structure",
        json!({"directory": "src", "depth": 1}),
    );
    assert_eq!(
        structure["entries"][0],
        json!({"path": "src/empty", "kind": "directory"})
    );
    assert_eq!(structure["entries"][1]["path"], "src/main.rs");
    assert_eq!(
        client.data("read_file", json!({"path": "src/main.rs", "start_line": 2}))["text"],
        "fn only_needle() {}\n"
    );
    for path in [
        "../outside.rs",
        "C:/outside.rs",
        "//server/share",
        "/etc/passwd",
        "src/../ignored.rs",
        ".env",
        ".ccprc",
        "ignored.rs",
        "secret.rs",
        "symlink.rs",
        "hardlink.rs",
    ] {
        client.denied(
            "read_file",
            json!({"path": path, "filters": {"include_hidden": true}}),
            "denied_path",
        );
    }
    client.denied("read_file", json!({"path": 7}), "invalid_request");
    client.denied(
        "repository_stats",
        json!({"filters": {"no_ignore": true}}),
        "invalid_request",
    );
    assert_eq!(
        client.data("repository_stats", json!({}))["omissions"]["by_reason"]["candidate_secret"],
        1
    );
    let unknown = client.request("unknown/method", json!({}));
    assert!(client.receive(unknown)["error"].is_object());
    client.write("invalid json");
    let ping = client.request("ping", json!({}));
    assert!(client.receive(ping)["result"].is_object());
    client.write(&"x".repeat(530_000));
    let ping = client.request("ping", json!({}));
    assert!(client.receive(ping)["result"].is_object());
    client.finish();
}

#[test]
fn captures_searchable_artifacts_without_leaking_other_sessions_or_secrets() {
    let fixture = Fixture::new();
    let mut client = fixture.client();
    let other_fixture = Fixture::new();
    fs::write(
        other_fixture.root.join("src/main.rs"),
        "fn separate_workspace() {}\n",
    )
    .unwrap();
    let mut other = other_fixture.client();
    let snapshot = client.data(
        "snapshot",
        json!({"format": "markdown", "filters": {"include_hidden": true}}),
    );
    let id = snapshot["artifact"]["artifact_id"].as_str().unwrap();
    let page = client.data("read_snapshot", json!({"artifact_id": id}));
    let text = page["text"].as_str().unwrap();
    assert!(text.contains("only_needle"));
    assert!(!text.contains("sk-proj-"));
    assert!(!text.contains("ignored_payload"));
    assert!(!text.contains("outside_payload"));
    assert!(!text.contains("env_payload"));
    assert!(!text.contains(fixture.root.to_str().unwrap()));
    let matches = client.data(
        "search_snapshot",
        json!({"artifact_id": id, "literal": "only_needle", "context": 1}),
    );
    let line = &matches["matches"][0]["line"];
    let lines = client.data(
        "read_snapshot",
        json!({"artifact_id": id, "start_line": line, "line_count": 1}),
    );
    assert!(lines["text"].as_str().unwrap().contains("only_needle"));
    other.denied("read_snapshot", json!({"artifact_id": id}), "not_ready");
    assert_eq!(
        other.data("read_file", json!({"path": "src/main.rs"}))["text"],
        "fn separate_workspace() {}\n"
    );
    client.denied(
        "read_snapshot",
        json!({"artifact_id": "../../src/main.rs"}),
        "invalid_request",
    );

    let reverse = client.data("reverse_tree", json!({"include_content": true}));
    let reverse_id = &reverse["artifact"]["artifact_id"];
    let text = client.data("read_snapshot", json!({"artifact_id": reverse_id}))["text"].clone();
    assert!(text.as_str().unwrap().contains("binary.bin"));
    assert!(!text.as_str().unwrap().contains("sk-proj-"));
    assert_eq!(
        client.data("validate_tree", json!({"text": text}))["valid"],
        true
    );
    assert_eq!(
        client.data("validate_tree", json!({"text": "../bad: x"}))["valid"],
        false
    );
    client.denied(
        "validate_tree",
        json!({"text": "x".repeat(65537)}),
        "limit_exceeded",
    );

    fs::write(fixture.root.join("large.txt"), "x".repeat(32 * 1024)).unwrap();
    let limited = client.data("snapshot", json!({"format": "json", "max_bytes": 2048}));
    assert!(
        limited["omissions"]["by_reason"]["output_budget"]
            .as_u64()
            .unwrap()
            > 0
    );
    let page = client.data(
        "read_snapshot",
        json!({"artifact_id": limited["artifact"]["artifact_id"]}),
    );
    assert!(page["text"].as_str().unwrap().len() <= 2048);
    assert!(serde_json::from_str::<Value>(page["text"].as_str().unwrap()).is_ok());
    other.finish();
    client.finish();
}

#[test]
fn indexes_only_with_opt_in_and_verifies_fresh_evidence() {
    let fixture = Fixture::new();
    let mut reader = Client::start(&fixture.root, &fixture.config, Some(&fixture.cache), false);
    reader.denied("index_status", json!({}), "not_ready");
    assert!(reader.call("index_repository", json!({}))["error"].is_object());
    assert_eq!(fs::read_dir(&fixture.cache).unwrap().count(), 0);
    reader.finish();

    let mut writer = Client::start(&fixture.root, &fixture.config, Some(&fixture.cache), true);
    assert_eq!(
        writer.data("index_repository", json!({}))["index"]["status"]["files"],
        1
    );
    writer.finish();

    let mut reader = Client::start(&fixture.root, &fixture.config, Some(&fixture.cache), false);
    assert_eq!(
        reader.data("index_status", json!({}))["index_kind"],
        "workspace"
    );
    let result = reader.data("search_lexical", json!({"query": "only_needle"}));
    let evidence = &result["results"][0];
    assert_eq!(evidence["path"], "src/main.rs");
    assert_eq!(evidence["end_line"], 2);
    assert_eq!(evidence["lexical_rank"], 1);
    assert_eq!(evidence["id"].as_str().unwrap().len(), 64);
    assert!(evidence["excerpt"]
        .as_str()
        .unwrap()
        .contains("only_needle"));

    fs::write(
        fixture.root.join("src/main.rs"),
        "fn only_needle() { /* changed */ }\n",
    )
    .unwrap();
    let stale = reader.data("search_lexical", json!({"query": "only_needle"}));
    assert_eq!(stale["results"], json!([]));
    assert_eq!(stale["omitted_hits"], 1);
    let error = if cfg!(feature = "semantic-fastembed") {
        "not_ready"
    } else {
        "unsupported_feature"
    };
    reader.denied("search_hybrid", json!({"query": "only_needle"}), error);
    reader.finish();
}

#[test]
fn reads_existing_cli_index_without_returning_denied_or_unverified_rows() {
    use ccp_tree::{
        search::index::{IndexLocation, IndexOptions, SearchOptions},
        services::retrieval::synchronize_local,
    };

    let fixture = Fixture::new();
    let location = IndexLocation::resolve(&fixture.root, Some(&fixture.cache)).unwrap();
    fs::remove_file(fixture.root.join("symlink.rs")).unwrap();
    fs::remove_file(fixture.root.join("hardlink.rs")).unwrap();
    synchronize_local(&location, &IndexOptions::default()).unwrap();
    let cli_hits = location
        .search_lexical("only_needle", &SearchOptions::default())
        .unwrap();
    assert_eq!(cli_hits[0].display_path, "src/main.rs");
    let mut client = Client::start(&fixture.root, &fixture.config, Some(&fixture.cache), false);
    assert_eq!(client.data("index_status", json!({}))["index_kind"], "cli");
    assert_eq!(
        client.data("search_lexical", json!({"query": "only_needle"}))["results"][0]["path"],
        cli_hits[0].display_path
    );
    assert_eq!(
        client.data("search_lexical", json!({"query": "api_key"}))["results"],
        json!([])
    );

    let connection = rusqlite::Connection::open(location.database_path()).unwrap();
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .unwrap();
    drop(connection);
    client.denied("index_status", json!({}), "unsupported_feature");
    assert!(!location.database_path().with_extension("db-shm").exists());

    let original = location.database_path().with_extension("saved");
    fs::rename(location.database_path(), &original).unwrap();
    fs::write(location.database_path(), "invalid database").unwrap();
    client.denied("index_status", json!({}), "not_ready");
    fs::remove_file(location.database_path()).unwrap();
    symlink(original, location.database_path()).unwrap();
    client.denied(
        "search_lexical",
        json!({"query": "only_needle"}),
        "denied_path",
    );
    client.finish();
}

#[test]
fn supports_concurrent_requests_and_cancellation() {
    let fixture = Fixture::new();
    let mut client = fixture.client();
    let cancelled = client.request(
        "tools/call",
        json!({
            "name": "repository_stats", "arguments": {"include_tokens": true}
        }),
    );
    client.write(&json!({
        "jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": cancelled}
    }).to_string());
    let read = client.request(
        "tools/call",
        json!({"name": "read_file", "arguments": {"path": "src/main.rs"}}),
    );
    let ping = client.request("ping", json!({}));
    let mut seen = std::collections::BTreeSet::new();
    while !seen.contains(&read) || !seen.contains(&ping) {
        let message = client.next();
        let id = message["id"].as_u64().unwrap() as usize;
        assert!(
            [cancelled, read, ping].contains(&id) && seen.insert(id),
            "{message}"
        );
        if id == read {
            assert_eq!(message["result"]["isError"], false);
        }
    }
    // The SDK may suppress the cancelled reply when the notification arrives
    // before completion. Either way, EOF must close the process and its workers.
    client.finish_allowing_cancelled((!seen.contains(&cancelled)).then_some(cancelled));
}

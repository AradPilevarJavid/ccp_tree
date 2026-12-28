# 02 — Local Model Context Protocol server

[Roadmap index](05-TUI_ROADMAP.md) · Prerequisite: [shared core](01-shared-core.md) · Next: [native blueprint editing](03-tree-editor.md)

**Status:** implemented and verified on Linux. The server is an opt-in Unix build feature. Goal: make CCP a context tool for agents such as Codex, OpenCode and Claude Code with little setup and without requiring an LLM key. Repomix demonstrates local/remote packing, artifact handles, bounded reading and pattern search; CCP should add its own ranked code retrieval and blueprint validation. See [Repomix MCP](https://repomix.com/guide/mcp-server) and [official Rust MCP SDK](https://rust.sdk.modelcontextprotocol.io/).

## Command and deployment contract

Command: `ccp mcp --root /absolute/path/to/project`. Explicit root required; use the CLI-resolved root, not a client-supplied arbitrary filesystem location. Start read-only with local stdio (no listening port, no remote repository fetch). Install from the source checkout with `cargo install --path . --locked --features mcp`. Add `--no-default-features` for a lexical-only build. The same binary serves stdio and generates the normal CLI help. A build without MCP support reports a feature diagnostic.

Example generic client configuration (adapt field names to each client, do not assert universal support):

```json
{
  "mcpServers": {
    "ccp": {
      "command": "ccp",
      "args": ["mcp", "--root", "/home/user/project"]
    }
  }
}
```

stdout is exclusively protocol frames; diagnostics use stderr with no source or credentials. Handle initialize/protocol negotiation, tools/list, tools/call, errors, EOF, cancellation and shutdown through the SDK. No prompts, update checks, keyring lookups, model downloads or source transfer by the server.

## Tool surface (v1)

All schemas enforce types and bounded sizes; paths are root-relative. Return structured data with clear error codes; include human-readable bounded content for clients that cannot display structured results. Do not pass arbitrary CLI flags, config files, shell commands or provider URLs.

| Tool | Inputs | Result |
| --- | --- | --- |
| repository_structure | relative subdir, depth, cursor | filtered tree, continuation |
| repository_stats | filters, optional token count | counts, omissions |
| snapshot | format (markdown/xml/json/tree), filters, max_bytes | artifact ID, stats, warnings, bounded preview |
| read_snapshot | artifact ID, offset/line range | bounded content, continuation |
| search_snapshot | artifact ID, literal, context | matches, line ranges, continuation |
| read_file | path, start/end line | bounded source and range |
| index_status | none | status, counts, mode availability, freshness limitations |
| search_lexical | query, path filter, limit | ranked source evidence |
| search_semantic | query, path filter, limit | same contract; missing assets explicit |
| search_hybrid | query, path filter, limit | same plus lexical/semantic ranks |
| reverse_tree | filters, include_content | bounded .tree artifact with omission diagnostics |
| validate_tree | blueprint text | parse/validation diagnostics, no writes |

Indexing changes the cache, even if source is unchanged. Expose `index_repository` only with a startup opt-in such as `--allow-index` and a dedicated trusted cache; otherwise use an index prepared through existing CLI. No scaffold apply/create/delete/rename, arbitrary file writes or explain calls in v1. Add tools in slices, not all at once. Semantic/hybrid availability may be advertised as capabilities or return feature errors; document exact behavior. Treat tool annotations as hints, never enforcement.

## Milestone 1 — Minimal protocol and workspace

- [x] Add optional command routing in [src/cli.rs](../src/cli.rs) and [src/main.rs](../src/main.rs) before normal update/config side effects.
- [x] Implement adapter module in `src/mcp/` using core services; use process-scoped root and restricted config. Allow only local trusted runtime paths selected at startup.
- [x] Implement structure/stats/read_file, versioned response shapes and consistent tool errors; enforce shared ignore/deny policy, secret controls and byte/line bounds.
- [x] Test captured stdin/stdout, initialize/list/call/shutdown via EOF, unknown methods, invalid JSON/arguments, concurrent requests, and cancellation.

**Acceptance:** an actual MCP client can list tools and read a fixture file; no framing corruption and no unintended reads, writes, network or keys needed.

## Milestone 2 — Context artifacts

- [x] Implement snapshot, reverse_tree, read_snapshot and search_snapshot via core. Generate opaque session-scoped IDs, never expose absolute disk paths or accept arbitrary filenames for artifact access.
- [x] Store output in private process memory with per-item and per-session limits. Expiry invalidates handles and reclaims memory on the next artifact operation. Process exit or crash releases the store. Restrict data exposure by session and root. Report omitted/blocked content and token/byte counts.
- [x] Default to bounded previews and pagination, not a full multi-megabyte tool response. Support literal search first; use Rust regex and bounded scans if adding regex. Validate offsets and line semantics.
- [x] Add validate_tree from pure core; prohibit materialization and commands. Test binary markers, huge snapshots, malformed input, ignored files, fake secrets, ID guessing, expired/cross-session handles and untrusted repo config.

**Acceptance:** agent obtains overview, selects files, reads an artifact by handle and locates matches without giant messages or copying arbitrary files.

## Milestone 3 — Indexed retrieval

- [x] Expose status and lexical search over existing SQLite index; scoped approved cache, validate repository identity and filter outputs against workspace policy. Exclude denied/secret content even if a prior CLI index included it.
- [x] Add explicit opt-in indexing with bounded resources, one writer per workspace, incremental updates and cancellation. Never enable indexing simply because search was called.
- [x] Add semantic and hybrid modes using existing pinned model/runtime and RRF; lazy initialize on demand, no downloads. Report missing/outdated vectors and stale sources honestly. Return explicit errors and let the client request lexical search separately.
- [x] Return stable evidence IDs, source-relative paths, exact line ranges, snippets and channel ranks. Validate bounds on retrieval, avoid exposing absolute cache paths. No LLM explanation required.
- [x] Compare results against CLI on shared fixtures and measure representative latency/output budget; test two clients/workspaces, race conditions, corrupt indexes and no-default-feature builds.

**Acceptance:** an agent can answer a code-location query with cited source ranges using lexical search, and use hybrid search when provisioned, without a provider.

## Milestone 4 — Integration, hardening and release

- [x] Add end-to-end SDK client tests and, where available, MCP Inspector smoke test. Verify discovery in Codex and OpenCode and record the client versions and observed behavior.
- [x] Boundary tests cover absolute, drive, UNC and parent paths, symlinks, hardlinks, changing source, corrupt caches, malformed and oversized requests, concurrent operations, and recognized credentials in source. Artifact search is literal-only. The server instructs clients to treat returned content as untrusted data.
- [x] Document trust boundaries: MCP read access sends source to the connected client, which may submit it to a remote model; offline server does not guarantee offline client. Default to blocked recognized secrets, warn detection is imperfect; avoid transmitting raw matches in errors/logs. Filesystem confinement assumes trusted local startup directories and relies on host permissions against concurrent hostile local writers.
- [x] Update README, help/man page, changelog and dependency notices; verify package and feature combinations, Windows/Linux/macOS as available with recorded limitations.
- [x] Run shared-core checks and protocol tests in CI without API keys or model downloads; gate optional real pinned model tests separately.

**Release gate:** initialize → snapshot → partial read → search → exact source retrieval works from a real client; all access restricted to approved root/cache; no unauthorized network, source writes, secret disclosure or stdout pollution. Preserve original CLI installs/output.


## Implementation and limits

- The pinned official Rust SDK is `rmcp 3.17.1` (Apache-2.0, SDK MSRV 1.88).
  The locked SDK tree includes a dependency requiring Rust 1.89. The project
  uses stable Rust and was verified with 1.100.1. MCP uses the SDK's server and
  stdio features, a single Tokio runtime, and Schemars. HTTP, auth, and SDK
  client dependencies are outside the server build. The opt-in feature keeps
  the normal CLI dependency footprint independent. [Rust SDK release](https://docs.rs/crate/rmcp/3.17.1)
- Successful calls return `schema_version: 1` and `data`. Tool failures return
  `schema_version: 1` and an `error` with a stable `code`, a sanitized
  `message`, and an optional `prerequisite`. The same JSON is available as a
  text content block. Protocol errors are handled by the SDK.
- Requests have a 512 KiB frame limit and structured results have a 64 KiB JSON
  budget. Two tool workers run at once. Operations check cancellation during
  workspace scans and index updates. Tool deadlines are 30 seconds for reads
  and 120 seconds for indexing. An in-flight native inference or filesystem
  operation may finish after the deadline before releasing its worker.
- File reads and artifact pages return up to 8 KiB or 100 lines. Structure
  pages contain up to 100 entries with an exclusive relative path cursor.
  Artifact searches return up to ten matching lines with up to two context
  lines on each side. Snapshot and blueprint artifacts are capped at 2 MiB
  each, 8 MiB and 16 handles per process, and a 15-minute lifetime. Structured
  exports can omit files to fit the requested budget. Omission counts cover
  the capture, after path filters have run.
- The server reads workspace `.gitignore`, `.ignore` and `.mktreeignore`
  rules. It checks approved paths, skips recognized credentials, and confines
  content reads to regular files with a single link. A cloned repository's
  configuration, Git global excludes and `.git/info/exclude` are outside the
  server policy. Use a client you trust with the returned source. Tool output
  may contain instructions written by repository authors.
- `--index-dir` selects a trusted existing directory disjoint from the
  workspace. An existing scoped index takes precedence over a prior CLI index
  stored there. The server uses SQLite rollback journaling and limits the
  main database to 256 MiB for indexing. Reads check the combined size of the
  database and its sidecars. SQLite serializes writers to the same database
  across processes. Lexical and embedding updates have separate transactions.
  Existing CLI indexes may have broader saved counts or stale ranking. Every
  returned hit must match a currently eligible, unchanged source file. The
  evidence includes a stable ID for the returned path, range and excerpt.
- Model and runtime paths are selected at startup. Semantic and hybrid
  retrieval use the same lazily loaded local model throughout a session.
  Status checks saved vectors and configuration. Runtime readiness is
  confirmed by the first inference. Incomplete vectors or unavailable assets
  produce a tool error.

## Validation record

- Linux x86_64, 2026-12-28. Run the full Rust suite with
  `cargo test --locked --all-targets --all-features`, the lexical-only suite
  with `cargo test --locked --all-targets --no-default-features`, and the
  lexical-only MCP protocol tests with
  `cargo test --locked --no-default-features --features mcp --test mcp_cli`.
  These runs use local fixtures and require no model or credentials. MCP
  startup currently requires Unix. macOS was not exercised locally.
- SDK 1.32.3 completed initialize, tool listing, snapshot capture, partial
  artifact read, literal search, lexical indexing, ranked retrieval, and
  exact source reads. With the installed pinned Jina assets and ONNX Runtime,
  it also built vectors and verified both semantic and hybrid ranks. The
  one-file debug-build fixture took about 0.4 seconds for the first snapshot
  including tokenizer setup, 1–4 ms for partial reads and lexical search,
  and about 11 ms for each warm semantic or hybrid query. Those results were
  below 2 KiB per encoded tool result.
- MCP Inspector 2.21.0 listed tools and read a fixture file. Codex CLI 0.180.0
  listed CCP tools using `mcpServerStatus/list`. OpenCode 1.19.5 initialized
  and listed tools using `opencode mcp list` with its local stdio configuration.
  No model-directed turns were used in either agent client.

Reproduce the SDK smoke test with a fixture created by the script:

```sh
cargo build --locked --features mcp --bin ccp
npm install --prefix /tmp/ccp-mcp-sdk --ignore-scripts @modelcontextprotocol/sdk@1.32.3
node scripts/test-mcp-sdk.mjs target/debug/ccp /tmp/ccp-mcp-sdk
```

Append the model directory and ONNX Runtime library paths to exercise local
semantic and hybrid search. Use the connection configuration above for
Inspector. OpenCode 1.19.5 takes the executable and arguments as a single
`command` array under `mcp.ccp` with `type: "local"`.

**Deferred:** Streamable HTTP, authenticated remote MCP, remote clone tool, generated agent skills, IDE extension, arbitrary writes and hosted multi-tenancy. Revisit after v1 is exercised. Hosted web API is not the local MCP server.

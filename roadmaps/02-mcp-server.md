# 02 — Local Model Context Protocol server

[Roadmap index](05-TUI_ROADMAP.md) · Prerequisite: [shared core](01-shared-core.md) · Next: [native blueprint editing](03-tree-editor.md)

**Status:** planned. Goal: make CCP a context tool for agents such as Codex, OpenCode and Claude Code with little setup and without requiring an LLM key. Repomix demonstrates local/remote packing, artifact handles, bounded reading and pattern search; CCP should add its own ranked code retrieval and blueprint validation. See [Repomix MCP](https://repomix.com/guide/mcp-server) and [official Rust MCP SDK](https://rust.sdk.modelcontextprotocol.io/).

## Command and deployment contract

Proposed command: `ccp mcp --root /absolute/path/to/project`. Explicit root required; use the CLI-resolved root, not a client-supplied arbitrary filesystem location. Start read-only with local stdio (no listening port, no remote repository fetch). Prefer the official Rust SDK `rmcp` with pinned compatible release and a small runtime; verify license, MSRV and feature footprint in an ADR. Gate dependencies behind an opt-in `mcp` feature or independently packaged executable if CLI install regressions warrant it. Keep a consistent documented executable and installation workflow.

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

If feature-gated, document exact install syntax and diagnostic when unavailable. stdout is exclusively protocol frames; diagnostics use stderr with no source or credentials. Handle initialize/protocol negotiation, tools/list, tools/call, errors, EOF, cancellation and shutdown through the SDK. No prompts, update checks, keyring lookups, model downloads or source transfer by the server.

## Proposed tool surface (v1)

All schemas enforce types and bounded sizes; paths are root-relative. Return structured data with clear error codes; include human-readable bounded content for clients that cannot display structured results. Do not pass arbitrary CLI flags, config files, shell commands or provider URLs.

| Tool | Inputs | Result |
| --- | --- | --- |
| repository_structure | relative subdir, depth, cursor | filtered tree, continuation |
| repository_stats | filters, optional token count | counts, omissions |
| snapshot | format (markdown/xml/json/tree), filters, max_tokens or bytes | artifact ID, stats, warnings, bounded preview |
| read_snapshot | artifact ID, offset/line range | bounded content, continuation |
| search_snapshot | artifact ID, literal or bounded regex, context | matches, line ranges, continuation |
| read_file | path, start/end line | bounded source and range |
| index_status | none | status, counts, mode availability, freshness limitations |
| search_lexical | query, path filter, limit | ranked source evidence |
| search_semantic | query, path filter, limit | same contract; missing assets explicit |
| search_hybrid | query, path filter, limit | same plus lexical/semantic ranks |
| reverse_tree | filters, include_content | bounded .tree artifact with omission diagnostics |
| validate_tree | blueprint text | parse/validation diagnostics, no writes |

Indexing changes the cache, even if source is unchanged. Expose `index_repository` only with a startup opt-in such as `--allow-index` and a dedicated trusted cache; otherwise use an index prepared through existing CLI. No scaffold apply/create/delete/rename, arbitrary file writes or explain calls in v1. Add tools in slices, not all at once. Semantic/hybrid availability may be advertised as capabilities or return feature errors; document exact behavior. Treat tool annotations as hints, never enforcement.

## Milestone 1 — Minimal protocol and workspace

- [ ] Add optional command routing in [src/cli.rs](../src/cli.rs) and [src/main.rs](../src/main.rs) before normal update/config side effects.
- [ ] Implement adapter module (e.g. `src/mcp/`) using core services; use process-scoped root and restricted config. Allow only local trusted runtime paths selected at startup.
- [ ] Implement structure/stats/read_file, versioned response shapes and consistent tool errors; enforce shared ignore/deny policy, secret controls and byte/line bounds.
- [ ] Test startup via captured stdin/stdout, initialize/list/call/shutdown, unknown methods, invalid JSON/arguments, concurrent requests, EOF and cancellation.

**Acceptance:** an actual MCP client can list tools and read a fixture file; no framing corruption and no unintended reads, writes, network or keys needed.

## Milestone 2 — Context artifacts

- [ ] Implement snapshot, reverse_tree, read_snapshot and search_snapshot via core. Generate opaque session-scoped IDs, never expose absolute disk paths or accept arbitrary filenames for artifact access.
- [ ] Store output privately outside the project, bounded per item/session, expire by TTL and delete on clean shutdown; define crash cleanup. Restrict data exposure by session and root. Report omitted/blocked content and token/byte counts.
- [ ] Default to bounded previews and pagination, not a full multi-megabyte tool response. Support literal search first; use Rust regex and bounded scans if adding regex. Validate offsets and line semantics.
- [ ] Add validate_tree from pure core; prohibit materialization and commands. Test binary markers, huge snapshots, malformed input, ignored files, fake secrets, ID guessing, expired/cross-session handles and untrusted repo config.

**Acceptance:** agent obtains overview, selects files, reads an artifact by handle and locates matches without giant messages or copying arbitrary files.

## Milestone 3 — Indexed retrieval

- [ ] Expose status and lexical search over existing SQLite index; scoped approved cache, validate repository identity and filter outputs against workspace policy. Exclude denied/secret content even if a prior CLI index included it.
- [ ] Add explicit opt-in indexing with bounded resources, one writer per workspace, incremental updates and cancellation. Never enable indexing simply because search was called.
- [ ] Add semantic and hybrid modes using existing pinned model/runtime and RRF; lazy initialize on demand, no downloads. Report missing/outdated vectors and stale sources honestly. Prefer lexical fallback only when requested/documented, not silently.
- [ ] Return stable evidence IDs, source-relative paths, exact line ranges, snippets and channel ranks. Validate bounds on retrieval, avoid exposing absolute cache paths. No LLM explanation required.
- [ ] Compare results against CLI on shared fixtures and measure representative latency/output budget; test two clients/workspaces, race conditions, corrupt indexes and no-default-feature builds.

**Acceptance:** an agent can answer a code-location query with cited source ranges using lexical search, and use hybrid search when provisioned, without a provider.

## Milestone 4 — Integration, hardening and release

- [ ] Add end-to-end SDK client tests and, where available, MCP Inspector smoke test. Manually connect at least two real clients (e.g. Codex and OpenCode); record client versions, install/config instructions and actual results.
- [ ] Security tests cover absolute/drive/UNC/parent paths, symlink/junction escape, changing files, malformed/oversized requests, regex limits, concurrent operations, secret leakage via every tool, and untrusted instructions embedded in source. Treat returned code as untrusted data.
- [ ] Document trust boundaries: MCP read access sends source to the connected client, which may submit it to a remote model; offline server does not guarantee offline client. Default to blocked recognized secrets, warn detection is imperfect; avoid transmitting raw matches in errors/logs. Workspace confinement is not an OS sandbox.
- [ ] Update README, help/man page, changelog and dependency notices; verify package and feature combinations, Windows/Linux/macOS as available with recorded limitations.
- [ ] Run shared-core checks and protocol tests in CI without API keys or model downloads; gate optional real pinned model tests separately.

**Release gate:** initialize → snapshot → partial read → search → exact source retrieval works from a real client; all access restricted to approved root/cache; no unauthorized network, source writes, secret disclosure or stdout pollution. Preserve original CLI installs/output.

**Deferred:** Streamable HTTP, authenticated remote MCP, remote clone tool, generated agent skills, IDE extension, arbitrary writes and hosted multi-tenancy. Revisit after v1 is exercised. Hosted web API is not the local MCP server.

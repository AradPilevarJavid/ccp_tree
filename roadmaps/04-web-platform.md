# 04 — CCP Web platform

[Roadmap index](05-TUI_ROADMAP.md) · Prerequisite: [shared core](01-shared-core.md). See [native blueprint editing](03-tree-editor.md) for the independent local workflow.

**Status:** planned. Goal: give anyone an installation-free entry point to CCP. Like [Repomix's web app](https://repomix.com/), a visitor should be able to paste a repository reference and obtain useful, filtered context; CCP's distinguishing browser experience is also a visual/reversible .tree editor.

## MVP scope

1. Public GitHub repository input (owner/repo, HTTPS github.com URL, optional ref; resolve to immutable commit).
2. Include/exclude patterns and structure/content toggle; output Markdown, XML, JSON and .tree, token/byte/file counts, omissions and secret warnings.
3. Cancellable processing, progress, bounded preview, copy and download.
4. Browser .tree editor: open local blueprint with file picker, edit visually or text, validate, export .tree and download a ZIP generated from validated text/directory entries. No writing directly into arbitrary local paths.
5. Clear local vs server execution and data retention disclosure before processing. No accounts or paid features required for initial public demo.

Not a web-hosted remote version of the local CLI/MCP server. No arbitrary URL clone, private repos, uploaded API keys, running repository code, terminal, model inference, remote explain, permanent user storage or public semantic indexing in the MVP.

## Architecture and decisions

Build the browser UI independently in a proposed `apps/web`, with repository form, job status, output viewer and download. Reuse the shared blueprint contracts and fixtures from 01/03 rather than assuming a standalone desktop frontend exists. Reuse root Rust services for filtering/inspection/rendering/blueprints. Prefer static frontend plus a small Rust HTTP API (Axum is a candidate) and isolated worker process/container with lexical-only build; pin dependencies and document alternatives/hosting constraints in an ADR. Separate API ingress from processing; never map user input into shell commands. A small single-instance bounded in-memory job queue is enough initially; add persistent queue/storage only after measured need. No need for a distributed system, Kubernetes or DB on day one.

For local editor processing, prefer a minimal WASM build of pure blueprint parser/serializer/validator if it compiles without native dependencies; otherwise extract only the pure blueprint module into a small Rust crate proven equivalent by fixtures. If API-based fallback is adopted, disclose upload and require explicit opt-in; do not silently transmit local files. Browser export ZIP can use a vetted library over validated relative paths; no binary placeholders reconstructed as real files.

### Proposed API v1 (not yet implemented)

| Endpoint | Contract |
| --- | --- |
| POST /api/v1/jobs | validated GitHub repo/ref, filters, format; returns opaque job ID and scoped access token/session |
| GET /api/v1/jobs/{id} | authorized status (queued/fetching/processing/ready/error/cancelled/expired), progress, counts, resolved commit |
| DELETE /api/v1/jobs/{id} | authorized cancel and schedule cleanup |
| GET /api/v1/jobs/{id}/result | paged preview or capped download via separate stream, stats and omission metadata |
| GET /healthz | service health only, no private details |

Use JSON error envelope with error code, safe message, request ID; no raw upstream error paths or credentials. Include schema_version, repository/commit, settings and deterministic output metadata. Scope capabilities/identifier to originating session or high-entropy token sent in header or same-site secure cookie, never logs or URL query parameters. No ID-only access. Result content must be escaped as text (never untrusted HTML). Use safe filenames, content type and download headers.

## Milestone 1 — Remote acquisition and isolation

- [ ] Design remote retrieval service for public GitHub only. Strict parse allowed owner/repo and ref; accept only validated github.com HTTPS input, no userinfo, arbitrary ports, schemes, hosts, raw IPs, local paths or user-controlled Git options.
- [ ] Resolve ref to immutable commit with trusted upstream APIs; build fetch URL internally. Restrict outbound DNS/egress and validated redirects to required upstream endpoints, block loopback/private/link-local/metadata destinations; no global credentials, SSH, hooks, submodules, LFS filters or repo build/test execution. If using Git, isolate config/environment and specify argument array, no shell. Prefer bounded archive download where compatible.
- [ ] Enforce compressed/uncompressed byte, file count, depth, name length, per-file and time limits during fetch/extraction (not after exhaustion), reject archive path traversal, absolute paths, device entries, symlink/hardlink escapes and decompression bombs. Never unpack into shared project directories. Allow no repo-selected runtime/config access.
- [ ] Use job-specific temporary root and cache; non-root isolated worker, read-only base, constrained CPU/memory/disk/egress, no host secrets/mounts. Remove workspace on success, timeout, cancel and failure; crash janitor with hard TTL. Process fixtures locally in tests, no real remote code.
- [ ] Decide and document initial configurable caps, e.g. 50 MiB downloaded, 200 MiB expanded, 10k files, 2 MiB/file, 60s job deadline, 10 MiB result, 15-minute result lifetime. These are starting policy proposals, not measured capacity. Benchmark and adjust before exposure; fail safely with clear limit diagnostics.

**Acceptance:** known public repo at a fixed commit produces correct snapshot via same core as local CCP; hostile archives/URLs/ref strings rejected, no command execution, data or credentials outside job root, cleanup verified including failure.

## Milestone 2 — Bounded API and worker

- [ ] Implement job state machine, validated schema, bounded queue, worker slots, cancellation/deadline and idempotent cleanup; return 429/503 when saturated rather than unbounded resource use. No cross-job cache until privacy and cache keys are reviewed.
- [ ] Run shared core without default features as appropriate, ignore all untrusted repo configuration, enforce secret-aware output policy and filters. Counts of redacted/omitted sources returned; sensitive matches never logged. Warn detection is incomplete.
- [ ] Stream/limit output and preview pagination; preserve valid structured formats or reject excessive output. Provide safe downloads and share same output contract as CLI. Treat repository code as untrusted content, never execute or render arbitrary HTML.
- [ ] Implement authorization for every job route, CORS restrictive same-origin, CSRF defense if cookie-based, HTTPS, request/rate limits per session/IP and global concurrency, safe log redaction; no secrets in telemetry. Enforce result TTL and user cancellation.
- [ ] Tests: invalid schema, queue overload, concurrent/cancelled/expired jobs, rate limit, isolation/cross-job access, SSRF/redirects/DNS rebinding defenses, malicious archive, HTML/XSS payload, secret via snapshot/download, no unbounded CPU/memory. Load-test on fixed fixtures; record p50/p95, concurrent jobs, bytes, memory, error/cancel rates and host limits.

**Acceptance:** two independent clients submit fixture jobs; only authorized client sees result, correct counts/formats, cancellation and quota behave; restarts and expiry clean artifacts.

## Milestone 3 — Web experience and browser editor

- [ ] Build repository input with optional ref, usable defaults and include/exclude controls; format selection, progress, cancel/retry, actionable errors and resolved commit, stats, omissions and bounded output preview.
- [ ] Copy/download selected output, clear behavior for oversized results; accessible keyboard/focus, responsive layouts, original CCP design rather than replicating Repomix's exact interface.
- [ ] Build the browser editor using shared blueprint contracts and fixtures; integrate browser-local blueprint import/export and ZIP materialization where validated. Keep raw text and visual tree synchronization and undo/redo. Do not embed or assume control over native file managers. Optional handoff to an installed CCP application is deferred until the web GUI is implemented and its security model reviewed. For ZIP: path-safe entries, no symlinks, size cap, preserve intentional empty directories, reject collisions and omitted binary bytes or explicitly skip them.
- [ ] Document when network is used and which data reaches server, job lifetime, cancellation/deletion policy and public-only restrictions. No silent upload of user local files. Add optional client-side secret warning before export.
- [ ] Test complete flows (public pack fixture, filters, ref, all formats, editor import/edit/export/reimport, artifact expiry, failures, mobile viewport) with real browser E2E, mock upstream in CI.

**Acceptance:** visitor unfamiliar with CLI can produce and download filtered context; edit/export a .tree without installation; data handling is transparent, UI cannot expose another session's outputs.

## Milestone 4 — Safe deployment and public beta

- [ ] Supply reproducible local development setup, production build/container, pinned dependencies, non-root runtime, restricted worker permissions, no default secrets. Start on a minimal host with TLS, limited concurrency and explicit budget; hosting provider/domain is a maintainer decision.
- [ ] Document deploy/rollback, health checks, alerting for queue/storage/memory/CPU, abuse controls, data retention and removal, incident procedures and dependency updates. Metrics must not collect source, keys, private paths or job access tokens.
- [ ] Run isolation tests in actual deployment environment before enabling public access; confirm rate/size/time caps and cleanup under failure/load. Document observed capacity, cost assumptions and operational limitations; do not promise uptime.
- [ ] Publish README demo link only once live and validated; update changelog and third-party notices. Review dependency licenses and do not copy Repomix assets. Maintain local CLI/MCP/native editor independence.

**Release gate:** deployed staging passes end-to-end public-repo and editor scenarios, security and abuse tests, cancellation/cleanup, accessibility and reproducible release/rollback. Maintainer approves public deployment configuration and retention choices before opening public access.

**Deferred:** auth/private repos (separate token and tenant isolation design), uploads of folders, browser offline repository acquisition, public hosted MCP, persistent search indexes, embeddings/LLM, accounts, collaboration, paid services and remote settings synchronization. Evaluate each against actual adoption and costs.

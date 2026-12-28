# 01 — Shared Rust core and service contracts

[Roadmap index](05-TUI_ROADMAP.md) · Next: [MCP server](02-mcp-server.md)

**Status:** planned. **Goal:** expose stable, typed application operations over CCP's existing library, not a rewrite or an immediate multi-crate migration. Deliver parity with the current CLI before adding interfaces. Baseline: `c79b2bd`.

## Current architecture

- [src/lib.rs](../src/lib.rs) already exposes snapshot, parsing, rendering, scaffolding, file inspection, statistics, secret detection, templates, search and LLM modules.
- [src/main.rs](../src/main.rs) owns orchestration (`run_copy`, `run_reverse`, `run_generate`, `run_index`, `run_search`), printing, CLI config, and lazy embedding-provider initialization.
- [src/search/index/mod.rs](../src/search/index/mod.rs), [src/search_json.rs](../src/search_json.rs) and [src/explain_cli.rs](../src/explain_cli.rs) are the existing retrieval and serialization integration points.
- [src/parser.rs](../src/parser.rs), [src/render/tree_def.rs](../src/render/tree_def.rs), [src/scaffold.rs](../src/scaffold.rs) and [src/template.rs](../src/template.rs) establish blueprint behavior to preserve.
- [src/config.rs](../src/config.rs), [src/setup_cli.rs](../src/setup_cli.rs), [src/setup_preferences.rs](../src/setup_preferences.rs) and [src/doctor.rs](../src/doctor.rs) establish local settings and readiness. Do not move the setup UI into the common core.
- [Cargo.toml](../Cargo.toml) already supports optional clipboard and semantic-fastembed features. Preserve ordinary and lexical-only installation.

## Intended structure and contracts

Keep the root `ccp_tree` package and binary names. Introduce a library module such as `src/services/` with submodules for context, search, blueprint and policy; promote only useful orchestration. Later adapter crates may depend on the root library with default features disabled. Introduce a Cargo workspace only when needed and verify packaging first. Do not reorganize the whole repository for cosmetic reasons.

Names below are proposed, not promises of Rust signatures. Implement requests and responses as typed structs/enums, separate from Clap, stable serializable DTOs at boundaries, and shared validation.

| Operation | Request / result |
| --- | --- |
| snapshot | approved root, filters, format, content policy, budget → rendered bytes/artifact, stats, omissions, warnings |
| list/read | scoped relative path, cursor or line range → bounded entries or text with source location |
| stats | snapshot scope → file/dir/line/byte and optional token totals |
| index/status | root, explicit cache, scan/embed options → counts, repository identity, schema, freshness limitations |
| search | query, mode, limit, path filter → ranked evidence with path, line ranges, symbol, channel ranks when applicable |
| blueprint parse/validate | text or logical nodes → model and diagnostics with line/path |
| blueprint serialize/reverse | validated nodes or approved snapshot → canonical .tree |
| scaffold plan/apply | model, selected destination, overwrite policy → dry-run changes, then explicit application report |
| doctor | trusted settings and root → structured readiness results without network or writes |

Library operations must not change process CWD/global environment, print, prompt, open clipboard, run update checks, implicitly download assets, or contact providers. Error classes: invalid request, denied path, unsupported feature, not ready, conflict/stale plan, limit exceeded, cancelled, I/O/internal. Convert these at adapter boundaries; no raw secrets or host paths in remote errors. Use explicit context (root, cache directory, policy, budget, cancellation, optional progress observer), not global mutable settings. Preserve current CLI behavior where a new strict adapter policy intentionally differs.

## Milestone 1 — Characterize behavior and extract context services

- [ ] Record baseline tests and snapshots for Markdown, XML, JSON, raw, structure, reverse and token/line statistics. Include ignore rules, Unicode, notebooks, binary/oversized files, hidden files and precedence.
- [ ] Introduce context options independent of Clap, reusing WalkOptions, ContentOptions and FileInspectionCache; preserve deterministic ordering and avoid repeated reads.
- [ ] Make snapshot/render/stats/secret scan return typed results and warnings. Keep stdout, clipboard, file writes and update notifications in CLI.
- [ ] Add output-budget handling with explicit truncation/omission metadata; fail if an indivisible output cannot fit, never silently return malformed JSON/XML.
- [ ] Route CLI through extracted functions. Preserve output and exit behavior.

**Acceptance:** existing fixture outputs and tests unchanged, equivalent new service/CLI results, explicit budget errors, no writes/network on read-only calls.

## Milestone 2 — Workspace and retrieval services

- [ ] Introduce an explicit scoped workspace policy: resolve an approved root once; reject absolute, parent, drive/UNC, NUL and symlink escape paths (including descendants at read/write time). Treat untrusted roots as data; never execute config, hooks, shell commands or native libraries selected by a project.
- [ ] Allow trusted CLI settings to behave as before; restricted adapters use explicit policy, ignore unsafe config fields, and keep caches outside the source tree. Do not assume canonicalization alone prevents races; use safe directory-relative access or reject symlinks plus recheck and document residual OS isolation needs.
- [ ] Define filtered file list/read using the same ignore/deny rules as snapshot; add candidate-secret detection and blocking/redaction policy, with counts/types but never values in diagnostics. Explicit policy must not be bypassed by convenience tools or user filters.
- [ ] Lift index location, synchronization, search mode handling, JSON DTOs and lazy provider construction into library services. Preserve BM25, exact cosine, RRF, schema migrations and source ranges; do not replace algorithms.
- [ ] Lexical is always usable without embedding assets. Semantic/hybrid must return structured missing-feature/assets/index errors, not silently change mode. No LLM provider required.
- [ ] Use bounded work, concurrency limits, validated result limits and cancellation; serialize index writers per workspace and preserve SQLite consistency. Do not promise freshness from a timestamp alone.
- [ ] Expose doctor checks as data where adapters need them, preserving CLI text, codes and offline guarantees.

**Acceptance:** lexical-only build succeeds; fixture results match existing JSON and rankings; cancellation, stale/partial indexes, traversal, symlink escape, denied secrets, oversized responses and concurrent index writes tested. Restriction applies to search snippets and cached artifacts as well as raw files.

## Milestone 3 — Blueprint model and safe generation

- [ ] Reuse TreeNode and existing indentation grammar. Define serializable model with directory/file kinds, content state (empty/text/omitted binary or oversized), stable UI-neutral identity via relative paths, and structured diagnostics. If parser changes are required, preserve compatible syntax and document any new format version.
- [ ] Validate duplicate paths, invalid names, case collisions on applicable targets, file/dir conflicts, traversal, unsupported placeholders and excessive depth/count/size. Never treat metadata markers as recovered binary bytes.
- [ ] Separate pure parse/serialize/validate from disk inspection/planning and apply. Build a structured plan listing creates, skips, conflicts, and explicit overwrites, with a plan identity and destination state fingerprint.
- [ ] Apply only after confirmation, destination revalidation and stale-plan check; reject symlinks and unexpected changes. Never delete unrelated files; no automatic destructive changes. On partial I/O failure report applied and remaining work, clean temp files, and do not claim atomic directory-wide rollback unless implemented.
- [ ] Add fixtures for reverse → parse → serialize → generate → snapshot. Preserve supported text/multiline and Unicode; distinguish semantic round-trip from byte equivalence for intentionally omitted content.

**Acceptance:** preview never writes, safe nonconflicting generation matches current behavior, new strict preview/apply detects drift, validates malicious input, and handles denied permissions, cancellation and failure injection.

## Milestone 4 — Compatibility and release

- [ ] Add integration contract fixtures reusable by MCP/native blueprint editing/web; document request schemas, policy differences, error and feature semantics.
- [ ] Re-run standard and no-default-feature checks; verify CLI help, man pages, setup PTY, AUR/Nix packaging assumptions, clean lexical install, and documented release workflows.
- [ ] Benchmark representative snapshot and indexed search on fixed fixtures against the baseline (time, memory, bytes, ranks). Record hardware, features and repeat counts; investigate regressions, avoid invented thresholds/results.
- [ ] Review new dependencies and third-party notices; update README only for actual shipped behavior.

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo test --all-targets --no-default-features
bash scripts/smoke-clean-install.sh
python3 scripts/test-setup-pty.py target/debug/ccp
```

**Release gate:** CLI parity and all relevant tests pass with recorded evidence; no adapter is required for existing users; no unresolved workspace-escape or data-leak regression. Mark individual milestones only after verification.

**Non-goals:** new search algorithms, forced workspace migration, multi-project memory, provider redesign, GUI, network hosting. These belong in separate plans.

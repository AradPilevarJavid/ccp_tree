# Changelog

## Unreleased

- Add `ccp edit` on Linux for previewing and saving blueprint changes made in
  a native file manager, with content-linked placeholders by default.

- Add an opt-in local MCP server for filtered repository browsing, source reads,
  snapshot and blueprint artifacts, blueprint validation, and indexed code
  retrieval over stdio. Index writes require explicit startup approval.

## [2.1.0] - 2026-12-25

### Added

- **Language-aware `ccp clean` command** for removing generated artifacts from
  JavaScript/TypeScript, Rust, Python, Java, C/C++, and .NET projects with
  automatic marker detection or explicit `--lang` selection, aliases, and
  repeatable selection.
- **Extensible typed `[clean]` configuration** in `.ccprc` for additional
  targets, exclusions, enabling/disabling built-in ecosystems, custom
  detection markers, and custom ecosystems, with alias normalization, validation
  with file-path context, and per-field local/global merge precedence.
- **Cleanup controls and safety** including dry-run previews, dependency
  removal only with `--deps`, recursive nested-project discovery, explicit
  interactive confirmation or `--yes` authorization, non-interactive refusal,
  symlink and traversal prevention, boundary revalidation before deletion,
  protection for source files/directories, lockfiles, VCS metadata, essential
  configuration, and ecosystem detection markers, and partial/error reporting
  with nonzero exit on failures.
- **Cleanup documentation and manual page** with built-in ecosystem behavior,
  configuration schema, safety guarantees, examples, updated README, `.ccprc`
  sample, and CI-packaged `ccp-clean(1)` manual page.
- Coverage of cleanup patterns, rule resolution, config merging, planning,
  deletion safety, CLI prompts, dry-run behavior, recursion, dependencies,
  custom ecosystems, symlinks, and protected paths.
- Offline `ccp setup` and `ccp setup llm` wizard for manually saving Ollama or
  OpenAI-compatible provider settings to the user config while preserving
  comments and unrelated preferences.
- Consent-based model discovery and fixed-prompt verification, with optional
  masked OS keyring storage and environment-variable credentials.
- `ccp setup search` for global local-model and runtime preferences and
  `ccp doctor` for offline configuration, asset, runtime, index, and vector diagnostics.
- Pseudo-terminal coverage of provider setup, navigation, cancellation, and
  failed connections.

## [2.0.0] - 2026-12-17

### Added

- **Local repository scanning and incremental indexing** with ignore-aware
  traversal, content hashes, hidden-file and exclusion controls, size limits,
  symlink protection, and a reusable scanner API.
- **Tree-sitter parsing and symbol-aware code chunks** for Rust, Python,
  JavaScript/JSX, TypeScript, and TSX, with exact source line ranges, doc
  comments, deterministic splitting of large declarations, parser diagnostics,
  and text-chunk fallback for other indexed source extensions.
- **Versioned SQLite persistence and migrations** using bundled SQLite and
  FTS5, with atomic updates, rollback on failure, schema version 2 vector
  migration, and `ccp index --status` and `--rebuild`.
- **BM25 lexical retrieval** over indexed chunks with prefix and phrase
  queries, path filters, result limits, deterministic ordering, snippets, and
  `ccp search --lexical-only`.
- **Local semantic retrieval** using the pinned quantized Jina Embeddings v2
  Base Code model through FastEmbed and ONNX Runtime, exact cosine similarity,
  incremental embedding synchronization, `--reembed`, and model/runtime
  provisioning controls.
- **Hybrid retrieval with Reciprocal Rank Fusion** as the default search mode,
  with `--rrf-k` smoothing, `--lexical-only` and `--semantic-only` modes, a
  versioned evaluation dataset, and a reproducible performance report.
- **Optional LLM explanations** through `ccp explain` with local Ollama and
  OpenAI-compatible providers, explicit provider selection, `--allow-remote`
  consent for remote endpoints, bounded context, citation validation, and
  `[llm]` configuration. Indexing and ordinary search never invoke an LLM.
- **Versioned JSON search output** via `ccp search --json` (schema version 1)
  with ranked paths, line ranges, symbols, scores, and channel ranks.
- **Line-count output** via `-l` / `--lines` to print the number of lines of
  code and exit.
- **Standalone manual pages** for `ccp-index`, `ccp-search`, and `ccp-explain`,
  plus a complete combined `ccp(1)` manual and updated CLI help.
- **Release and validation tooling**: clean lexical-install smoke test,
  no-default-features test job, macOS lexical CI job, search benchmarks, and
  hybrid retrieval evaluation.

### Changed

- Relicensed the project from MIT to **GPL-3.0-or-later** and updated Cargo
  metadata, README, `flake.nix`, and AUR packaging to match.
- Default features now enable `clipboard` and `semantic-fastembed`; lexical-only
  builds are available with `--no-default-features` (optionally with
  `--features clipboard`).
- Rewrote the README as user-facing documentation for local-first project
  context and code search, and moved unfinished ideas to `ROADMAP.md`.
- Excluded `skills/` directories by default in snapshots and scans.
- Update notifications are skipped for `index`, `search`, and `explain`.
- Clarified RRF smoothing behavior in `ccp search --help`.
- Documented supported languages, chunking behavior, indexing storage, model
  provisioning, offline behavior, privacy, recovery, and troubleshooting.
- Preserved the validation distinction: hybrid search checks were run on
  x86-64 Linux, while macOS CI runs lexical-only build and test checks.

### Fixed

- Resolved the macOS lexical build validation failure and made the explicit
  index path assertion portable.
- Added tests verifying that indexing and search never invoke an LLM and that
  complete man pages are generated.

## [1.3.0] - 2026-12-08

### Added
- XML output format via `--xml` (or `xml = true` in `.ccprc`), emitting the project
  tree, statistics, Git metadata, and file contents as a structured XML document.
- JSON output format via `--json` (or `json = true` in `.ccprc`), emitting the same
  snapshot as a JSON document for programmatic consumption.

## [1.2.0] - 2026-10-13

### Added
- Add `--file-type <EXTENSION>` to include files by their final extension while preserving the directories needed to reach them.
- Support file-type filtering in `.ccprc` and the `ccp reverse` subcommand, with command-line values taking precedence over configuration.

### Changed
- Explicitly requested file types can bypass matching built-in file-extension exclusions while existing user exclusions and ignore rules remain in effect.

## [1.1.3] - 2026-09-29

### Added
- Automatic best-effort update notifications from crates.io.
- `ccp update` to install the latest release with Cargo.

## [1.1.2] - 2026-09-27

### Changed
- Security analysis is now opt-in via `--security-scan` and disabled by default.

## [1.1.1] - 2026-09-27

### Changed
- Reuse inspected file contents across secret scanning, statistics, and rendering.
- Reduce repeated file reads and metadata lookups during snapshot generation.

## [1.1.0] - 2026-09-27

### Changed
- Tokenization is opt-in and only runs when `-t` / `--tokens` is provided.
- Normal snapshot and structure output no longer computes or displays token counts.
- Configuration files can no longer enable tokenization implicitly.

## [1.0.0] - 2026-08-17

### Added
- **Project statistics** for Markdown and structure output: files, directories, lines, size, and accurate `o200k_base` token count.
- **Git metadata** in Markdown snapshots: branch, commit hash, and remote URL when inside a Git repository.
- **Secret scanning** before exporting file contents. Warns about private keys, AWS access keys, GitHub/GitLab tokens, OpenAI/Google/Stripe/Slack keys, JWTs, authorization headers, and credential assignments without printing secret values.
  - Added `--no-secret-scan` to disable warnings.
- **MIME-aware binary handling** using content signatures (`infer`) and extension fallback.
  - Binary and oversized files now include MIME type, detection method, size, and detected extension in output.
  - Added UTF-16 text decoding with BOM support.
- **Configuration file support** via local `./.ccprc` and global `~/.ccprc`.
  - Configurable: templates dir, clipboard, exclusions, max size/chars, head/tail, from-end, tokens, output modes, verbosity, force, and more.
  - Added `--no-clipboard` flag to override clipboard enabled in config.
- **Jupyter notebook (.ipynb) rendering** to clean Markdown cells with code, outputs, errors, and rich results.
- **New built-in templates**: C, C++, Go, Java, Node.js, React, Ruby, Rust, TypeScript, and Web.
- **Man page generation** via new `ccp-mangen` binary.
- **Arch Linux AUR package support** with `aur/PKGBUILD`.
- **Content limiting options**:
  - `--max-chars <CHARS>` — limit characters per file.
  - `--head <LINES>` — include only first N lines.
  - `--tail <LINES>` — include only last N lines.
- **Token count flag** `-t` / `--tokens` for snapshot and reverse modes.

### Changed
- `-r` short flag now means `--from-end` (apply character limits from the end of a file). Raw output is available via `--raw`.
- Markdown snapshots now start with a statistics header followed by the project structure and file contents.
- `--structure` output now includes statistics.
- Binary and oversized file markers now contain MIME metadata instead of a generic message.
- Reverse `.tree` definitions now include MIME metadata for binary/oversized files.
- Codebase modularized into separate modules for CLI, config, file handling, Git, parser, renderers, scaffolding, secret scanning, statistics, templates, and tree operations.
- Added `Cargo.lock` for reproducible builds.

### Fixed
- Raw output no longer conflicts with `-s` when using `--raw` explicitly; validation added for incompatible output modes.




## [0.1.5]

### Changed
- Updated project roadmap(The roadmap is actually fabulous) and documentation.

## [0.1.4]

### Added
- Official Arch Linux AUR package support.
- PKGBUILD and .SRCINFO for installing `ccp_tree` from the AUR.

### Changed
- Added Cargo.lock to the repository for reproducible builds.
- Improved packaging workflow and release process.


## [0.1.3]
added --raw: this option outputs raw file contents without a directory tree. The tool doesn't use many tokens even by default, but if you want to be extremely token‑friendly, use `--raw`.



## [0.1.2]
### Fixed
- **Adaptive Markdown fences** – Previously, all file contents were wrapped in a hardcoded triple‑backtick code block (`` ``` ``). If a source file itself contained a line of consecutive backticks , the outer fence would close prematurely, breaking the output and possibly confusing an AI. Now, the tool scans each file’s content for the longest run of consecutive backtick characters and uses a fence one character longer than that run(for instance if you have 3 backticks inside your file the tool would wrap it inside four backticks). This ensures the block never closes unexpectedly, no matter how many nested backtick fences the file contains. The fix is applied to both the full Markdown snapshot and the `--structure` tree output.
- No performance regression: the scan is a single O(n) pass over the already‑in‑memory content and adds only microseconds per file.The program remains rust-fast :)

  
## [0.1.1]
- Added `--reverse` mode to produce reusable `.tree` definitions.
- Added `ccp generate` / `ccp create` commands to scaffold projects from `.tree` files.
- Built‑in template support (`python`) and custom template directories.
- Clipboard support (optional `-c` flag).
- Colored tree preview via `--dry-run`.

## [0.1.0]
- Initial public release: snapshot a directory into Markdown (full content + tree) or a simple tree view.

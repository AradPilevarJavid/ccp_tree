# Shared core contracts

`ccp_tree::services` exposes local snapshot, retrieval, readiness, and
blueprint operations for adapters. The CLI resolves its existing configuration
and handles terminal output, Git metadata collection, clipboard, and file
destinations. The shared operations take explicit inputs and do their work
without terminal or network I/O.

| Module | Requests and responses |
| --- | --- |
| `policy` | `Workspace::open` approves a directory, additional deny globs, and a candidate-secret policy. |
| `context` | `snapshot` takes traversal filters, content limits, an output format, and an optional byte budget. It returns an artifact with optional statistics, omission reasons, and candidate-secret locations and types. `list` pages repository-relative files using an exclusive path cursor. `read` returns a bounded one-based, inclusive line range. |
| `retrieval` | `WorkspaceIndex` takes an approved workspace, a separate application-owned cache directory, and an `IndexRequest`. `status` and `synchronize` return counts and the index schema. `SearchRequest` selects lexical, semantic, or hybrid ranking, a query, a result limit, and an optional scoped path filter. |
| `readiness` | `inspect` takes a local root, an index cache choice, and model and runtime paths. Its report distinguishes absent and failed checks from ready and unsupported ones. `check_provider` validates trusted settings and asks the caller for an offline credential check. |
| `blueprint` | `parse`, `reverse`, and `validate` return relative-path models and diagnostics. `serialize` writes canonical two-space tree syntax to memory. `plan` previews the changes under an approved directory and optional relative target. `apply` requires the reviewed plan ID and reports changes processed and remaining work. |

## Workspace scope

Use `Workspace` and `WorkspaceIndex` for repositories selected through an
adapter. Source reads reject absolute paths, parent segments, drive and UNC
paths, and symlink aliases. The walker uses in-tree ignore files and explicit
filters. Global and parent ignore files, project preferences, and Git metadata
are outside this scope. Common credential paths, including `.env` files, and
the adapter's deny globs apply independently of caller filters.

The default secret policy omits files with candidate credentials. The redaction
policy replaces candidate lines and also omits private-key files. These checks
use CCP's candidate patterns and cover the captured text before content
truncation or indexing. Restricted notebook exports omit notebook text because
interpreting fields and JSON escapes can change what a subsequent recipient sees.
Trusted CLI snapshots still support the notebook renderer. The index saves
admitted text and is namespaced by the workspace policy and index settings.
The application owns that cache and supplies trusted runtime and model paths
outside the workspace. Cached source describes the time of indexing.

Unix scoped source opens walk directory descriptors with no-follow flags. Ignore
file traversal, portable filesystem checks, SQLite cache access, and scaffold
writes also depend on path rechecks. Give the adapter an OS-isolated workspace
and private cache when another process can mutate the relevant directories
concurrently. Scoped operations are bounded, and cancellation takes effect at
work boundaries, such as between files or embedding batches. A database
statement or inference call can finish before observing cancellation.

A snapshot byte limit removes complete file sections and reports each omission.
It returns `LimitExceeded` if the remaining document cannot fit. Source reads
and search excerpt budgets require the selected data to fit. Semantic and
hybrid modes require saved vectors and explicitly selected local assets. With
the semantic feature disabled, they return `UnsupportedFeature`. A saved
index has unknown working-tree freshness.

## Scaffold review

Blueprint validation rejects unsafe path names, duplicates, missing parents,
file/directory conflicts, and case collisions for case-insensitive targets.
Binary and oversized source entries have explicit omitted content states.
Generation skips those entries. Canonical literal blocks preserve text
indentation and final newlines. Reverse normalizes CRLF to LF.

Preview is read-only. The reviewed plan includes creates, kept directories,
skips, conflicts, and explicit file overwrites. Application rechecks the
destination and uses same-directory temporary files for individual writes.
A stale or conflicting plan fails before application. A failure during
application can leave earlier changes in place, with the rest listed in the
report. Directory/file replacement and directory-wide rollback are outside
this strict contract. The existing CLI scaffold path retains its legacy
prompt and force behavior.

## Errors and compatibility

For remote responses, expose `ServiceError.kind`, `ServiceError.message`,
and its optional prerequisite.
Local debug diagnostics can contain paths in the error chain. Readiness check
details are skipped during serialization. Current CLI search JSON retains its
version 1 schema and field ordering. The library evidence includes excerpt
text when present.

[Contract fixtures](../tests/shared_core.rs) compare the CLI and shared
renderers against pre-extraction outputs and exercise workspace, retrieval,
and scaffold behavior. The performance comparison uses the same deterministic
corpus with two Linux binaries. [Benchmark script](shared-core-benchmark.py)

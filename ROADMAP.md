# ccp Roadmap

This file lists future ideas that are **not implemented** in ccp v2.0.0. The
completed hybrid code-search milestones are documented in
[CHANGELOG.md](CHANGELOG.md).

## Code search

- Optional LLM reranking of a bounded candidate set, disabled by default and
  measured against the non-LLM baseline.
- Cross-file semantic analysis: type resolution, call graphs, symbol reference
  tracking, unused-code detection, and test/documentation relationships.
- Graph traversal and project analysis: dependency relationships, import cycle
  detection, duplicate-code detection, and multi-project graphs.
- Additional platform validation for hybrid search on macOS and Windows.
- HNSW or another approximate vector index only if benchmarks show that exact
  cosine search is insufficient.

## Integrations and context tooling

- A local Model Context Protocol (MCP) server and an AI skill/agent-instruction
  bundle.
- IDE integrations, starting with a thin VS Code extension after an MCP
  workflow is useful.
- Task-aware context selection with token-budgeted context bundles and
  reproducible selection reasons.
- A context quality evaluator and benchmark for selected context.
- Portable project memory that is independent of a single AI provider or IDE.

## Other ideas

- Scan remote Git repositories without cloning them manually.
- Improve binary-file detection with checksums.
- Additional security policies for context export, such as deny-lists,
  allow-lists, and redaction.
- Additional templates and template validation.

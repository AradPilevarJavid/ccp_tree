# CCP roadmap

## Active direction — CCP beyond the CLI

**Status:** Shared core and the local MCP server are implemented and verified on Linux. Roadmap 03 is unfinished and needs human review and polish. The web platform remains planned. Baseline: `c79b2bd01eb4f16b134426c62525f056cee2aedf` (guided terminal setup completed in source; see validation record below). The interface milestones are tracked in the linked roadmaps.

CCP will remain a local-first Rust toolkit for repository context, reversible project blueprints, and hybrid code retrieval. Extend its reach to AI agents, desktop users, and browsers without replacing the CLI or duplicating its engine.

| Order | Roadmap | First usable outcome |
| --- | --- | --- |
| 1 | [Shared core and service contracts](01-shared-core.md) | Existing CLI and new adapters share typed, tested operations; no behavior regression. |
| 2 | [Local MCP server](02-mcp-server.md) | An agent can securely discover a repository, pack context and retrieve relevant source through MCP. |
| 3 | [Native .tree editing via `ccp edit`](03-tree-editor.md) | A user can edit a blueprint in their default file manager, preserve its contents without full materialization, preview and confirm changes. |
| 4 | [Web platform](04-web-platform.md) | Browser users can edit blueprints and pack public GitHub repositories without installing CCP. |

Each roadmap is independently testable and has explicit non-goals and a release gate. Complete core contracts before implementing adapters. Ship MCP independently; the editor and hosted web service must not block it. Native editing and the later browser editor reuse core blueprint contracts; no standalone desktop frontend is required. Native handoff from the web app is deferred until the web GUI exists. A thin VS Code context-copy extension is future work. No version numbers or deployment deadlines are promised yet.

### Architecture

```mermaid
flowchart TD
    CLI[CLI and setup TUI] --> Core[Shared Rust services]
    MCP[Local MCP stdio adapter] --> Core
    Native[Native file manager] --> Edit[CCP edit session]
    Edit --> Core
    Web[Web API and isolated workers] --> Core
    Browser[Browser editor] -->|local WASM or explicit API opt-in| Core
    Core --> Snapshot[Snapshot / render / statistics]
    Core --> Search[Index / lexical / semantic / hybrid]
    Core --> Blueprint[Parse / validate / plan / scaffold]
    Core --> Policy[Workspace and export policy]
```

### Rules for implementation

- The latest source and tests are authoritative; inspect them before starting a milestone. Proposed file names are not existing APIs.
- Keep bare `ccp`, configuration precedence, output schemas, existing installation methods, and lexical-only builds compatible.
- Keep terminal I/O, network serving, GUI state, clipboard, and update checks at adapter boundaries. Core functions return data/errors rather than printing or prompting.
- Local-first by default: no remote calls, model downloads, source upload, or credential transfer without explicit purpose and authorization. Hosted public repository processing is a separate trust boundary.
- Use bounded workspaces, safe path handling, explicit consent for writes, secret-aware export, deterministic outputs, cancellation and resource limits.
- Keep heavyweight dependencies optional or in separate adapter crates. Preserve GPL-3.0-or-later licensing and review dependency notices.
- Implement in small branches/commits. Record real test commands and results, not merely checklist completion. Update this index and the relevant milestone only after acceptance is met. Follow [CONTRIBUTING.md](../CONTRIBUTING.md) and [SECURITY.md](../SECURITY.md).
- References for inspiration, not dependencies or UI templates: [Repomix](https://github.com/yamadashy/repomix), [its MCP documentation](https://repomix.com/guide/mcp-server), and [its web app](https://repomix.com/). Prefer CCP's indexed retrieval and reversible blueprints over copying another project's implementation.

### Completed work and future backlog

The guided terminal setup plan and its original validation record are retained below. The MCP and remote repository ideas in the historical backlog are now covered by the active roadmaps; other backlog items remain deferred.

## Guided terminal setup

**Status** · All four milestones implemented. The baseline is
[v2.0.0](../CHANGELOG.md). See the [README](../README.md) for command usage.

A developer with an OpenAI-compatible endpoint and a key should be able to
configure CCP without editing TOML, find out whether the current repository
is ready for explanations, and see the next command to run. A developer who
only wants snapshots or local search should never have to open the wizard.

This project has four milestones. Each delivers a testable change. Reuse
the existing provider clients, configuration rules and search index. Keep
the work bounded by leaving model hosting, downloads, provider profiles and
an interactive chat interface out of this release.

### Command contract

| Command | What the user gets |
| --- | --- |
| `ccp setup` | Choose **Set up automatically (Recommended)**, **Configure manually**, or **Skip for now**. Automatic setup proposes an installed model from default local Ollama and requires confirmation. Manual setup shows the current provider and search status before opening either wizard. |
| `ccp setup llm` | Open the provider wizard directly. Reopen it to change or verify settings. |
| `ccp setup search` | Check local prerequisites and configure paths for semantic search. |
| `ccp doctor` | Print a read-only, offline summary with a specific fix for each failed check. |

Keep bare `ccp` writing snapshots to stdout. Never launch setup from a normal
command. When a provider is missing, include `ccp setup llm` in the existing
error. Keep CLI flags and hand-edited configuration usable independently.

### Manual provider setup

1. **Choose a provider.** Offer OpenAI-compatible HTTPS, local Ollama and
   Skip. Show the current choice on repeat runs. Skip leaves settings intact.
2. **Connect.** Ask for a base URL and show the exact destination. For a
   remote provider, detect whether `OPENAI_API_KEY` is set and allow a
   different variable name. For Ollama, offer the existing loopback default
   and explain how to keep inference local with `OLLAMA_NO_CLOUD=1`.
3. **Choose a model.** Offer discovery with permission or manual entry.
   Allow filtering a long list. A successful listing only proves that the
   provider returned a list. Offer a separate, optional model test using a
   fixed short prompt. Explain that the provider may charge for it.
4. **Review and save.** Show the destination, model, credential source,
   verification status and file to change. Keep timeout, chunk limit and
   context budget under Advanced. Save only after confirmation.

Example after saving a verified provider in a repository without vectors:

```text
Provider       Verified   api.example.com/v1 · example-model
Credentials    Available  OPENAI_API_KEY
Preferences    Saved      ~/.ccprc
Local search   Incomplete Embeddings are missing for this repository

Next   ccp index --embeddings
```

Show that command only when the model assets and runtime are ready. If they
are missing, suggest `ccp setup search` first. Once all checks pass, show an
example such as `ccp explain "Where is configuration loaded?" --allow-remote`
for a remote provider. Omit the flag for Ollama. Never execute the example.

## Milestone 1 — A usable offline wizard

**Outcome** · A user can configure either provider manually and safely
reopen the wizard. This is the first usable release slice.

- [x] Add setup routing in [src/cli.rs](../src/cli.rs) and
      [src/main.rs](../src/main.rs). Skip update checks. Initially expose
      only the provider flow. Add the search choice in milestone 3.
- [x] Use a small Rust prompt library such as `inquire` for selections,
      text input and confirmation. Keep draft state, validation and
      persistence independent of the renderer. Avoid a full-screen event
      loop unless the interaction requires one.
- [x] Support Back, Cancel and keyboard-only completion. Keep valid answers
      on retry. Changing provider clears incompatible draft values. Changing
      endpoint, credentials or model invalidates the relevant test result.
- [x] Read the user file separately from merged project settings. Never
      copy repository defaults into global preferences. Reuse validation in
      [src/config.rs](../src/config.rs) and the existing provider constructors
      where applicable. Keep CLI > global > project > built-in precedence.
- [x] Use `toml_edit` to update only the reviewed fields in `~/.ccprc`.
      Preserve comments, unrelated sections and existing advanced settings.
      Validate the result, detect intervening edits and write through a
      temporary file in the same directory with appropriate permissions.
      Refuse to overwrite malformed input and explain how to repair it.

**Acceptance** · With an isolated home and no network, save a manual model
as unverified, reload it through CCP's configuration loader and confirm a
CLI override still wins. Repeat with an existing commented file. Cancel at
each step and simulate a failed write. The original file must remain intact.

## Milestone 2 — Discovery, credentials and model verification

**Outcome** · Users can verify a model before indexing a repository. A
provider without a listing endpoint remains usable.

- [x] Share endpoint validation and request construction with
      [src/explain_cli.rs](../src/explain_cli.rs) and the LLM clients. Preserve
      HTTPS for remote providers, literal loopback for Ollama, disabled
      redirects and disabled environment proxies. Preserve base paths such
      as `/v1` when appending API routes.
- [x] Before sending credentials, display the destination and request
      purpose. Require explicit permission. Never take a setup destination
      from project configuration. Send no source, file paths or user queries.
- [x] Offer model discovery via `GET {base}/models` or Ollama's
      `GET /api/tags`. Bound response size and time, escape control
      characters and allow manual entry on empty or unsupported listings.
- [x] Test the selected model through the same chat protocol used by
      explanations. Distinguish skipped, listed, verified and failed states.
      On failure offer retry, edit or explicit save as unverified. Give
      actionable messages for authentication, missing model, rate limits,
      timeout and incompatible responses. Keep raw error bodies out of logs.
- [x] Keep environment variables as the portable default. Offer masked
      entry backed by the OS keyring where available. Bind stored keys to
      the approved endpoint and resolve them consistently during explain.
      Never store a key in TOML, command arguments, history or diagnostics.
      If storage fails, offer the environment option. Clean up newly staged
      credentials on cancellation or failed save.

**Acceptance** · Use fake credentials, a mock transport and a fake keyring.
Cover both providers, a missing listing route with a working chat route,
failed authentication, an endpoint change and unavailable keyring storage.
Assert zero requests before consent and inspect test payloads for project
data. A saved provider must still require `--allow-remote` on every remote
explanation and retain the existing disclosure of destination and file ranges.

## Milestone 3 — Local search readiness and diagnostics

**Outcome** · A user can tell why an explanation cannot run and fix the
first missing prerequisite without guessing which subsystem failed.

- [x] Add `ccp setup search` and share its checks with `ccp doctor`.
      Report build features, pinned embedding assets, runtime availability,
      index status and vector consistency separately from provider settings.
      Reuse the index status and model validation APIs. Report unknown when
      a check would require scanning, executing untrusted code or networking.
- [x] Offer the default model cache and a user-selected ONNX Runtime path.
      Add optional global `[search]` settings for `model_dir` and `runtime`
      shared by index, search and explain. Explicit flags win. Never load a
      native library selected by a repository file. Explain any schema change
      before writing settings that older CCP versions cannot read.
- [x] Link to the [asset instructions](../README.md#local-semantic-retrieval)
      when required files are absent. Leave downloads and indexing explicit.
      For lexical-only builds, show the supported keyword workflow and
      identify which features require a different build.
- [x] Keep doctor usable with malformed settings and without a terminal.
      Report the affected file without echoing sensitive values. Exit 0 for
      healthy or intentionally unconfigured features and 1 for a failed
      configured check. Preserve Clap's usage error code 2.

| Condition | Suggested next step |
| --- | --- |
| Local keyword search only, index missing | `ccp index`, then `ccp search "config" --lexical-only` |
| Provider saved, runtime missing | `ccp setup search` |
| Assets ready, index or vectors missing | `ccp index --embeddings` |
| Credential variable unset | Name the variable to set and offer `ccp setup llm` |
| Provider configured, network untested | Offer verification through `ccp setup llm` |

**Acceptance** · Exercise clean, partially configured and ready fixtures
with and without default features. Confirm doctor makes no requests, changes
no files and never claims the working tree is current based on index metadata
alone. Verify all three commands use saved paths and honor explicit overrides.

## Milestone 4 — Terminal reliability and release

**Outcome** · The wizard works in everyday terminals and existing scripts
continue to behave as before.

- [x] Test narrow windows, long URLs, Unicode, keyboard navigation, plain
      text with `NO_COLOR`, EOF and Ctrl-C. Restore terminal input and cursor
      visibility on every exit. Avoid relying on color alone for status.
- [x] With redirected input or output, interactive setup must exit promptly
      with an actionable diagnostic and no changes. Keep `--help` and
      `doctor` available. Check snapshot output and search JSON for regressions.
- [x] Add pseudo-terminal tests for a successful run, Back, cancellation
      and a failed connection followed by manual entry. Use temporary home
      and cache directories. CI must require no real keys or model downloads.
- [x] Update the README quick start, commented `.ccprc`, generated manual
      pages, changelog and dependency notices. Include lockfile updates.
      Document credential replacement, removal and offline setup.
- [x] Run the [contribution checks](../CONTRIBUTING.md) and the additional
      lexical-only test suite below. Record the platforms actually tested.

```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets --all-features
cargo test --no-default-features
bash scripts/smoke-clean-install.sh
```

**Release gate** · From a clean home on Linux, complete both provider flows,
restart CCP and run an explanation against a prepared fixture without
repeating provider or runtime flags. Verify remote consent is still enforced.
Repeat the local-only workflow without configuring a provider. Record any
remaining macOS and Windows limitations before release.

### Validation record

- Linux (Arch, x86_64): `cargo fmt --all -- --check`,
  `cargo clippy --locked --all-targets --all-features -- -D warnings`,
  `cargo test --locked --all-targets --all-features`,
  `cargo test --locked --all-targets --no-default-features`, and
  `bash scripts/smoke-clean-install.sh` passed after completing the Advanced
  review and post-save readiness guidance.
- Linux (Arch, x86_64): the pseudo-terminal suite also passed the Advanced
  validation and cancellation scenarios and confirmed that search paths were
  displayed before saving. The optional semantic gate was not rerun because
  the pinned model files were unavailable.
- Windows: formatting, all-feature Clippy, all-target/all-feature tests and
  lexical-only tests passed.
- Ubuntu WSL: lexical-only and semantic-feature tests passed. The clean lexical
  installation smoke test passed with an isolated home and cache.
- Ubuntu WSL: pseudo-terminal tests passed for both provider flows, long URLs,
  Unicode, Back, cancellation (including masked credentials), input closure, `NO_COLOR`, and failed discovery
  followed by manual entry. Terminal settings and cursor visibility were checked.
- Ubuntu WSL: the optional pseudo-terminal release gate passed with the pinned
  Jina model, ONNX Runtime 1.29.0, and a fixture-only Ollama-compatible server.
  The wizard discovered and verified the model, saved search paths, restarted
  CCP for indexing and diagnostics, and produced a cited explanation without
  provider or runtime arguments. Remote consent is covered by the integration
  tests. No real provider credentials were used.
- macOS and native Windows interactive terminal sessions were not exercised.
  Native keyring behavior depends on the platform store; credential isolation
  and rollback were covered with fake credentials and storage.

Reproduce the terminal checks with `python3 scripts/test-setup-pty.py target/debug/ccp`.
For the optional semantic release gate, append the provisioned model directory
and ONNX Runtime shared-library path.

## Longer-term backlog

These ideas remain independent of the four setup milestones.

### Code search

- Optional LLM reranking of a bounded candidate set, disabled by default and
  measured against the non-LLM baseline.
- Cross-file semantic analysis: type resolution, call graphs, symbol reference
  tracking, unused-code detection, and test/documentation relationships.
- Graph traversal and project analysis: dependency relationships, import cycle
  detection, duplicate-code detection, and multi-project graphs.
- Additional platform validation for hybrid search on macOS and Windows.
- HNSW or another approximate vector index only if benchmarks show that exact
  cosine search is insufficient.

### Integrations and context tooling

- A local Model Context Protocol (MCP) server and an AI skill/agent-instruction
  bundle.
- IDE integrations, starting with a thin VS Code extension after an MCP
  workflow is useful.
- Task-aware context selection with token-budgeted context bundles and
  reproducible selection reasons.
- A context quality evaluator and benchmark for selected context.
- Portable project memory that is independent of a single AI provider or IDE.

### Other ideas

- Scan remote Git repositories without cloning them manually.
- Improve binary-file detection with checksums.
- Additional security policies for context export, such as deny-lists,
  allow-lists, and redaction.
- Additional templates and template validation.

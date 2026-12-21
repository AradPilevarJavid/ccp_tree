# 03 — Graphical .tree editor and desktop application

[Roadmap index](../ROADMAP.md) · Prerequisite: [shared core](01-shared-core.md) · Next: [web platform](04-web-platform.md)

**Status:** planned. Build a graphical, local-first editor for CCP's own reversible .tree blueprints, not simply a frontend that exposes every CLI flag. Users can create projects visually, import existing directories, preview changes and export/generate safely. The same editor UI will run on the web.

## Product scope and architecture

Three-pane editor on desktop: navigable directory tree, selected file content/metadata, and text blueprint or validation/preview panel. Collapse panels for small screens. Keyboard-first, original visual identity, familiar folder and file labels, clear unsaved/invalid states, accessible focus and error messages. No decorative dashboard, authentication, cloud sync, AI chat, full IDE or arbitrary shell.

Preferred stack: Tauri 2 desktop shell + React/TypeScript/Vite shared frontend, Rust library invocation. Evaluate dependency footprint, platform WebView requirements and packaging in a short ADR; [Tauri capabilities](https://v2.tauri.app/security/capabilities/) are relevant to permission design. Proposed layout: `apps/editor` (shared components, document state and bridge interface), `apps/desktop` (native shell/commands), later `apps/web` (browser shell). Select a pinned package manager and lockfile; keep JS and Tauri toolchains out of normal Cargo CLI installation. If a Rust workspace is introduced, set default members carefully; existing cargo install/AUR/Nix flows must still work.

Define an adapter interface for parse, serialize, validate, open, save, reverse, preview/apply and capabilities. Desktop calls Rust through explicit typed Tauri commands with approved root handles, not shelling out. Browser implementation can call pure Rust through WASM or API after feasibility testing; do not maintain a second .tree grammar in TypeScript.

### Document and interaction contracts

- A single canonical validated node document; text editing has a separate buffer and diagnostics until parse succeeds. Invalid text never silently overwrites last valid tree. Switching to visual mode requires resolving invalid text or explicit discard.
- Stable editor-only IDs for selection, undo/redo and rename/move; serialize no transient IDs into .tree. Distinguish empty file, empty directory, text, and omitted binary/oversized content. Round-trip supported grammar; no loss of source due to metadata placeholders.
- Essential interactions: add file/dir, rename, move (keyboard and drag), delete blueprint entries, duplicate, edit text/multiline, select path, expand/collapse, search names, undo/redo. Validate before committing edits.
- Open/import and save/export are explicit. Never edit original imported repository in place by default. Confirm discarding unsaved changes; persistent recovery only local and opt-in. Clipboard is explicit. Do not send document contents to analytics.
- Preview target changes separately from logical document edits. Destructive actions in the blueprint don't mean deletion on disk.

## Milestone 1 — Shared editor prototype

- [ ] Create frontend boundary and typed model/bridge with an isolated fixture implementation for tests. Use actual shared-core parse/validate/serialize for product builds.
- [ ] Render hierarchy and selected file with accessible keyboard navigation, empty state, invalid names/path diagnostics and read-only omitted-content indicators. Test longest names and small viewports.
- [ ] Implement visual editing commands, deterministic undo/redo, live unsaved indication and raw .tree text editing. Avoid expensive parse on every keystroke (debounce, cancellation for large files).
- [ ] Support importing/exporting .tree text; verify valid structure and round-trip through core, including Unicode, multiline, directories, binary markers and malformed indentation.

**Acceptance:** create a nested Rust/Python project blueprint visually, edit file contents, move/rename/delete nodes, undo, export, reimport and compare semantic tree; invalid text cannot corrupt the valid document. Automated UI and pure fixture tests.

## Milestone 2 — Desktop shell and local integration

- [ ] Create minimal Tauri app using shared editor; file/folder dialogs grant only selected paths. Define minimal capabilities, disable arbitrary filesystem/shell/network bridge, enforce root policy in Rust (never trust frontend path validation).
- [ ] Open .tree files, save/export with explicit overwrite confirmation, preserve file changes made externally and handle errors. Import folder through core reverse respecting excludes, size and secret policy; distinguish unavailable binary contents.
- [ ] Offer bundled and user-selected templates through [src/template.rs](../src/template.rs). Add snapshot/export preview for Markdown/XML/JSON/tree if inexpensive; avoid unrelated CLI functionality.
- [ ] Background tasks for scanning and rendering, progress/cancel and bounded memory; no global CWD changes. Prevent stale responses after switching documents.
- [ ] Keep secrets locally; no default telemetry, CDN assets or LLM requirement. Bundle clear offline UI and error handling.

**Acceptance:** on a clean Linux desktop, select a local folder, import filtered .tree, modify, save, close/reopen and export without network. Test outside-root reads, symlink/junction escape, invalid paths and external file changes.

## Milestone 3 — Safe project generation

- [ ] Integrate core scaffold plan/apply; user chooses destination in native dialog and receives structured list of creates/conflicts/skips/overwrites.
- [ ] Default to a new directory or no overwrite; per-conflict selection and clear second confirmation for overwrites. Blueprint delete never deletes unrelated filesystem entries. No silent force mode.
- [ ] Revalidate destination and plan at apply time; changed files or path escape require a fresh plan. Return progress, applied/skipped/failed operations and partial-failure recovery guidance.
- [ ] Provide resulting directory action through constrained OS open-folder capability, not a shell string.
- [ ] Test dry-run immutability, collisions, invalid names on target platforms, cancellation and permission errors, stale plan, disk/symlink races and no unintended file deletion.

**Acceptance:** generated project matches the planned text/directory fixture, can be scanned by bare CCP, and overwrites never happen without authorization.

## Milestone 4 — Reliability, polish, packaging

- [ ] Add editor unit tests, browser component tests and desktop integration tests; bridge mock and native E2E coverage separated. Test large trees with virtualization if measured need, input latency, keyboard/screen-reader labels, responsive layout, theme and shortcuts.
- [ ] Package Linux first (especially Arch/Wayland and X11); evaluate AppImage or distribution packages and document WebKit dependencies. Build Windows/macOS where feasible; record actual test matrix, unsigned installer limitations and signing requirements, not assumed support.
- [ ] Pin frontend dependencies, lockfiles and Rust desktop dependencies; audit licenses/notices and capabilities; support offline startup and run CI without keys.
- [ ] Document editor examples, blueprint semantics, limitations and platform installation; keep CLI installation as before. Use shared fixtures with future web shell.

**Release gate:** unassisted import → visual/text editing → validation → save/reopen → preview → create project succeeds on supported Linux environment, and critical negative-path tests pass. No unauthorized filesystem access or network. Windows/macOS claims require actual validation.

**Deferred:** interactive LLM setup GUI, semantic search UI, general-purpose IDE, plugin marketplace, collaboration, binary asset embedding/format redesign, full snapshot dashboard. Consider separate milestones only after editor release.

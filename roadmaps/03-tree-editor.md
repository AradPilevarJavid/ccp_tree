# 03 — Native .tree editing with `ccp edit`

[Roadmap index](05-TUI_ROADMAP.md) · Prerequisite: [shared core](01-shared-core.md) (pure blueprint validation/serialization and safe planning) · Next: [web platform](04-web-platform.md)

**Status** · Unfinished. The Linux implementation passed a Thunar smoke test on Wayland. A human maintainer still needs to review and polish the workflow before Roadmap 03 is complete.

## Command contract

Use `--no-open` with any mode to work from the printed workspace path.

| Command | Behavior |
| --- | --- |
| `ccp edit project.tree` | Open a temporary editable hierarchy containing lightweight content-linked placeholders; preserve original content on save. |
| `ccp edit project.tree --with-content` | Materialize supported text content in the private workspace so users can also edit it with their usual text editor. |
| `ccp edit project.tree --structure-only` | Create an editable hierarchy and export a blueprint containing names/directories only. Content removal is intentional, previewed and explicitly confirmed; prefer save-as when the original has content. |

The default mode uses placeholders in the temporary workspace and restores the original content when exporting the resulting blueprint. Reuse existing parser, renderer and scaffold/reverse primitives where appropriate without changing current `generate`, `create` and `reverse` semantics. Do not copy the full original content to disk in the default editing workspace.

### User workflow

1. Open a user-selected .tree file, validate it and capture its identity and revision. Report unsupported or omitted content without pretending it exists.
2. Build an owner-private temporary workspace containing directories and lightweight placeholder files. Keep the original contents in the source blueprint, with session-local identity mappings. Show the workspace path and mode.
3. Launch the user's default file manager on that workspace. Keep the session open independently of the file manager process lifetime (which is unreliable). If launching fails, print the workspace path and allow manual access.
4. The user adds, renames, moves, duplicates and deletes entries using familiar file manager operations.
5. The user explicitly requests preview; CCP rescans the workspace, resolves identities, validates proposed changes and shows a summary/diff. Offer retry, save as, save to original, or discard. Closing the file manager is not approval.
6. Only after explicit confirmation and source/workspace revalidation, write a validated replacement atomically where supported; otherwise fail safely. Clean up the private session after save/discard; retain an intentional recovery path on failure.

### Identity and content preservation

The edit session keeps a typed document model and a private, in-memory manifest. Each placeholder has a versioned token tied to the session and original file. A rename, move, or byte-preserving copy carries the token with it. The manifest maps tokens to original document nodes and content. Use test fixtures to verify real file manager behavior before locking in the representation; do not rely solely on inodes, filename matching, timestamps or filesystem watchers.

| Workspace operation | Result on confirmed export |
| --- | --- |
| Rename or move a recognized placeholder | Preserve its original content at the resulting path. |
| Copy a recognized placeholder | Preserve that content in each intentional copy; assign separate logical identities in the resulting document. |
| Delete an entry | Remove it from the blueprint only after preview/confirmation; never delete from an existing real project. |
| Create a file | Add an empty or new supported text file; distinguish intentional additions from damaged/replaced placeholders. |
| Create/move a directory | Preserve hierarchy, including empty directories. |
| Modify or corrupt a placeholder | Treat it as ambiguous; block save until the user resolves whether to retain, replace or discard its associated content. Never serialize marker tokens as source. |

An exact known token copied within the session can be interpreted as a duplicate; an unknown/malformed token or ambiguous delete-plus-add must not silently destroy content. Explain that placeholder files in default mode are not genuine source files and are not intended for code execution or direct content editing. In `--with-content`, preserve omitted binary/oversized entries as metadata rather than reconstructing nonexistent bytes. Preserve supported text, Unicode, multiline content and existing format semantics. New binary content needs an explicit supported representation or rejection/omission disclosure; no silent conversion.

### Architecture and boundaries

- Implement an isolated Rust edit-session module (e.g. `src/edit/`) over shared core parse/serialize/validate/plan services. Expose typed operations; do not place shell or file manager calls in the parser.
- CLI owns prompts, launch and presentation. The editor engine must not depend on a particular graphical frontend, a web server, Tauri, Node.js or FUSE.
- Reuse the current local path and blueprint validation policy, including file/dir collisions, portability, symlinks/junctions, invalid paths, depth and resource budgets. Strict sessions must not trust config or executable content from the blueprint.
- The workspace is a blueprint representation, not a live synchronization target or a substitute for scaffold apply. Materializing a real project remains an explicit separate action via shared safe generation.
- Never pass user paths through shell command strings. Open only the chosen session workspace via the OS default folder-opening mechanism, without executing any blueprint files. Provide manual fallback/headless diagnostics.

## Milestone 1 — Pure edit model and structure-only staging

- [x] Inspect existing parser, renderer, scaffold and reverse commands; record current behavior and establish reusable semantic round-trip fixtures. Coordinate required pure blueprint contracts with 01; avoid competing refactors of shared core or TUI.
- [x] Add typed edit modes and session/document metadata; stage directory and file placeholders without writing original file contents into the default workspace.
- [x] Implement identity reconciliation for rename, move, duplicate, delete, new entries, empty dirs and damaged or missing markers. Bound workspace scans; distinguish lost identity from intentional removal, requiring review rather than guessing.
- [x] Implement structure-only export with explicit content-loss indication, and content-linked export preserving original data; no writes to the original in this slice.
- [x] Test round-trips for multiline/Unicode, empty files vs dirs, omitted binary/oversized content, copied/moved placeholders, malformed or foreign markers, invalid path/case collisions and deep/large hierarchies. Demonstrate omitted payload bytes do not appear in default workspace files.

**Acceptance:** fixture blueprint can undergo filesystem operations in a private directory and produce a valid proposed blueprint with exact supported content preserved for unchanged, renamed, moved and copied nodes. Structure-only output intentionally omits content. Errors do not mutate the source.

## Milestone 2 — End-to-end edit command and safe save

- [x] Route `ccp edit` using existing CLI conventions; implement default, `--with-content` and `--structure-only` modes. Add explicit preview, confirm/save-as/save/discard controls, cancel/EOF behavior and understandable headless fallback.
- [x] Launch the default Linux file manager through a constrained platform adapter; avoid reliance on a specific desktop environment or its process exit status. Test with a mock launcher and manual Nautilus/Dolphin/Thunar runs where available.
- [x] Materialize actual supported text only in opt-in content mode; ensure placeholder/omitted metadata retains its distinct identity. Never enable live writes to imported projects.
- [x] Use private session storage, restrictive permissions, bounded entries/bytes/time and predictable cleanup. Keep tracking metadata outside the editable hierarchy; reject external links, special files, traversal, unexpected paths and suspicious race conditions; use safe directory-relative access/rechecks as appropriate.
- [x] Guard against concurrent source edits, concurrent sessions and changes to staged files after preview. Compare a source fingerprint and revision at save, revalidate the exact proposed document and use atomic replacement with same-directory temporary file, preserving permissions where supported. On stale source or failed save, leave original unchanged and offer re-preview/save-as/discard.
- [x] Make cancellations and recovery explicit; never save on file manager exit. Test partial failures, disk full/permissions, symlink escape and stale previews, corrupt or foreign placeholders, cleanup, malicious names, launch failure and unchanged source on cancel.

**Acceptance:** starting from a valid source blueprint, a Linux user can open it in a native file manager, modify hierarchy, review changes and save a valid .tree preserving original content; an opt-in content edit works and an intentionally structure-only export is clearly labeled. No unintended writes, source loss or remote access.

## Milestone 3 — Native integration and release

- [x] Evaluate opt-in Linux MIME association and context-menu/desktop entry actions for `.tree` files (open/edit, scaffold); optionally add directory actions to reverse or copy repository context using existing CCP commands. Do not silently replace users' default associations. Provide install/uninstall and document desktop-specific limitations.
- [x] Exercise the workflow on Arch Linux with Wayland and Thunar. Record the verified operations and offer a terminal-only workflow via `--no-open`. Windows and macOS are outside this Linux release.
- [x] Run normal and lexical-only CI tests with no model downloads or credentials. Verify standard CLI install/package paths, launcher behavior and old command output/semantics; review dependencies and notices.
- [x] Document command examples, placeholder semantics, privacy, save/recovery choices and known limitations in README/help only after implementation passes acceptance. Record reproducible test commands and results.
- [ ] Have a human maintainer review and polish the end-to-end editing experience before closing this roadmap.

**Release gate:** validated blueprint -> native file manager -> edit/move/copy/new/delete -> confirmed semantic round-trip, including preserved text and omitted markers, passes real desktop smoke and critical safety tests. All legacy CLI features remain compatible. No standalone desktop GUI required.


## Validation record

- Linux x86_64. `cargo test --locked --test edit` uses
  [a shared semantic fixture](../tests/fixtures/shared-core/editor.tree) for
  multiline, Unicode, omitted binary and oversized entries, and empty files
  and directories. It exercises all three modes, stale sources and previews,
  case collisions, links and FIFOs, invalid paths, and size and depth limits.
- `python3 scripts/test-edit-pty.py target/debug/ccp` uses a mock launcher to
  verify the workspace argument, launch failure fallback, cancellation, and
  cleanup. The same script with `--thunar` was run with Thunar 4.20.11 on
  KWin 6.8.4 in an isolated Arch Linux Wayland session. Thunar opened the
  workspace and copied and moved a placeholder through its D-Bus interface.
  The smoke test also added and removed entries using the filesystem, then
  previewed and saved a blueprint with both text copies and the omitted
  content markers intact. Nautilus and Dolphin also opened the workspace and
  passed the discard check in separate virtual Wayland sessions. X11 was
  not exercised.
- The opt-in MIME and Open With entry passed desktop entry validation and
  install, recognition, and removal checks with isolated user data. The
  editor does not set associations during ordinary installation. Desktop
  action visibility and terminal startup depend on the file manager and
  session. A scaffold action requires its own explicit project destination
  and is deferred. [Desktop Entry Specification](https://specifications.freedesktop.org/desktop-entry/latest-single/)
- A lexical-only `cargo install --path .` in a temporary prefix provided
  `ccp edit` and the man page generator. A saved blueprint preserved its access
  ACL and generated the expected project through `ccp generate`. The normal
  and lexical-only Rust suites and all-feature Clippy passed.
- Save-failure checks used a read-only directory and a private, size-limited
  tmpfs. Both permission denial and a full destination left the source
  byte-for-byte intact and removed any incomplete replacement.
- Saves use a same-directory temporary file and a directory lock for
  cooperating writers. Overwrite verifies the original identity, metadata
  and content fingerprint. Both save modes rescan the workspace immediately
  before committing the preview. Original saves preserve ownership, rwx
  permissions and a POSIX access ACL where present. Save-as uses a new
  owner-readable file with no clobbering. These checks do not synchronize
  arbitrary third-party processes that ignore the lock. Keep the session open
  to re-preview or recover to a new path after a failed save.
- Workspace limits are 10,000 entries, 64 path components, and 16 MiB of
  serialized blueprint data. Scans have a 10-second cooperative deadline.
  Default sessions write only placeholder bytes to their editable hierarchy.
  Normal exits remove the hierarchy. A process killed abruptly can leave its
  private directory behind.

## Deferred integrations

- **Web GUI:** implement separately under [04](04-web-platform.md). Reuse core blueprint contracts and fixtures, not Linux file manager UI or local filesystem permissions. Browser-local editing and optional explicit handoff to an installed CCP instance may be considered after the web GUI exists; investigate feasibility and security then. Do not require a web server or browser for `ccp edit`. Ordinary websites cannot embed or arbitrarily operate native file managers.
- **VS Code extension:** later, a thin integration for CCP's existing repository-context copying feature (command palette/context menu and configurable filters); reuse the CCP engine rather than writing another scanner. Separate from the release gate of this roadmap.
- **FUSE/virtual filesystem:** defer until real usage justifies the complexity of mount lifecycle, native platform dependencies and filesystem semantics. No virtual filesystem or duplicate full-content workspace in default mode.
- Standalone Tauri/React desktop application, full IDE, persistent sync, background automatic writes, cloud collaboration and binary format redesign are not in the active plan.

# 03 — Native .tree editing with `ccp edit`

[Roadmap index](05-TUI_ROADMAP.md) · Prerequisite: [shared core](01-shared-core.md) (pure blueprint validation/serialization and safe planning) · Next: [web platform](04-web-platform.md)

**Status:** planned. Replace the proposed standalone Tauri desktop editor with a local-first, native file manager workflow. Nautilus, Dolphin, Thunar and other file managers already provide familiar file/folder operations. CCP should handle the reversible blueprint, identity mapping, safety and save workflow, not recreate a file manager. Start on Linux; the web UI is a separate later concern.

## Command contract

All commands below are proposed, not existing features.

| Command | Behavior |
| --- | --- |
| `ccp edit project.tree` | Open a temporary editable hierarchy containing lightweight content-linked placeholders; preserve original content on save. |
| `ccp edit project.tree --with-content` | Materialize supported text content in the private workspace so users can also edit it with their usual text editor. |
| `ccp edit project.tree --structure-only` | Create an editable hierarchy and export a blueprint containing names/directories only. Content removal is intentional, previewed and explicitly confirmed; prefer save-as when the original has content. |

The default mode is not the same as `ccp reverse --no-content`: it omits content from the temporary workspace, not the resulting blueprint. Reuse existing parser, renderer and scaffold/reverse primitives where appropriate without changing current `generate`, `create` and `reverse` semantics. Do not copy the full original content to disk in the default editing workspace.

### User workflow

1. Open a user-selected .tree file, validate it and capture its identity and revision. Report unsupported or omitted content without pretending it exists.
2. Build an owner-private temporary workspace containing directories and lightweight placeholder files. Keep the original contents in the source blueprint, with session-local identity mappings. Show the workspace path and mode.
3. Launch the user's default file manager on that workspace. Keep the session open independently of the file manager process lifetime (which is unreliable). If launching fails, print the workspace path and allow manual access.
4. The user adds, renames, moves, duplicates and deletes entries using familiar file manager operations.
5. The user explicitly requests preview; CCP rescans the workspace, resolves identities, validates proposed changes and shows a summary/diff. Offer retry, save as, save to original, or discard. Closing the file manager is not approval.
6. Only after explicit confirmation and source/workspace revalidation, write a validated replacement atomically where supported; otherwise fail safely. Clean up the private session after save/discard; retain an intentional recovery path on failure.

### Identity and content preservation

Use a typed document model and an isolated session manifest. A candidate implementation is a small, versioned opaque session/file token inside each placeholder, allowing it to survive renames, moves and ordinary file-manager copies. The manifest maps tokens to original document nodes/content; it must not be stored in the editable hierarchy or serialized into the resulting .tree. Use test fixtures to verify real file manager behavior before locking in the representation; do not rely solely on inodes, filename matching, timestamps or filesystem watchers.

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

- [ ] Inspect existing parser, renderer, scaffold and reverse commands; record current behavior and establish reusable semantic round-trip fixtures. Coordinate required pure blueprint contracts with 01; avoid competing refactors of shared core or TUI.
- [ ] Add typed edit modes and session/document metadata; stage directory and file placeholders without writing original file contents into the default workspace.
- [ ] Implement identity reconciliation for rename, move, duplicate, delete, new entries, empty dirs and damaged or missing markers. Bound workspace scans; distinguish lost identity from intentional removal, requiring review rather than guessing.
- [ ] Implement structure-only export with explicit content-loss indication, and content-linked export preserving original data; no writes to the original in this slice.
- [ ] Test round-trips for multiline/Unicode, empty files vs dirs, omitted binary/oversized content, copied/moved placeholders, malformed or foreign markers, invalid path/case collisions and deep/large hierarchies. Demonstrate omitted payload bytes do not appear in default workspace files.

**Acceptance:** fixture blueprint can undergo filesystem operations in a private directory and produce a valid proposed blueprint with exact supported content preserved for unchanged, renamed, moved and copied nodes. Structure-only output intentionally omits content. Errors do not mutate the source.

## Milestone 2 — End-to-end edit command and safe save

- [ ] Route `ccp edit` using existing CLI conventions; implement default, `--with-content` and `--structure-only` modes. Add explicit preview, confirm/save-as/save/discard controls, cancel/EOF behavior and understandable headless fallback.
- [ ] Launch the default Linux file manager through a constrained platform adapter; avoid reliance on a specific desktop environment or its process exit status. Test with a mock launcher and manual Nautilus/Dolphin/Thunar runs where available.
- [ ] Materialize actual supported text only in opt-in content mode; ensure placeholder/omitted metadata retains its distinct identity. Never enable live writes to imported projects.
- [ ] Use private session storage, restrictive permissions, bounded entries/bytes/time and predictable cleanup. Keep tracking metadata outside the editable hierarchy; reject external links, special files, traversal, unexpected paths and suspicious race conditions; use safe directory-relative access/rechecks as appropriate.
- [ ] Guard against concurrent source edits, concurrent sessions and changes to staged files after preview. Compare a source fingerprint and revision at save, revalidate the exact proposed document and use atomic replacement with same-directory temporary file, preserving permissions where supported. On stale source or failed save, leave original unchanged and offer re-preview/save-as/discard.
- [ ] Make cancellations and recovery explicit; never save on file manager exit. Test partial failures, disk full/permissions, symlink escape and race, corrupt manifests, cleanup, malicious names, launch failure and unchanged source on cancel.

**Acceptance:** starting from a valid source blueprint, a Linux user can open it in a native file manager, modify hierarchy, review changes and save a valid .tree preserving original content; an opt-in content edit works and an intentionally structure-only export is clearly labeled. No unintended writes, source loss or remote access.

## Milestone 3 — Native integration and release

- [ ] Evaluate opt-in Linux MIME association and context-menu/desktop entry actions for `.tree` files (open/edit, scaffold); optionally add directory actions to reverse or copy repository context using existing CCP commands. Do not silently replace users' default associations. Provide install/uninstall and document desktop-specific limitations.
- [ ] Exercise the workflow on actual Linux desktops/file managers where available (prioritize Arch/Wayland, test X11 as feasible). Record actual supported operations instead of claiming universal compatibility. Offer manual workflow where file manager integration is unavailable. Defer Windows/macOS integration until verified.
- [ ] Run normal and lexical-only CI tests with no model downloads or credentials. Verify standard CLI install/package paths, launcher behavior and old command output/semantics; review dependencies and notices.
- [ ] Document command examples, placeholder semantics, privacy, save/recovery choices and known limitations in README/help only after implementation passes acceptance. Record reproducible test commands and results.

**Release gate:** validated blueprint -> native file manager -> edit/move/copy/new/delete -> confirmed semantic round-trip, including preserved text and omitted markers, passes real desktop smoke and critical safety tests. All legacy CLI features remain compatible. No standalone desktop GUI required.

## Deferred integrations

- **Web GUI:** implement separately under [04](04-web-platform.md). Reuse core blueprint contracts and fixtures, not Linux file manager UI or local filesystem permissions. Browser-local editing and optional explicit handoff to an installed CCP instance may be considered after the web GUI exists; investigate feasibility and security then. Do not require a web server or browser for `ccp edit`. Ordinary websites cannot embed or arbitrarily operate native file managers.
- **VS Code extension:** later, a thin integration for CCP's existing repository-context copying feature (command palette/context menu and configurable filters); reuse the CCP engine rather than writing another scanner. Separate from the release gate of this roadmap.
- **FUSE/virtual filesystem:** defer until real usage justifies the complexity of mount lifecycle, native platform dependencies and filesystem semantics. No virtual filesystem or duplicate full-content workspace in default mode.
- Standalone Tauri/React desktop application, full IDE, persistent sync, background automatic writes, cloud collaboration and binary format redesign are not in the active plan.

# ccp

(crate: `ccp_tree`)

> Local-first project context, snapshots, scaffolding, and hybrid code search.

[![Crates.io](https://img.shields.io/crates/v/ccp_tree)](https://crates.io/crates/ccp_tree)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

`ccp` is a local-first command-line tool for working with codebases. It can:

- capture a project as a portable **snapshot** (Markdown, XML, JSON, or raw text),
- turn a project into a reusable **`.tree` blueprint** and scaffold it again anywhere,
- build a **local code index** and search it with BM25, local semantic embeddings,
  or hybrid retrieval,
- optionally ask a configured **LLM** to explain retrieved code.
- serve read-only project context to local agents over **MCP**.

Run `ccp setup` in a terminal to save provider settings without editing TOML.

Repository scanning, indexing, lexical search, semantic search, and hybrid ranking
run locally. Indexing and ordinary search never call an LLM, never download a
model, and never send source code to a remote service.

<p align="center">
  <img src="ccp.gif" alt="ccp demo"/>
</p>

---

## Features

### Project context and snapshots

- **Markdown snapshot** – project tree, statistics, Git metadata, and every file
  inside fenced code blocks.
- **XML and JSON snapshots** (`--xml`, `--json`) – structured output for scripts
  and other tools.
- **Structure-only mode** (`--structure`, `-s`) – directory tree and statistics
  without file contents.
- **Raw output** (`--raw`) – concatenated file contents without Markdown or tree.
- **Line and token counts** – `-l` / `--lines` prints the line count and exits;
  `-l -v` (`-lv`) prints lines per language; `-t` / `--tokens` counts `o200k_base`
  tokens and exits.
- **Content limits** – `--max-chars`, `--head`, `--tail`, and `-r` (from the end).
- **Filtering** – `.gitignore` / `.ignore`, default exclusions, hidden files,
  custom globs, file-type filtering, and size limits.
- **Notebook rendering** – `.ipynb` files render as Markdown cells, code,
  outputs, and errors.
- **Opt-in secret scan** (`--security-scan`) – warns about common credential
  patterns without printing matched values.
- **Clipboard support** – optional `-c` / `--clipboard` and `--no-clipboard`.
- **Desktop launcher (Linux)** – creates a clickable `ccp-copy.desktop` file.

### Blueprints and scaffolding

- **Reverse mode** – emit a `.tree` definition that can be rebuilt later.
- **Native editing on Linux** – move, rename, copy, or remove blueprint entries
  with your file manager using `ccp edit`.
- **Generate / Create** – create files from a `.tree` file, inline text, or a
  template.
- **Built-in templates** – C, C++, Rust, Go, Java, Python, Ruby, Data Science,
  Node.js, React, TypeScript, and Web.
- **Custom templates** – override or add templates in a local directory.

### Safe artifact cleanup

- **Language-aware cleanup** – `ccp clean` detects JavaScript/TypeScript, Rust,
  Python, Java, C/C++, and .NET projects, or accepts explicit ecosystem names.
- **Extensible `.ccprc` rules** – add targets, exclusions, disable built-ins, or
  define custom ecosystems with typed TOML configuration.
- **Safety-first deletion** – dry-run previews, explicit confirmation, symlink
  and traversal protection, source/lockfile/config preservation, and optional
  recursion across nested projects.
- **Optional dependencies** – dependency directories such as `node_modules/` and
  virtual environments are removed only with `--deps`.

### Local code search

- **Incremental indexing** – ignore-aware repository scanning, content hashes,
  and SQLite persistence with versioned schema migrations.
- **Tree-sitter chunks** – symbol-aware chunks for Rust, Python, JavaScript/JSX,
  TypeScript, and TSX, with exact source line ranges.
- **BM25 lexical search** – SQLite FTS5 ranking with prefix and phrase queries,
  path filters, and deterministic ordering.
- **Local semantic search** – pinned Jina Embeddings v2 Base Code model through
  FastEmbed and ONNX Runtime, with exact cosine similarity.
- **Hybrid retrieval** – Reciprocal Rank Fusion (RRF) of lexical and semantic
  results, enabled by default.
- **Versioned JSON search output** – `ccp search --json` for scripts and tools.
- **Optional LLM explanations** – `ccp explain` with a local Ollama daemon or an
  explicitly authorized hosted LLM provider. `ccp setup llm` saves
  provider preferences offline or optionally discovers and verifies a model with your permission.

---

## Installation

### Install from crates.io

```bash
cargo install --locked ccp_tree
```

Check for a newer release at any time and install it with:

```bash
ccp update
```

Snapshot and scaffold commands may check crates.io for update notifications.
`index`, `search`, and `explain` skip this check. Use your package manager to
update a packaged installation.

See [CHANGELOG.md](CHANGELOG.md) for version history and release changes.

Build with stable Rust and a C toolchain for bundled SQLite and Tree-sitter.
Default features enable `clipboard` and `semantic-fastembed`. The latter
compiles FastEmbed and loads ONNX Runtime only when embeddings are needed. No
model is downloaded during build or installation.

For a lexical-only installation without embedding dependencies:

```bash
cargo install --locked --no-default-features ccp_tree
```

To keep clipboard support in a lexical-only build:

```bash
cargo install --locked --no-default-features --features clipboard ccp_tree
```

To install the current checkout into a fresh prefix:

```bash
prefix=$(mktemp -d)
cargo install --locked --path . --root "$prefix"
"$prefix/bin/ccp" --help
```

On Linux the clipboard tries `wl-copy` (Wayland) and `xclip` (X11), then falls
back to `arboard`. Desktop launcher generation is Linux-only and requires
clipboard support.

Search release checks were run on x86-64 Linux. macOS CI runs lexical-only build
and test checks; hybrid checks were not run on macOS or Windows. Model and
runtime assets are provisioned separately as described in
[Local semantic retrieval](#local-semantic-retrieval).

### Install from PyPI

Install the precompiled Rust CLI in an isolated Python tool environment. The
distribution is named `ccp-tree` and installs the `ccp` and `ccp-mangen`
executables. Choose either [pipx](https://pipx.pypa.io/) or
[uv](https://docs.astral.sh/uv/).

```bash
pipx install ccp-tree
# or:
uv tool install ccp-tree

ccp --version
```

Wheels target Linux x86-64 and ARM64 (glibc 2.28 or newer), macOS Intel and
Apple Silicon, and Windows x86-64, with Python 3.9 or newer. The historical
2.0.0 release targets Linux and macOS only; Windows wheels are built for
subsequent tagged releases. They include the
default Rust features. Rust and a C compiler are unnecessary on those
platforms. Semantic search still requires separately provisioned embedding
and ONNX Runtime assets.

Upgrade or uninstall with the tool manager you selected.

```bash
pipx upgrade ccp-tree
pipx uninstall ccp-tree

uv tool upgrade ccp-tree
uv tool uninstall ccp-tree
```

If a previously tagged release has no wheel on PyPI, use a supported
distribution method below until its packages are published.

### Install on Debian or Ubuntu

Download the `ccp-tree_<version>_amd64.deb` or
`ccp-tree_<version>_arm64.deb` file matching your system from
[GitHub Releases](https://github.com/AradPilevarJavid/ccp_tree/releases).
Use `dpkg --print-architecture` to determine the architecture and compare
the download with the release's `SHA256SUMS` file.

Install the downloaded package from its directory (keep only the selected
package for the command's wildcard).

```bash
sha256sum -c SHA256SUMS --ignore-missing
sudo apt install ./ccp-tree_*.deb
ccp --version
man ccp
```

The package includes the CLI, man pages and licensing information. It targets
Ubuntu 22.04 and newer and Debian 12 and newer on amd64 and arm64. To update,
download the newer release package and install it with APT again. A PPA or
signed APT repository for automatic updates is not yet configured.

```bash
sudo apt remove ccp-tree
```

### Install from the Arch User Repository

```bash
yay -S ccp_tree
```

The AUR recipe builds an upstream tag with Cargo and installs its generated
manual pages. Repository CI does not build the AUR package.

### Install with NixOS

#### Add ccp as a flake input

In your system flake's `flake.nix`, add ccp to `inputs`:

```nix
inputs = {
  nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  ccp.url = "github:aradpilevarjavid/ccp_tree";
  # ...
};
```

#### Import the module in your NixOS configuration

Pass `ccp` through to your modules (for example with `specialArgs`), then import
it alongside your other modules:

```nix
outputs = { self, nixpkgs, ... }@inputs: {
  nixosConfigurations.yourhostname = nixpkgs.lib.nixosSystem {
    system = "x86_64-linux";
    modules = [
      ./configuration.nix
      inputs.ccp.nixosModules.default
      # ...your other modules
    ];
  };
};
```

#### Add the package in your system configuration

Add it to `environment.systemPackages`, or to `home.packages` when using
[home-manager](https://github.com/nix-community/home-manager).

The flake builds with Cargo defaults and installs generated manual pages.
Repository CI does not build the Nix package. Supply the model files and a
compatible ONNX Runtime shared library separately.

---

## Man Pages

`ccp(1)` includes every subcommand. Standalone pages are available for
`ccp-index`, `ccp-search`, `ccp-explain`, `ccp-generate`, `ccp-create`,
`ccp-reverse`, `ccp-templates`, `ccp-launcher`, `ccp-clean`, `ccp-setup`,
`ccp-doctor`, and `ccp-update`.

### Installed via AUR (Arch Linux) or Debian package

Man pages are installed automatically:

```bash
man ccp
man ccp-index
man ccp-search
man ccp-explain
```

### Installed via `cargo install`

Cargo does not install man pages by default. To install them manually:

1. Generate the man pages with the `ccp-mangen` binary that comes with the crate:

   ```bash
   ccp-mangen --output-dir /tmp/ccp-man
   ```

2. Install them for your user (no `sudo` required):

   ```bash
   mkdir -p ~/.local/share/man/man1
   cp /tmp/ccp-man/*.1 ~/.local/share/man/man1/
   ```

3. Make `man` aware of the location. Add this line to your `~/.bashrc`,
   `~/.zshrc`, or equivalent:

   ```bash
   export MANPATH="$HOME/.local/share/man:$MANPATH"
   ```

   Then reload your shell:

   ```bash
   source ~/.bashrc   # or ~/.zshrc
   ```

4. Test it:

   ```bash
   man ccp
   ```

### Optional: system-wide installation (requires `sudo`)

```bash
sudo cp /tmp/ccp-man/*.1 /usr/local/share/man/man1/
sudo mandb
```

### View man pages without installing

```bash
cargo run --quiet --bin ccp-mangen -- --stdout | man -l -
```

Or generate a single file and open it:

```bash
cargo run --release --bin ccp-mangen
man -l target/man/ccp.1
```

> **Tip:** `ccp-mangen --help` shows all output options.

---

## Configuration (`.ccprc`)

`ccp` reads two optional TOML configuration files:

1. `./.ccprc` — local project configuration
2. `~/.ccprc` — global user configuration

Priority is: explicit CLI arguments > global config > local config > built-in
defaults. Global preferences remain authoritative, while the local file can
provide project defaults for settings not defined globally.

Example:

```toml
templates_dir = "templates"
index_dir = "/path/to/indexes"
clipboard = true
max_size = 1048576
max_chars = 12000
file_type = "rs"
exclude = ["*.generated", "secrets/"]
security_scan = false
quiet = false

[llm]
provider = "ollama"
model = "your-installed-model"
endpoint = "http://127.0.0.1:11434"
api_key_env = "OPENAI_API_KEY"
timeout_secs = 60
limit = 6
context_tokens = 4096
```

Relative `templates_dir` and `index_dir` paths are resolved from the directory
containing the `.ccprc` that defines them. Arrays such as `exclude` replace the
lower-priority array instead of being appended.

Most reusable flags can be configured, including `include_hidden`, `no_ignore`,
`all`, `file_type`, `head`, `tail`, `from_end`, `no_content`, `structure`,
`reverse`, `raw`, `xml`, `json`, `dry_run`, `verbose`, `quiet`, `security_scan`,
and `force`. Tokenization is opt-in on the command line and cannot be enabled
from configuration.

If `clipboard = true`, use `--no-clipboard` for a single command that should
print or write normally instead.

The repository includes a commented [`.ccprc`](.ccprc) example that can be
copied to your home directory and customized.

Cleanup configuration lives under `[clean]`. Built-in ecosystems use canonical
names (`js`, `rust`, `python`, `java`, `c`, `dotnet`) or their aliases. Each
language rule accepts `enabled`, `additional_targets`, and `exclude`; custom
ecosystems accept `enabled`, `detect`, `targets`, and `exclude`. Unknown fields
and unsafe or overly broad patterns are rejected with the file path. Aliases
are normalized before merging, local and global maps merge by ecosystem, and a
higher-priority array replaces the lower-priority array for that field.

```toml
[clean.languages.js]
enabled = true
additional_targets = ["coverage/", ".turbo/"]
exclude = ["dist/keep/"]

[clean.languages.python]
enabled = false

[clean.custom.godot]
detect = ["project.godot"]
targets = [".godot/"]
exclude = [".godot/keep/"]
```

A custom ecosystem may omit `detect` and `targets` only when it is disabled.
Cleanup configuration cannot enable `--yes` or `--deps`; those remain explicit
command-line choices. `dry_run = true` in `.ccprc` enables preview mode for
`ccp clean`.

### Guided provider setup

Run `ccp setup` in an interactive terminal and choose:

- **Set up automatically (Recommended)** checks the default local Ollama
  service for installed models and asks before saving. Start Ollama with
  `OLLAMA_NO_CLOUD=1` for local inference.
- **Configure manually** opens the provider and local search wizards. Use it
  for a custom Ollama endpoint or hosted provider, or run `ccp setup llm` to
  open the provider wizard directly.
- **Skip for now** exits without reading or writing preferences.

The manual provider wizard accepts a model name for any supported provider.
Hosted providers have editable HTTPS endpoint and credential variable defaults.
Ollama requires a literal loopback URL. Esc goes back and Ctrl-C cancels.
Use an interactive terminal with standard input and output attached.

The wizard edits the reviewed provider, endpoint, model, and credential
reference in `~/.ccprc`. Choose **Advanced** on the review screen to change
the request timeout, retrieved chunk limit, or context token budget. Leave a
field blank to clear its user-level override. After saving, the wizard checks
local search readiness and suggests the next command. It preserves comments
and unrelated settings, checks for intervening edits, and saves through a private temporary
file after confirmation. In manual setup, model discovery and a fixed chat verification request are optional and require confirmation. Verification may incur provider charges. Choose an environment variable or a masked key stored in the OS keyring. Keys are never written to TOML. For an environment credential, set the named variable; for local Ollama, start its daemon with
`OLLAMA_NO_CLOUD=1`. Reopen the wizard to replace a credential or switch to an environment variable. Saving the replacement removes the previous managed keyring entry. To remove a provider completely, first remove any managed credential through your platform keyring using the service `ccp:<endpoint>` and the account `keyring_id` recorded in the user configuration. Then remove the `[llm]` section from your user file. Linux kernel keyring entries can expire. Use environment variables if keyring storage is unavailable. A malformed or
symlinked user config must be repaired manually before setup can save it.

Run `ccp setup search` to save local model and ONNX Runtime paths in the global `[search]` section. `ccp doctor` checks provider credentials, build features, pinned model files, runtime presence, the index and saved vectors offline. Provision the assets as described in [Local semantic retrieval](#local-semantic-retrieval), then run `ccp index --embeddings`. Explicit `--model-dir` and `--runtime` flags override saved paths. Repository configuration cannot select a native runtime. Remote `ccp explain` still requires
`--allow-remote` for every invocation. CLI flags and hand-edited configuration
remain available.

---

## Rust library

The `ccp_tree::services` modules expose typed snapshots, scoped source reads,
indexed retrieval, offline readiness, and blueprint preview and apply for Rust
adapters. See the [shared core contracts](examples/shared-core.md) for request
and response types, workspace policy, and API boundaries.

## Local MCP server

Build CCP on Unix with the optional MCP feature. To install from this checkout,
use `cargo install --path . --locked --features mcp`. For a lexical-only build,
add `--no-default-features`.

The client starts `ccp mcp --root /absolute/path/to/project` as a stdio server.
For Codex, add this entry to its `config.toml`. Use the absolute path to the
installed binary if it is outside the client's search path.

```toml
[mcp_servers.ccp]
command = "ccp"
args = ["mcp", "--root", "/absolute/path/to/project"]
```

Try `repository_structure` to locate files, `repository_stats` to estimate
their size, and `read_file` to read exact source lines. Use `snapshot` with
`"format": "markdown"` to create a session artifact. Pass its
`artifact.artifact_id` to `read_snapshot` or `search_snapshot`. Use
`reverse_tree` for a reusable blueprint and `validate_tree` to check a
blueprint without creating files. Artifacts expire after 15 minutes and
disappear when the server process exits.

To enable indexed search, add `--index-dir /absolute/path/to/cache` to the
server arguments. Choose an existing trusted directory outside the project.
Use the same directory as `ccp index --index-dir` to read an existing CLI
index. To let the client index through MCP, also pass `--allow-index` and
call `index_repository`. This writes a policy-scoped index in the approved
cache. Subsequent sessions prefer that index when it exists. Search checks
source eligibility and verifies the current file contents before returning
ranked excerpts. Reindex after editing files to refresh ranking and coverage.

For semantic or hybrid search, start a build with `semantic-fastembed` and pass
`--model-dir` and `--runtime` with the absolute paths to the provisioned
[local model and ONNX Runtime](#local-semantic-retrieval). Use a CLI index
built with `ccp index --embeddings` or call `index_repository` with
`"embeddings": true` to generate vectors in the approved MCP cache.

The server reads workspace ignore rules and blocks recognized credentials.
Detection is incomplete. Give the client only a project you want it to read.
The connected client receives the returned source and can send it to a remote
model. CCP's path checks coexist with the permissions and isolation of the
local OS. The [MCP roadmap](roadmaps/02-mcp-server.md) records the tool contract,
limits, and verified clients.

## Quick Start

Work from any directory; by default `ccp` scans the current folder.

```bash
# Snapshots
ccp                    # full Markdown snapshot → stdout
ccp > snapshot.md      # save to file
ccp -o output.md       # write directly to a file
ccp --xml              # structured XML snapshot → stdout
ccp --json             # structured JSON snapshot → stdout
ccp -s                 # only the folder tree, no contents
ccp -l                 # only the number of lines of code
ccp reverse            # output a .tree definition
ccp clean --dry-run    # preview generated-artifact cleanup

# Local code search
ccp index              # create or incrementally update the local index
ccp search "authentication middleware" --lexical-only
ccp search "Where is authentication enforced?" --runtime /path/to/libonnxruntime.so

# Optional offline provider setup in a terminal
ccp setup llm
```

---

## Snapshots and Scaffolding

```text
ccp [ROOT] [OPTIONS]
ccp reverse [ROOT] [OPTIONS]
ccp generate [ROOT] [OPTIONS]
ccp create [ROOT] [OPTIONS]        # alias for generate
ccp launcher [ROOT] [OPTIONS]
```

### Snapshot a folder (default)

```bash
ccp                          # scan current directory
ccp /path/to/project -s      # structure only
ccp reverse /path/to/project --file-type rs  # Rust-only .tree definition
ccp /path/to/project -s --file-type rs  # only Rust files and their parent directories
ccp path/to/notebook.ipynb   # snapshot one notebook directly
ccp --raw                    # raw file contents only
ccp --xml                    # structured XML snapshot
ccp --json                   # structured JSON snapshot
ccp --reverse                # .tree definition
ccp --reverse --no-content   # .tree definition without file contents
```

Notebook files are rendered as Markdown cells, code, outputs, and errors. A
notebook can be passed directly as the root path, including notebooks saved
with a UTF-8 byte-order mark.

### Reverse – create a `.tree` template

```bash
ccp reverse                         # current dir
ccp reverse /path/to/project        # specific folder
ccp reverse -o template.tree        # write to file
ccp reverse --no-content            # omit file contents
```

### Edit a blueprint with your file manager

```bash
ccp edit project.tree
ccp edit project.tree --with-content
ccp edit project.tree --structure-only
```

On Linux, `ccp edit` opens an owner-private temporary hierarchy with your
default file manager. Rename, move, copy, add, or delete entries there, then
type `preview` in the terminal. Type `save` to replace the original or
`save-as` to write a new file. Both ask you to confirm the exact preview.
Type `discard` to end the session. If the file manager fails to open or you
are working headless, use the printed workspace path. Pass `--no-open` to
open it yourself.

| Mode | What you edit |
| --- | --- |
| Default | Small placeholder files. Moving or copying one keeps its original content in the eventual blueprint. Create new empty or UTF-8 text files to add entries. |
| `--with-content` | Actual UTF-8 text, with placeholders for omitted binary or oversized files. |
| `--structure-only` | Names and directories. The export intentionally omits content and requires an additional confirmation. Use `save-as` to retain the original. |

Keep placeholders intact. If one is damaged or comes from another session,
remove or correct it before previewing. When a missing placeholder coincides
with additions or moves, review the missing identities and explicitly approve
their removal. Keep the terminal session open if a save fails. You can preview
again or save to a new path, including when the source changed in another
process. Links, special files, case collisions, and invalid blueprint paths
are rejected. New text files use UTF-8 with LF line endings.

Saving, discarding, and closing the input clean up the private workspace.
Closing the file manager leaves the terminal session open. If the editor
process is killed abruptly, remove its printed `ccp-edit-…` directory after
recovering any files you need. In the default mode, original payloads stay in the
blueprint and the running editor's memory. File managers and text editors may
cache content opened through `--with-content`.

#### Optional Linux Open With entry

From a source checkout, register the file type and editor for the current user.
These commands add an Open With option where the file manager supports it.

```sh
xdg-mime install --mode user examples/linux/ccp-tree.xml
xdg-desktop-menu install --mode user examples/linux/ccp-tree-edit.desktop
```

To remove the registration, run the uninstall commands.

```sh
xdg-desktop-menu uninstall --mode user examples/linux/ccp-tree-edit.desktop
xdg-mime uninstall --mode user examples/linux/ccp-tree.xml
```

The launcher needs `ccp` on the desktop session's `PATH` and a file manager that
can open a terminal application. On desktops without that support, run
`ccp edit project.tree` from a terminal. To scaffold into a chosen directory,
use `ccp generate DEST --input project.tree`.

### Generate / Create – materialise a `.tree` definition

```bash
# From a .tree file
ccp generate --input blueprint.tree

# Into a specific folder
ccp generate ./my-new-project --input blueprint.tree

# From a bundled template
ccp create my-project --template python

# From a custom template
ccp generate --template react-component --templates-dir ./templates

# Inline definition (use \n for newlines)
ccp generate --inline "src/
  index.ts: export default {}
  README.md: # Hello"
```

**Overwrite safety:** the command asks before overwriting existing files. Use
`--force` to skip prompts, and `--quiet` to suppress them entirely.

**Dry-run** previews the files that would be created, without touching disk:

```bash
ccp generate --dry-run --input blueprint.tree
```

### Launcher – create a double-click file for `ccp -c` (Linux)

```bash
ccp launcher                       # create launcher in current directory
ccp launcher /path/to/project      # create launcher in a specific directory
ccp launcher /path/to/project --force
```

This creates `ccp-copy.desktop` in the target directory. Double-click it in your
Linux file manager to run `ccp -c` against the directory containing that
launcher.

Notes:

- Linux desktop support only in this release.
- The launcher uses `ccp` from your `PATH` (no hardcoded binary path).
- If `ccp` is missing, or `ccp -c` fails, errors are shown in a terminal window.
- Most desktop environments require the file to be executable/trusted before
  launching (`chmod +x ccp-copy.desktop`; GNOME may still require marking as
  trusted).
- Existing unrelated `ccp-copy.desktop` files are never overwritten. Use
  `--force` only to replace a previously generated CCP launcher.

### The `.tree` Definition Format

A lightweight, indentation-based format that describes files and directories.

#### Syntax rules

- Each line is an entry, indented with **two spaces** per level.
- **Directories** end with a trailing `/`, for example `src/`.
- **Files** are just the name. Empty files have no extra content marker.
- **Single-line contents** follow a colon (`:`):
  `README.md: # My Project`
- **Multi-line contents** use a pipe `|` after the colon, then indent content
  lines by **two extra spaces**:

  ```text
  file.txt:|
    line one
    line two
  ```

- **Binary files** or files exceeding `--max-size` are automatically marked with
  their MIME type, detection method, size, and detected extension:
  `image.png: <binary file; MIME: image/png; detected by: content signature; size: 1,024 bytes; detected extension: png>`
- MIME detection prefers file signatures, falls back to the filename extension,
  and uses `application/octet-stream` when neither provides a match.
- UTF-16 text with a byte-order mark is decoded as text, while NUL bytes and
  suspicious control-byte sequences are treated as binary even when technically
  valid UTF-8.
- With `--security-scan`, `ccp` warns on stderr when it finds common credential
  patterns such as private keys, API keys, access tokens, JWTs, or password
  assignments. Warnings show only the file, line, and credential type; matched
  values are never printed. Security analysis is disabled by default; use
  `--exclude` to omit affected files.

#### Example

```text
src/
  main.rs: fn main() { println!("Hello"); }
  lib.rs
  utils/
    helpers.rs: |
      pub fn add(a: i32, b: i32) -> i32 {
          a + b
      }
      pub fn sub(a: i32, b: i32) -> i32 {
          a - b
      }
README.md: # My Project
Cargo.toml: |
  [package]
  name = "my-project"
  version = "0.1.0"
```

This definition can be saved as a `.tree` file and reused with `ccp generate`.

### XML Output

`ccp --xml` emits the same snapshot as an XML document that is easy to parse
with standard tooling:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<project name="my-project">
  <statistics files="2" directories="1" lines="12" size="345"/>
  <git branch="main" commit="0123456789abcdef" remote="git@example.com:owner/repo.git"/>
  <tree>
    <file name="README.md"/>
    <directory name="src">
      <file name="main.rs"/>
    </directory>
  </tree>
  <files>
    <file path="README.md"><content># My Project
</content></file>
    <file path="src/main.rs"><content>fn main() {}
</content></file>
  </files>
</project>
```

- `statistics` reports file, directory, line, and byte counts; a `tokens`
  attribute is added when `-t` / `--tokens` is used.
- `git` appears only inside a Git repository and lists the metadata that exists.
- File contents are XML-escaped but otherwise preserved verbatim inside
  `<content>`; control characters that XML cannot represent are replaced.
- Binary or oversized files become `<file ... binary="true" .../>` or
  `<file ... too-large="true" .../>` with MIME type, detection method, size,
  and detected extension instead of content.

### JSON Output

`ccp --json` emits the same snapshot as a JSON document, which is convenient
for scripts, dashboards, and other tools that already speak JSON:

```json
{
  "project": "my-project",
  "statistics": { "files": 2, "directories": 1, "lines": 12, "size": 345 },
  "git": { "branch": "main", "commit": "0123456789abcdef", "remote": "git@example.com:owner/repo.git" },
  "tree": [
    { "name": "README.md", "type": "file" },
    { "name": "src", "type": "directory", "children": [{ "name": "main.rs", "type": "file" }] }
  ],
  "files": [
    { "path": "README.md", "content": "# My Project\n" },
    { "path": "src/main.rs", "content": "fn main() {}\n" }
  ]
}
```

- `statistics` reports file, directory, line, and byte counts; a `tokens` field
  is added when `-t` / `--tokens` is used.
- `git` appears only inside a Git repository and lists the metadata that exists.
- File contents are preserved verbatim as JSON strings, so newlines and quotes
  are escaped by the encoder rather than by `ccp`.
- Binary or oversized files become
  `{ "path": …, "binary": true, "mime": …, "detected-by": …, "size": … }` or
  `{ "path": …, "too-large": true, …, "limit": … }` instead of carrying content.

### Options

#### `ccp` (snapshot) options

| Flag / Option | Description |
|---------------|-------------|
| `--include-hidden` | Include dot-files and dot-folders. |
| `--no-ignore` | Ignore `.gitignore` and `.ignore` files. |
| `-a`, `--all` | Include default-excluded directories (`target`, `node_modules`, `skills`, …). |
| `-e`, `--exclude <PAT>` | Exclude additional glob patterns (repeatable). |
| `--file-type <EXTENSION>` | Include only files with this final extension (for example `rs` or `.rs`). |
| `--max-size <BYTES>` | Skip files larger than this size (default: 1 MB). |
| `--max-chars <CHARS>` | Limit the number of characters read from each file. |
| `--head <LINES>` | Include only the first number of lines from each file. |
| `--tail <LINES>` | Include only the last number of lines from each file; conflicts with `--head`. |
| `-t`, `--tokens` | Count `o200k_base` tokens and exit. |
| `-l`, `--lines` | Output only the number of lines of code and exit. With `-v`, show a per-language breakdown. |
| `--structure`, `-s` | Output only the directory tree (Markdown). |
| `--raw` | Output raw file contents only; cannot be combined with `-s`. |
| `-r` | Apply character limits from the end of each file; requires `--max-chars`. |
| `--reverse` | Output in `.tree` definition format. |
| `--xml` | Output a structured XML snapshot; cannot be combined with `--raw`, `--reverse`, `-s`, or `--json`. |
| `--json` | Output a structured JSON snapshot; cannot be combined with `--raw`, `--reverse`, `-s`, or `--xml`. |
| `--no-content` | Omit file contents in `.tree` output. |
| `--security-scan` | Analyze exported file contents for potential credentials. |
| `--dry-run` | Preview the tree (colored) without writing. |
| `--quiet`, `-q` | Suppress non-essential output. |
| `-o`, `--output <FILE>` | Write output to a file instead of stdout. |
| `-c`, `--clipboard` | Copy output to clipboard (requires the `clipboard` feature). |
| `--no-clipboard` | Do not copy to clipboard, overriding `.ccprc` (requires the `clipboard` feature). |

Verbose mode is available for supported subcommands such as `ccp create`. With
the root `ccp` command, it is accepted only together with `-l` / `--lines`, where
`ccp -lv` prints the line count for each language.

#### `ccp reverse` options

| Flag / Option | Description |
|---------------|-------------|
| `-o`, `--output <FILE>` | Write output to this file instead of stdout. |
| `-c`, `--clipboard` | Copy the result to the system clipboard (requires the `clipboard` feature). |
| `--include-hidden` | Include hidden files and directories. |
| `--no-ignore` | Do not respect `.gitignore` / `.ignore` files. |
| `-a`, `--all` | Include default-excluded directories (like `target`, `node_modules`). |
| `-e`, `--exclude <PAT>` | Exclude additional glob patterns (repeatable). |
| `--max-size <BYTES>` | Skip files larger than this size (default: 1 MB). |
| `--max-chars <CHARS>` | Limit the number of characters read from each file. |
| `--head <LINES>` | Include only the first number of lines from each file. |
| `--tail <LINES>` | Include only the last number of lines from each file; conflicts with `--head`. |
| `-r` | Apply character limits from the end of each file; requires `--max-chars`. |
| `-t`, `--tokens` | Count `o200k_base` tokens and exit. |
| `--file-type <EXTENSION>` | Include only files with this final extension (for example `rs` or `.rs`). |
| `--no-content` | Omit file contents in the `.tree` output. |
| `--security-scan` | Analyze exported file contents for potential credentials. |
| `--dry-run` | Preview the tree (colored) without writing. |
| `--no-clipboard` | Do not copy to clipboard, overriding `.ccprc` (requires the `clipboard` feature). |
| `--verbose`, `-v` | Print extra progress info. |
| `--quiet`, `-q` | Suppress non-essential output. |

#### `ccp generate` / `ccp create` options

| Flag / Option | Description |
|---------------|-------------|
| `--input <FILE>` | Read `.tree` definition from a file. |
| `--template <NAME>` | Load a built-in or custom template. |
| `--templates-dir <DIR>` | Directory for custom templates (default: `templates/`). |
| `--inline <TEXT>` | Provide the `.tree` definition directly (newlines as `\n`). |
| `--force` | Overwrite existing files without asking. |
| `--dry-run` | Preview files to be created (colored tree). |
| `--verbose`, `-v` | Show every file/directory creation event. |
| `--quiet`, `-q` | Suppress prompts and informational messages. |

#### `ccp launcher` options

| Flag / Option | Description |
|---------------|-------------|
| `[ROOT]` | Directory where `ccp-copy.desktop` is created (default: current directory). |
| `--force` | Replace an existing CCP-generated launcher in the target directory. |

---

## Practical Examples

### Full context for an AI or code review

```bash
ccp > project-for-ai.md
```

Paste the Markdown into your chat window. The AI sees the exact tree and every
file's content.

### Quick visual scan

```bash
ccp --dry-run
```

Prints a colored tree without reading file contents.

### Create a reusable project template

```bash
ccp reverse -o python-package.tree
```

Share the `.tree` file or commit it to a template repository.

### Bootstrap a new project from a template

```bash
ccp create my-project --template python
```

### Inline one-off scaffolding

```bash
ccp generate --inline "src/
  main.rs: fn main() { println!(\"Hello\"); }
  Cargo.toml: |
    [package]
    name = \"demo\"
    version = \"0.1.0\"
    edition = \"2021\"
"
```

### Exclude logs and artifacts everywhere

```bash
ccp -e "*.log" -e "target/"
```

### Snapshot everything (including build dirs)

```bash
ccp --all > full-snapshot.md
```

### Scan a different folder and output only the tree

```bash
ccp ../another-project -s -o structure.md
```

---

## Built-in Templates

`ccp` ships with starter templates bundled at compile time. List the available
templates, including custom templates from the local templates directory:

```bash
ccp templates
ccp templates --templates-dir ./my-templates
```

Currently included:

- Systems: `c`, `cpp`, `rust`
- Backend and general-purpose: `go`, `java`, `python`, `ruby`
- Data science: `datascience`
- JavaScript and web: `node`, `react`, `typescript`, `web`

For example:

```bash
ccp create my-rust-app --template rust
ccp create my-react-app --template react
ccp create my-static-site --template web
```

Add your own by placing `.tree` files into a `templates/` directory next to
where you run `ccp`, or specify a path with `--templates-dir`.

The template loader checks:

1. `templates_dir/NAME`
2. `templates_dir/NAME.tree`
3. Built-in templates (fallback)

So you can override a built-in template by placing a file with the same name in
your custom folder.

---

## Default Exclusions

To keep snapshots clean and focused, `ccp` skips a large set of common clutter
by default. The full list is embedded in the source; it includes:

- Build and cache directories: `target/`, `node_modules/`, `skills/`, `dist/`,
  `build/`, `.next/`, `__pycache__/`, `.cache/`, …
- Version control: `.git/`
- CCP launcher artifacts: `ccp-copy.desktop`
- Lock files: `Cargo.lock`, `*.lock`
- IDE / editor: `.idea/`, `.vscode/`, `*.swp`
- OS files: `.DS_Store`, `Thumbs.db`
- Binary archives: `*.zip`, `*.tar.gz`, `*.pdf`, `*.mp4`

Use **`-a` / `--all`** to include everything (except patterns added with `-e`).
You can also create a `.mktreeignore` file in your project root to add custom
ignore patterns (one per line, same syntax as `.gitignore`).

---

## Cleanup

`ccp clean` removes generated artifacts for recognized ecosystems while keeping
source files and project metadata intact.

```text
ccp clean [ROOT] [--lang ECOSYSTEM]... [--auto] [--dry-run]
          [--deps] [--recursive] [--yes]
```

Without `--lang`, ecosystems are detected from the project root (the default
`--auto` behavior). `--lang` selects one or more built-in or custom ecosystems
and may be repeated; aliases such as `ts`, `rs`, or `py` resolve to their
canonical ecosystem. Explicitly selected ecosystems are cleaned even if their
detection marker is absent, but disabled ecosystems are rejected. Unknown or
conflicting names fail before any file is touched.

### Built-in ecosystems

| Ecosystem | Aliases | Detection markers | Default targets | `--deps` targets |
| --- | --- | --- | --- | --- |
| `js` | `javascript`, `typescript`, `ts`, `node`, `nodejs` | `package.json`, `tsconfig.json`, `jsconfig.json`, `deno.json`, `deno.jsonc`, lockfiles, common bundler/framework configs | `dist/`, `build/`, `.next/`, `.vite/` | `node_modules/` |
| `rust` | `rs`, `cargo` | `Cargo.toml` | `target/` | — |
| `python` | `py`, `python3` | `pyproject.toml`, `setup.py`, `setup.cfg`, `requirements.txt`, `Pipfile`, lockfiles, `tox.ini`, `manage.py` | `**/__pycache__/`, `**/.pytest_cache/`, `**/.mypy_cache/`, `**/.ruff_cache/`, `**/*.pyc`, `build/`, `dist/`, `**/*.egg-info/` | `.venv/`, `venv/`, `.tox/` |
| `java` | `jvm`, `maven`, `gradle` | `pom.xml`, `build.gradle`, `build.gradle.kts`, `settings.gradle`, `settings.gradle.kts` | `target/`, `build/` | `.gradle/` |
| `c` | `cpp`, `cxx`, `c++`, `cc`, `c-cpp` | `CMakeLists.txt`, Makefiles, `meson.build`, `configure.ac`, `configure.in`, `conanfile.*`, `vcpkg.json` | `build/`, `cmake-build-*/`, `CMakeFiles/`, `*.o`, `*.obj`, `*.a`, `*.so`, `*.dylib`, `*.exe` | — |
| `dotnet` | `cs`, `csharp`, `c_sharp`, `c#` | `*.csproj`, `*.fsproj`, `*.vbproj`, `*.sln`, `global.json`, `Directory.Build.props`, `Directory.Build.targets` | `bin/`, `obj/` | — |

Only `*` wildcards and a leading `**/` recursive prefix are supported. Absolute
paths, `..`, broad catch-all patterns, and unsupported glob syntax are
rejected. Recursive matching skips VCS, dependency, and generated directories
rather than descending into them.

### Options and interaction

- `--dry-run` prints the plan without prompting or changing files. If
  `dry_run = true` is set in `.ccprc`, `--yes` cannot bypass preview mode.
- `--deps` adds dependency directories for the selected ecosystems. Dependency
  directories are never removed otherwise.
- `--recursive` discovers nested projects under the root and plans each one. A
  target already covered by an ancestor target is removed from the plan.
- Destructive cleanup prompts `[y/N]` and requires an interactive terminal.
  Redirected or piped input is refused unless `--yes` (`-y`) explicitly
  authorizes deletion.
- `--auto` is the default when `--lang` is omitted and conflicts with `--lang`.

### Safety guarantees

- Target paths are project-relative and validated against the project boundary;
  symlink ancestors and containment are checked again immediately before
  deletion.
- Symbolic links are never followed. Symlinks inside a removable directory are
  unlinked without touching their destinations, and a symlinked target is
  skipped.
- Lockfiles, version-control metadata, essential project configuration, and
  selected ecosystem detection markers are protected everywhere they are found.
  Source files and source directories are protected when a target would remove
  them directly.
- Configured `exclude` patterns are honored inside removable targets and are
  never deleted. A target containing excluded or protected entries is reported
  as partially removed and its surviving directory is kept.
- Scan and deletion failures are reported with paths and cause a nonzero exit
  status; targets with any failed deletion are never reported as fully removed.
- `--recursive` and target scanning do not follow symlinks or descend into
  repository metadata and generated/dependency directories.

### Cleanup examples

```bash
# Preview auto-detected cleanup
ccp clean ./my-project --dry-run

# Remove generated outputs for JavaScript/TypeScript only
ccp clean ./my-project --lang js --yes

# Also remove dependency directories
ccp clean ./my-project --lang python --deps --yes

# Clean every detected nested project in a monorepo
ccp clean ./monorepo --recursive --dry-run
```

---

## Integration Tips

- **Piping to clipboard**: `ccp | xclip -selection clipboard` (if not using `-c`).
- **CI / scripts**: use `-q` and `--force` to avoid interactive prompts.
- **Templating engine**: you can pre-process `.tree` files with environment
  variables or `sed` before feeding them to `ccp generate`.

---

## Code Search

Code search is local-first. `ccp index` scans eligible source files and stores
chunks in a local SQLite database. `ccp search` reads that index; it does not
rescan the working tree or contact a network service. Run `ccp index` again to
pick up source changes.

### Supported languages and chunking

The scanner indexes these source extensions (case-insensitive):

`c`, `cc`, `cpp`, `cs`, `cxx`, `go`, `h`, `hh`, `hpp`, `java`, `js`, `jsx`,
`kt`, `kts`, `mjs`, `cjs`, `php`, `py`, `pyi`, `rb`, `rs`, `sh`, `swift`, `ts`,
`tsx`.

Tree-sitter grammars are bundled for Rust, Python, JavaScript/JSX, TypeScript,
and TSX. Other indexed extensions use text chunks. Tree-sitter extracts syntax;
it does not resolve types, imports, dynamic calls, or cross-file relationships.
Malformed files can produce partial chunks with diagnostics. Unsupported files
and files with no recognized declarations produce labeled file chunks; empty
files produce no chunks.

Chunks hold exact UTF-8 slices with one-based inclusive line numbers and
zero-based half-open byte offsets. Adjacent Rust doc comments and JSDoc are
included when they start on their own line with no intervening blank line or
ordinary comment. Python groups decorators with declarations and records a
first-statement docstring. Parent and child chunks can overlap so callers can
retrieve either the container or the individual symbol. Large declarations are
split deterministically at statement, member, syntax, or line boundaries, with
a default cap of 4096 bytes per chunk. Each piece keeps its symbol and parent
information.

### Local code index

```bash
ccp index
ccp index /path/to/project
ccp index --status
ccp index --rebuild
ccp index --index-dir /path/to/indexes
```

The default index is `ccp/indexes/<repository-id>/index.db` under the platform's
user cache directory (on Linux, `$XDG_CACHE_HOME` or `~/.cache`). The default
location is outside the repository. Override the parent of the per-repository
directories with `--index-dir` or `index_dir` in `.ccprc`. For `index`, local
configuration comes from the selected repository. Explicit CLI flags override
global configuration, which overrides local configuration. Relative CLI paths
are resolved from the working directory; relative config paths are resolved next
to their config file. Use the same override for updates, status, and rebuilds.

The index stores source locally. SQLite is bundled through `rusqlite`; a build
needs a C compiler but no system SQLite install. The index checks for FTS5 and
uses its `unicode61` tokenizer for exact chunk text, symbol names, display paths,
and documentation. Paths used as keys are native bytes, separate from the
display text used by FTS. The repository ID hashes the canonical root. Moving
the root or copying an index between platforms is outside this format's
compatibility guarantees.

Each update scans eligible files using the existing ignore rules and
`include_hidden`, `exclude`, and `max_size` settings. Unchanged file hashes skip
parsing and writes to file, chunk, diagnostic, and FTS records. A failed scan,
stale source read, or write rolls back the update. SQLite serializes writers;
if an update is locked, retry once the other operation finishes. A scan is a
point-in-time inventory of individual files, so rerun after concurrent edits.

Use `--rebuild` when scanner or chunking settings change or when implementation
revisions invalidate saved chunks. Rebuilding replaces indexed data in one
transaction. Schema version 2 adds vectors through an atomic migration on the
next index or embedding update. Lexical search can still read version 1
directly. For a corrupt or incompatible database, keep the original and use a
fresh `--index-dir`. The index API is available in `search::index`.

When grammar, chunk extraction, or scanner policy changes invalidate saved
chunks, update the corresponding implementation revision in
`src/search/index/sync.rs`.

| `ccp index [ROOT]` option | Behavior |
| --- | --- |
| `--status` | Read the saved index; conflicts with rebuild and embedding flags. |
| `--rebuild` | Reprocess all eligible files; use when scan settings change. Combine with `--embeddings` to refresh vectors. |
| `--index-dir DIR` | Parent for repository index directories; also configurable as `index_dir`. |
| `--include-hidden` | Include hidden entries subject to ignore rules; also configurable as `include_hidden` (default false). |
| `-e`, `--exclude GLOB` | Exclude a matching path; repeatable. An explicit list replaces configured `exclude`. |
| `--max-size BYTES` | Skip files larger than this size; also configurable as `max_size` (default 1,048,576). |
| `-q`, `--quiet` | Suppress the progress message; keep results and errors. Also configurable as `quiet`. |
| `--embeddings`, `--reembed` | Synchronize missing or changed vectors, or regenerate all vectors with `--reembed`. |
| `--model-dir DIR`, `--runtime FILE` | Provisioned model directory (defaults to the user cache) and installed ONNX Runtime library. Used only when embeddings are needed. |

### BM25 lexical search

Keyword search works without model assets or ONNX Runtime:

```bash
ccp index
ccp search "authentication middleware" --lexical-only
ccp search '"request validation"' --lexical-only --path src/ --limit 5
ccp search handleReq --lexical-only --root /path/to/project
```

Search reads the existing index without scanning the repository or contacting
any service. Use the same `--root` and `--index-dir` settings as the index (the
root is positional for `ccp index`). Run `ccp index` again to pick up source
changes. Paths in results and in `--path` are relative to the root.

In the lexical channel, unquoted words must all match in a chunk and can match
token prefixes. Code punctuation such as underscores, dots, and parentheses
separates terms. Put double quotes around words to require a contiguous phrase.
Raw FTS operators are treated as ordinary input. An unclosed quote returns an
error; a query without words has no lexical matches.

Keyword results show the indexed line range, symbol, and a snippet with matched
text in brackets. BM25 gives extra weight to symbol names; equal scores sort by
native path and source position. Repeated or overlapping matches for the same
symbol are coalesced; distinct symbols can appear at overlapping ranges. The
default result limit is 10, and the maximum is 100. Library callers can use
`search::index::IndexLocation::search_lexical`.

### Local semantic retrieval

The library's `IndexLocation::synchronize_embeddings` embeds the chunks saved by
`ccp index`. `IndexLocation::search_semantic` compares them by exact cosine
similarity. Vectors are stored in SQLite as little-endian 32-bit floats, with
model ID, revision, dimensions, and input format version. Short symbol, parent,
and path context is prepended within a quarter of the source character count,
capped at 128 characters. Removed chunks lose their vectors in the same
transaction. Stable chunk IDs retain their vectors unless their input context
changes; moving code to different byte offsets can change its ID.

After a lexical update, synchronize embeddings again before semantic search.
To replace the model or recompute all vectors, pass `EmbeddingUpdate::Reembed`
(or `--reembed` to `ccp index` or the semantic example). This replaces only
vectors and model metadata and rolls back on failure.

The `semantic-fastembed` feature is enabled by default so that the standard
binary can run hybrid search. It adds build dependencies, but loads ONNX
Runtime dynamically only when embedding is needed. To build without those
dependencies and keep clipboard support, use
`cargo build --no-default-features --features clipboard`; use
`ccp search --lexical-only` with that build.

The backend uses quantized Jina Embeddings v2 Base Code
(`jinaai/jina-embeddings-v2-base-code`, revision
`516f4baf13dec4ddddda8631e019b5737c8bc250`), with mean pooling, 768 dimensions,
and a 512-token input limit. Install a trusted ONNX Runtime CPU library
compatible with API 24 or newer and pass its path with `--runtime`. Building and
running the tests does not download a model or require the runtime.

Provision the model once using these commands, or copy the same files from
another machine. The CLI and example use the platform cache by default. On
Linux:

```bash
revision=516f4baf13dec4ddddda8631e019b5737c8bc250
model_dir="${XDG_CACHE_HOME:-$HOME/.cache}/ccp/models/jina-embeddings-v2-base-code/$revision"
mkdir -p "$model_dir"
(
  set -e
  for file in config.json tokenizer.json tokenizer_config.json special_tokens_map.json onnx/model_quantized.onnx; do
    curl --fail --location "https://huggingface.co/jinaai/jina-embeddings-v2-base-code/resolve/$revision/$file" \
      --output "$model_dir/${file##*/}"
  done
)
```

The five files total about 157 MiB. The backend verifies their SHA-256 hashes
and loads them from disk, with no download fallback or telemetry. Set
`--model-dir` to reuse a cache on another machine or in another directory. Once
build dependencies and model files are available, run the example offline:

```bash
cargo run --offline --features semantic-fastembed --example semantic_search -- \
  --root examples/semantic-fixture --model-dir "$model_dir" \
  --runtime /path/to/libonnxruntime.so --index-dir "$(mktemp -d)" \
  'Progressively wait longer after each failed request' \
  'Hide credentials before writing diagnostic output' \
  'Discard outdated entries from memory'
```

On Linux with ONNX Runtime 1.29.0, the five-function fixture returned these top
results even though the matching functions do not use the query's terms:

| Query | Top symbol | Cosine |
|---|---|---:|
| Progressively wait longer after each failed request | `backoff` | 0.4193 |
| Hide credentials before writing diagnostic output | `redact` | 0.3900 |
| Discard outdated entries from memory | `evict_expired` | 0.5277 |

The cached rerun generated zero vectors and reused all five. This fixture is a
reproducible relevance check; it does not measure quality across repositories.

### Hybrid and keyword search

With the local model files provisioned, point `ccp` at the installed ONNX
Runtime library:

```bash
runtime=/path/to/libonnxruntime.so
ccp index --embeddings --runtime "$runtime"
ccp search "Where is authentication enforced?" --runtime "$runtime"
ccp search "database connection pooling" --semantic-only --runtime "$runtime"
ccp index --reembed --runtime "$runtime"
```

Pass `--model-dir` to both commands if the assets live outside the default
cache. `--embeddings` updates the lexical index first, then generates only
missing or invalidated vectors. `--reembed` replaces every vector. If the
embedding step fails, its transaction rolls back and the saved lexical update
remains usable. Hybrid and semantic search report missing, stale, or
incompatible embeddings and tell you how to refresh them. Search reads the
saved index; it does not detect changes in the working tree until you reindex.

Hybrid search ranks up to 100 candidates from each channel within the same
index snapshot. Reciprocal Rank Fusion adds `1 / (60 + rank)` for each channel
where a chunk appears, using one-based ranks. It does not add the BM25 and
cosine scores. Matching chunk IDs produce one hit with both ranks. Ties sort by
native path, starting line, ending line, then chunk ID. `--rrf-k` adjusts
smoothing: smaller values emphasize top ranks, while larger values flatten rank
differences. The library's `IndexLocation::search_hybrid` returns the fused
score and rank, both channel ranks, symbol, path, exact indexed line range, and
source text. The CLI shows a preview and uses `-` when a channel did not
retrieve the chunk.

| `ccp search QUERY` option | Behavior |
| --- | --- |
| `--root DIR`, `--index-dir DIR` | Repository root (defaults to current directory) and index parent. |
| `--path PATH`, `--limit N` | Restrict to a repository-relative file or directory; return 1–100 hits (default 10). |
| `--lexical-only`, `--semantic-only` | Use one channel instead of hybrid. These flags are mutually exclusive. |
| `--rrf-k N` | Positive hybrid smoothing constant (default 60); conflicts with either single-channel flag. |
| `--model-dir DIR`, `--runtime FILE` | Local model directory and ONNX Runtime library for semantic or hybrid search. |
| `--json` | Output a versioned JSON object instead of terminal text. |

```bash
ccp search backoff --lexical-only --json
```

JSON schema version 1 has `schema_version`, `mode` (`lexical`, `semantic`, or
`hybrid`), and a `results` array in rank order. Each hit has `path` (a
repository-relative display path, potentially lossy for non-UTF-8 filenames),
`start_line` and `end_line` (one-based inclusive), `symbol_kind`, `symbol`
(qualified where available), `rank`, `score`, `lexical_rank`, and
`semantic_rank`. Ranks are one-based. Absent symbols and channel ranks are
`null`. Score is negated BM25, cosine similarity, or RRF for the chosen mode;
compare scores only within that mode. Zero hits produce an empty array with
exit code 0. Errors go to stderr and return nonzero; Clap argument errors return
2, and runtime errors return 1.

See [the hybrid evaluation report](examples/hybrid-eval.md) for the frozen
corpus, relevance judgments, and measurements. Benchmarks and reproduction
commands are in [the release performance report](examples/search-benchmark.md).

### Explain indexed code with an LLM

`ccp explain` uses the same local embeddings and hybrid index as `ccp search`.
Synchronize the index with `ccp index --embeddings` first. Neither indexing nor
ordinary search contacts an LLM.

```bash
# Start a local Ollama daemon with OLLAMA_NO_CLOUD=1 and use an installed model.
ccp explain "How is authentication enforced?" --runtime "$runtime" \
  --provider ollama --llm-model "$ollama_model"

# Set OPENAI_API_KEY in your environment before running this command.
ccp explain "How is authentication enforced?" --runtime "$runtime" \
  --provider openai-compatible --llm-model "$remote_model" \
  --endpoint https://api.example.com/v1 --allow-remote
```

Set `provider`, `model`, `endpoint`, `api_key_env`, `timeout_secs`, `limit`, and
`context_tokens` in the optional `[llm]` section of `.ccprc`. CLI options
override the global file, which overrides the repository file. Keep remote
settings in a trusted configuration. Save the **name** of a credential
environment variable or an OS keyring reference in the config (see provider defaults below). The Ollama
endpoint defaults to `http://127.0.0.1:11434` and must be a literal loopback
address. Use a trusted daemon with its cloud features disabled.

| Provider | CLI identifier | Default base URL | Default key variable |
| --- | --- | --- | --- |
| Ollama | `ollama` | `http://127.0.0.1:11434` | None |
| OpenAI | `openai` | `https://api.openai.com/v1` | `OPENAI_API_KEY` |
| Claude | `anthropic` | `https://api.anthropic.com/v1` | `ANTHROPIC_API_KEY` |
| Gemini | `gemini` | `https://generativelanguage.googleapis.com/v1beta` | `GEMINI_API_KEY` |
| Groq | `groq` | `https://api.groq.com/openai/v1` | `GROQ_API_KEY` |
| DeepSeek | `deepseek` | `https://api.deepseek.com` | `DEEPSEEK_API_KEY` |
| OpenRouter | `openrouter` | `https://openrouter.ai/api/v1` | `OPENROUTER_API_KEY` |
| Custom | `openai-compatible` | Required | `OPENAI_API_KEY` |

Choose a model that supports text output and JSON explanations. Models can be entered manually or discovered with your permission. Changing providers in a higher-priority configuration or
CLI invocation resets inherited endpoint, model and credential
settings. Supply a model for the new provider.

For example, with `GEMINI_API_KEY` set:

```bash
ccp explain "How does authentication work?" \
  --provider gemini --llm-model "$gemini_model" --allow-remote
```


Remote explanations require an explicitly configured remote provider, an HTTPS
endpoint, and `--allow-remote` on each invocation. Before sending the question
and the selected indexed chunks, the CLI prints the destination, file ranges,
and estimated prompt size to stderr. Redirects and environment proxies are
disabled. Use `--path` to narrow what can be shared. The default limit is six
chunks (maximum 20), the default context budget is 4,096 estimated tokens
(maximum 16,384), and the default timeout is 60 seconds per request. The budget
includes the question and instructions; chunks that do not fit are skipped.
Ctrl-C stops the local command; a request already received by a server may
continue there.

The model is asked to treat repository text as data and report when evidence is
insufficient. Each displayed citation comes from a chunk actually sent to the
model. Citation validation does not prove that model prose is correct; check the
cited code before relying on an explanation.

| `ccp explain QUERY` option | Behavior |
| --- | --- |
| `--root DIR`, `--index-dir DIR` | Repository root (defaults to current directory) and index parent. |
| `--path PATH` | Restrict retrieved evidence to a repository-relative file or directory. |
| `--model-dir DIR`, `--runtime FILE` | Local embedding model directory and ONNX Runtime library; separate from the LLM. |
| `--provider PROVIDER` | Select any identifier in the provider table; no default provider. |
| `--llm-model MODEL`, `--endpoint URL` | Provider model and base URL; include a path like `/v1` if required by the remote API. |
| `--api-key-env NAME` | Remote credential environment variable name (provider-specific default). |
| `--timeout-secs N`, `--limit N`, `--context-tokens N` | Request timeout (1–600 seconds), chunk limit (1–20), and estimated input budget (1–16,384 tokens). |
| `--allow-remote` | Permit this command to share the question and selected chunks; CLI only. |

### Troubleshooting code search

| Symptom | What to do |
| --- | --- |
| File absent or a hit has no symbol | Check ignore rules, `--exclude`, hidden-file policy, and size limit. Indexed extensions without a grammar (such as Go, C, or Java) use text chunks. Files outside the [source extension list](src/search/scanner.rs) are skipped. Broken syntax can yield partial chunks; use the matching release's bundled grammars if a build reports a grammar version mismatch. |
| FTS5 unavailable | Use a ccp build with bundled SQLite and FTS5. An ordinary source build does not need system SQLite. |
| Index missing, corrupt, or incompatible | Check the repository root and `--index-dir`. Create a missing index with `ccp index`. Preserve corrupt or incompatible databases and build into a fresh `--index-dir`; `--rebuild` does not bypass schema validation. |
| Changed source or stale vectors | Rerun `ccp index`; include `--embeddings` to resynchronize changed chunks. Use `--rebuild` after changing scan settings, and `--reembed` to regenerate all vectors. |
| Database busy or locked | Let the other indexing process finish and retry. SQLite serializes writers; a writer may wait up to two seconds for a lock. Search reads committed data and can also return a lock error during a conflicting write. If a process is interrupted, let SQLite recover on the next index run; do not delete its rollback journal. |
| Runtime or embedding model missing or incompatible | Use `--lexical-only` until the pinned files and the CPU library for your OS and architecture are installed. Supply `--model-dir` and `--runtime`; check the model revision and use `--reembed` for mismatched stored vectors. Without `semantic-fastembed`, rebuild with the default features or enable it explicitly. |
| Explanation provider missing or unavailable | Check `--provider`, model, endpoint, and credential variable name. For Ollama, verify the local daemon and installed model. For remote providers, check HTTPS, per-call consent, and model JSON output support. Retry a rate limit later; increase `--timeout-secs` if appropriate. Use ordinary search while the provider is unavailable. |

No model download occurs during indexing, searching, or explaining. With the
files available, lexical and hybrid searches run offline.

### Privacy and network behavior

- Repository scanning, indexing, lexical search, semantic search, and hybrid
  ranking run locally.
- `ccp index` and `ccp search` do not contact an LLM or a remote API.
- Model files are provisioned manually and loaded from disk; no download
  fallback or telemetry is used.
- `ccp explain` contacts an LLM only when you explicitly select a provider.
  Remote providers also require an HTTPS endpoint and `--allow-remote` on each
  invocation.
- Snapshot and scaffold commands may check crates.io for update notifications.
  `index`, `search`, and `explain` skip this check.
- `--security-scan` is opt-in and pattern-based. It is a mitigation, not a
  guarantee that output contains no secrets.

### Known limitations

- Tree-sitter extracts syntax only. It does not resolve types, imports, dynamic
  calls, or complete cross-file semantics.
- Semantic retrieval compares all eligible vectors exactly. There is no HNSW or
  separate vector database.
- Optional LLM reranking is not implemented. `ccp explain` explains retrieved
  evidence; it does not rerank search results.
- MCP integration, IDE extensions, and agent workflows are not implemented.
- Hybrid search validation was run on x86-64 Linux. macOS CI runs lexical-only
  build and test checks; hybrid checks were not run on macOS or Windows.
- Desktop launcher generation is Linux-only.
- The AUR and Nix packages are not built by repository CI.

See [ROADMAP.md](ROADMAP.md) for future ideas that are not part of v2.0.0.

---

## License

GPLv3 (GPL-3.0-or-later) – see [LICENSE](LICENSE).
Copyright (c) 2026 Arad Pilevar Javid.

Third-party notices are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

---

## Contributing

Feedback, issues, and pull requests are welcome. See
[CONTRIBUTING.md](CONTRIBUTING.md) for development checks and pull request
guidance. To add a built-in template, place a `.tree` file in the `templates/`
directory; the build script picks it up automatically.

Please report security vulnerabilities privately according to
[SECURITY.md](SECURITY.md), not through a public issue.

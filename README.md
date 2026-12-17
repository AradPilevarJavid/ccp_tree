# ccp
(crate: `ccp_tree`)

> 📸 Snapshot · 📋 Blueprint · 🏗️ Scaffold  
> Capture a directory into a portable format and recreate it anywhere.

[![Crates.io](https://img.shields.io/crates/v/ccp_tree)](https://crates.io/crates/ccp_tree)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)

`ccp` is a command‑line tool I built for daily use. It turns a folder into a human‑readable, copy‑paste‑friendly **snapshot**, and that same snapshot back into a real directory tree. Written in Rust 🦀 with a lot of love ❤️.

- 📄 **Snapshot** a project to Markdown (full content + tree) or a concise `.tree` definition.
- 📋 **Blueprint** – a single file that represents your entire project structure and contents.
- 🏗️ **Scaffold** – recreate the layout with a single command; perfect for bootstrapping, sharing ideas, or feeding LLMs full context.

It’s built for quick pasting into chat windows, code reviews, bug reports, and for generating repeatable project templates. Kinda neat actually 😄.

<p align="center">
  <img src="ccp.gif" alt="ccp demo"/>
</p>


---

## Features ✨

- 📄 **Markdown output** – full project tree + every file inside fenced code blocks.
- 🧾 **XML output** (`--xml`) – the same snapshot as a structured, machine-readable XML document.
- 🗂️ **JSON output** (`--json`) – the same snapshot as a JSON document for programmatic use.
- 🌲 **Tree‑only mode** (`--structure`) – just the directory hierarchy and structure.
- 🔁 **Reverse mode** – emit a `.tree` definition that can later be rebuilt.
- 🛠️ **Generate / Create** – turn a `.tree` definition (file, inline, or template) into real files.
- 🧩 **Template system** – bundled templates (Python, …) + custom templates directory.
- 🔍 **Smart ignores** – respects `.gitignore` / `.ignore`, plus a comprehensive default exclude list (node_modules, target, __pycache__, …).
- 📋 **Clipboard support** – optional; copies output directly to the clipboard.
- 🧹 **Flexible filtering** – include hidden files, skip default ignores, add custom glob patterns, limit file size.
- 🗂️ **File-type filtering** – include only files with a requested extension while preserving their directory paths.
- 🎨 **Colored tree preview** – visual inspection with `--dry-run`.
- 🖱️ **Desktop launcher generation (Linux)** – create a clickable launcher that runs `ccp -c` in that project folder.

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
`index`, `search`, and `explain` skip this check. Use your package manager
to update a packaged installation.

See [CHANGELOG.md](CHANGELOG.md) for version history and release changes.

Build with stable Rust and a C toolchain for bundled SQLite and Tree-sitter.
Defaults enable `clipboard` and `semantic-fastembed`. The latter compiles
FastEmbed and loads ONNX Runtime only when embeddings are needed. To install
the current checkout into a fresh prefix:

```bash
prefix=$(mktemp -d)
cargo install --locked --path . --root "$prefix"
"$prefix/bin/ccp" --help
```

Use `--no-default-features` for a lexical-only installation, or add
`--features clipboard` to keep clipboard support. On Linux the clipboard
tries `wl-copy` (Wayland) and `xclip` (X11), then falls back to `arboard`.
Desktop launcher generation is Linux-only and requires clipboard support.
Search release checks were run on x86-64 Linux. macOS CI runs lexical-only
build and test checks; hybrid checks were not run on macOS or Windows. Model
and runtime assets are provisioned separately.


### Install from the Arch User Repository

```bash
yay -S ccp_tree
```

The AUR recipe builds an upstream tag with Cargo and installs its generated
manual pages. Repository CI does not build the AUR package. The search
examples below describe the current checkout; older published versions may
predate search.

### Install with NixOS

#### Add ccp as a flake input

In your system flake's `flake.nix`, add ccp to `inputs`:

```nix
inputs = {
  nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  ccp.url = "github:aradpilevarjavid/ccp_tree";
  ...
};
```

#### Import the module in your NixOS configuration

Pass `ccp` through to your modules (e.g. via `specialArgs` if using
flakes directly, or however your setup threads flake inputs to modules),
then import it alongside your other modules:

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

Add it to your system packages inside ```environment.systemPackages``` or to your user packages using [home-manager](https://github.com/nix-community/home-manager) by adding it inside of ```home.packages```.



The flake builds with Cargo defaults and installs generated manual pages.
Repository CI does not build the Nix package. Supply the model files and a
compatible ONNX Runtime shared library separately.

## Man Pages 📚

`ccp(1)` includes every subcommand. Standalone pages are available for
`ccp-index`, `ccp-search`, `ccp-explain`, `ccp-generate`, `ccp-create`,
`ccp-reverse`, `ccp-templates`, `ccp-launcher`, and `ccp-update`.

### Installed via AUR (Arch Linux)
Man pages are installed automatically – just run:

```bash
man ccp
man ccp-index
man ccp-search
man ccp-explain
```

### Installed via `cargo install`
Cargo does **not** install man pages by default. To install them manually:

1. **Generate the man pages** (this uses the `ccp-mangen` binary that comes with the crate):

   ```bash
   ccp-mangen --output-dir /tmp/ccp-man
   ```

2. **Install them for your user** (no `sudo` required):

   ```bash
   mkdir -p ~/.local/share/man/man1
   cp /tmp/ccp-man/*.1 ~/.local/share/man/man1/
   ```

3. **Make `man` aware of the location**. Add this line to your `~/.bashrc`, `~/.zshrc`, or equivalent:

   ```bash
   export MANPATH="$HOME/.local/share/man:$MANPATH"
   ```

   Then reload your shell:
   ```bash
   source ~/.bashrc   # or ~/.zshrc
   ```

4. **Test it**:
   ```bash
   man ccp
   ```

### Optional: system‑wide installation (requires `sudo`)
```bash
sudo cp /tmp/ccp-man/*.1 /usr/local/share/man/man1/
sudo mandb
```

### View man pages without installing
If you just want to read them once, you can pipe directly to `man`:

```bash
cargo run --quiet --bin ccp-mangen -- --stdout | man -l -
```

Or generate a single file and open it:
```bash
cargo run --release --bin ccp-mangen
man -l target/man/ccp.1
```

> **Tip:** `ccp-mangen --help` shows all output options (output dir, stdout, etc.).



---

## Configuration (`.ccprc`) ⚙️

`ccp` reads two optional TOML configuration files:

1. `./.ccprc` — local project configuration
2. `~/.ccprc` — global user configuration

Priority is: explicit CLI arguments > global config > local config > built-in
defaults. This means your global preferences remain authoritative, while the
local file can provide project defaults for settings not defined globally.

Example:

```toml
templates_dir = "templates"
clipboard = true
max_size = 1048576
max_chars = 12000
file_type = "rs"
exclude = ["*.generated", "secrets/"]
security_scan = false
quiet = false
```

Relative `templates_dir` and `index_dir` paths are resolved from the directory
containing the `.ccprc` that defines them. Arrays such as `exclude` replace the
lower-priority array instead of being appended.

Most reusable flags can be configured, including `include_hidden`, `no_ignore`,
`all`, `file_type`, `head`, `tail`, `from_end`, `no_content`, `structure`,
`reverse`, `raw`, `xml`, `dry_run`, `verbose`, `quiet`, `security_scan`, and `force`.

If `clipboard = true`, use `--no-clipboard` for a single command that should
print or write normally instead.

The repository includes a commented [`.ccprc`](.ccprc) example that can be
copied to your home directory and customized.

---

## Quick Start ⚡

Work from any directory; by default `ccp` scans the current folder.

```bash
ccp                    # full Markdown snapshot → stdout
ccp > snapshot.md      # save to file
ccp -o output.md       # write directly to a file
ccp --xml              # structured XML snapshot → stdout
ccp --json             # structured JSON snapshot → stdout
ccp -s                 # only the folder tree, no contents
ccp --reverse          # output a .tree definition
```

---

## Usage 🧑‍💻

### The fastest way to capture the structure and recreate in one pipe

```bash
ccp reverse | ccp generate -f -q
```

```
ccp [ROOT] [OPTIONS]
ccp reverse [ROOT] [OPTIONS]
ccp generate [ROOT] [OPTIONS]
ccp create [ROOT] [OPTIONS]        # alias for generate
ccp launcher [ROOT] [OPTIONS]
```

### 1. 📸 Snapshot a folder (default)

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

### 2. 🔁 Reverse – create a `.tree` template

```bash
ccp reverse                         # current dir
ccp reverse /path/to/project        # specific folder
ccp reverse -o template.tree        # write to file
ccp reverse --no-content            # omit file contents
```

### 3. 🏗️ Generate / Create – materialise a `.tree` definition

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

**Overwrite safety:** the command asks before overwriting existing files.  
Use `--force` to skip prompts, and `--quiet` to suppress them entirely.

**Dry‑run** previews the files that would be created, without touching disk:

```bash
ccp generate --dry-run --input blueprint.tree
```

### 4. 🖱️ Launcher – create a double-click file for `ccp -c` (Linux)

```bash
ccp launcher                       # create launcher in current directory
ccp launcher /path/to/project      # create launcher in a specific directory
ccp launcher /path/to/project --force
```

This creates `ccp-copy.desktop` in the target directory.
Double-click it in your Linux file manager to run `ccp -c` against the
directory containing that launcher.

Notes:
- Linux desktop support only in this release.
- The launcher uses `ccp` from your `PATH` (no hardcoded binary path).
- If `ccp` is missing, or `ccp -c` fails, errors are shown in a terminal window.
- Most desktop environments require the file to be executable/trusted before
  launching (`chmod +x ccp-copy.desktop`; GNOME may still require marking as trusted).
- Existing unrelated `ccp-copy.desktop` files are never overwritten. Use
  `--force` only to replace a previously generated CCP launcher.

---

## The `.tree` Definition Format 📝

A lightweight, indentation‑based format that describes files and directories.

### Syntax Rules

- Each line is an entry, indented with **two spaces** per level.
- **Directories** end with a trailing `/`.  
  Example: `src/`
- **Files** are just the name.
  Empty files have no extra content marker.
- **Single‑line contents** follow a colon (`:`):  
  `README.md: # My Project`
- **Multi‑line contents** use a pipe `|` after the colon, then indent content lines by **two extra spaces**:  
  ```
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
- With `--security-scan`, `ccp` warns on stderr when it finds common
  credential patterns such as private keys, API keys, access tokens, JWTs, or
  password assignments. Warnings show only the file, line, and credential type;
  matched values are never printed. Security analysis is disabled by default;
  use `--exclude` to omit affected files.

### Example

```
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

---

## XML Output 🧾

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

---

## JSON Output 🗂️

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

---

## Options ⚙️

### Global / `ccp` (snapshot) & `ccp reverse` options
### if you run ccp --help you will see:

| Flag / Option               | Description |
|-----------------------------|-------------|
| `--include-hidden`          | Include dot‑files and dot‑folders. |
| `--no-ignore`               | Ignore `.gitignore` and `.ignore` files. |
| `-a`, `--all`               | Include default‑excluded directories (target, node_modules, skills, …). |
| `-e`, `--exclude <PAT>`     | Exclude additional glob patterns (repeatable). |
| `--file-type <EXTENSION>`   | Include only files with this final extension (for example `rs` or `.rs`). |
| `--max-size <BYTES>`        | Skip files larger than this size (default: 1 MB). |
| `--max-chars <CHARS>`        | Limit the number of characters read from each file (for AI context windows). |
| `--head <LINES>`             | Include only the first number of lines from each file. |
| `--tail <LINES>`             | Include only the last number of lines from each file; conflicts with `--head`. |
| `-t`, `--tokens`             | Count `o200k_base` tokens and exit. |
| `-l`, `--lines`              | Output only the number of lines of code and exit. |
| `--structure`, `-s`         | Output only the directory tree (Markdown). |
| `--raw`                     | Output raw file contents only; cannot be combined with `-s`. |
| `-r`                        | Apply character limits from the end of each file. |
| `--reverse`                 | Output in `.tree` definition format. |
| `--xml`                     | Output a structured XML snapshot; cannot be combined with `--raw`, `--reverse`, `-s`, or `--json`. |
| `--json`                    | Output a structured JSON snapshot; cannot be combined with `--raw`, `--reverse`, `-s`, or `--xml`. |
| `--no-content`              | Omit file contents in `.tree` output. |
| `--security-scan`           | Analyze exported file contents for potential credentials. |
| `--dry-run`                 | Preview the tree (colored) without writing. |
| `--quiet`, `-q`             | Suppress non‑essential output. |
| `-o`, `--output <FILE>`     | Write output to a file instead of stdout. |
| `-c`, `--clipboard`         | Copy output to clipboard (requires the `clipboard` feature). |
| `--no-clipboard`             | Do not copy to clipboard, overriding `.ccprc` (requires the `clipboard` feature). |

Verbose mode is available for supported subcommands such as `ccp create`; it
cannot be used with the root `ccp` command.

### `ccp launcher` options
### if you run ccp launcher --help you will see:

| Flag / Option                | Description |
|------------------------------|-------------|
| `[ROOT]`                     | Directory where `ccp-copy.desktop` is created (default: current directory). |
| `--force`                    | Replace an existing CCP-generated launcher in the target directory. |

### `ccp generate` / `ccp create` options
### if you run ccp create --help you will see:

| Flag / Option                | Description |
|------------------------------|-------------|
| `--input <FILE>`             | Read `.tree` definition from a file. |
| `--template <NAME>`          | Load a built‑in or custom template. |
| `--templates-dir <DIR>`      | Directory for custom templates (default: `templates/`). |
| `--inline <TEXT>`            | Provide the `.tree` definition directly (newlines as `\n`). |
| `--force`                    | Overwrite existing files without asking. |
| `--dry-run`                  | Preview files to be created (colored tree). |
| `--verbose`, `-v`            | Show every file/directory creation event. |
| `--quiet`, `-q`              | Suppress prompts and informational messages. |

### `ccp reverse` option
### if you run ccp reverse --help you will see:

| Flag / Option                | Description |
|------------------------------|-------------|
| `-o`, `--output <FILE>`      | Write output to this file instead of stdout. |
| `-c`, `--clipboard`          | Copy the result to the system clipboard (requires the `clipboard` feature). |
| `--include-hidden`           | Include hidden files and directories. |
| `--no-ignore`                | Do not respect `.gitignore` / `.ignore` files. |
| `-a`, `--all`                | Include default‑excluded directories (like `target`, `node_modules`). |
| `-e`, `--exclude <PAT>`      | Exclude additional glob patterns (repeatable). |
| `--max-size <BYTES>`         | Skip files larger than this size (default: 1 MB). |
| `--max-chars <CHARS>`         | Limit the number of characters read from each file (for AI context windows). |
| `--head <LINES>`              | Include only the first number of lines from each file. |
| `--tail <LINES>`              | Include only the last number of lines from each file; conflicts with `--head`. |
| `-r`                          | Apply character limits from the end of each file. |
| `-t`, `--tokens`              | Count `o200k_base` tokens and exit. |
| `--file-type <EXTENSION>`     | Include only files with this final extension (for example `rs` or `.rs`). |
| `--no-content`               | Omit file contents in the `.tree` output. |
| `--security-scan`            | Analyze exported file contents for potential credentials. |
| `--dry-run`                  | Preview the tree (colored) without writing. |
| `--no-clipboard`              | Do not copy to clipboard, overriding `.ccprc` (requires the `clipboard` feature). |
| `--verbose`, `-v`            | Print extra progress info. |
| `--quiet`, `-q`              | Suppress non‑essential output. |

---

## Practical Examples 💡

### 1. Full context for an AI / code review 🤖

```bash
ccp > project-for-ai.md
```

Paste the Markdown into your chat window. The AI sees the exact tree and every file’s content.

### 2. Quick visual scan (similar to ` ccp -s`) 👀

```bash
ccp --dry-run
```

Prints a colored tree without reading file contents – perfect for checking what would be included.

### 3. Create a reusable project template 📁

```bash
ccp reverse -o python-package.tree
```

Share the `.tree` file or commit it to a template repository.

### 4. Bootstrap a new project from a template 🚀

```bash
ccp create my-project --template python
```

### 5. Inline one‑off scaffolding 🧱
#### writing this requires knowing the .tree syntac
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

### 6. Exclude logs and artifacts everywhere 🗑️

```bash
ccp -e "*.log" -e "target/"
```

### 7. Snapshot everything (including build dirs) 🌐

```bash
ccp --all > full-snapshot.md
```

### 8. Scan a different folder and output only the tree 🌲

```bash
ccp ../another-project -s -o structure.md
```

---

## Built‑in Templates 📦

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

Add your own by placing `.tree` files into a `templates/` directory next to where you run `ccp`, or specify a path with `--templates-dir`.

The template loader checks:
1. `templates_dir/NAME`
2. `templates_dir/NAME.tree`
3. Built‑in templates (fallback)

So you can override a built‑in template by placing a file with the same name in your custom folder.

---

## Default Exclusions 🧹

To keep snapshots clean and focused, `ccp` skips a large set of common clutter by default.  
The full list is embedded in the source; it includes:

- Build & cache directories: `target/`, `node_modules/`, `dist/`, `build/`, `.next/`, `__pycache__/`, `.cache/`, …
- Version control: `.git/`
- CCP launcher artifacts: `ccp-copy.desktop`
- Lock files: `Cargo.lock`, `*.lock`
- IDE / editor: `.idea/`, `.vscode/`, `*.swp`
- OS files: `.DS_Store`, `Thumbs.db`
- Binary archives: `*.zip`, `*.tar.gz`, `*.pdf`, `*.mp4`

Use **`-a` / `--all`** to include everything (except patterns added with `-e`).  
You can also create a `.mktreeignore` file in your project root to add custom ignore patterns (one per line, same syntax as `.gitignore`).

---

## Integration Tips 🔗

- **Piping to clipboard**: `ccp | xclip -selection clipboard` (if not using `-c`).
- **CI / scripts**: use `-q` and `--force` to avoid interactive prompts.
- **Templating engine**: you can pre‑process `.tree` files with environment variables or `sed` before feeding them to `ccp generate`.

---
## Roadmap(TODO)
some of these are already partly done.
- [x] Implement a button(possibly as a file) that if clicked would function like `ccp -c`.
- [ ] make updating easy. when i run the project it must auto-update(I'm still not sure about this one) 
- [x] Support XML output format
- [ ] make MCP server + make a Claude/AI “Skill” package.
- [ ] Support scanning remote Git repositories without cloning manually -> I'm not fully sure if this is a great idea but I might end up making it:)
- [x] Add Git metadata (branch, commit hash, remote URL) to snapshots
- [x] Support multiple output formats (`markdown`, `xml`, `json`, `raw`) -> ccp supports markdown, xml, json, and raw
- [x] Handle files that are too large (more than 1048576 bytes)
- [ ] Better binary‑file detection and handeling (checksums)
- [ ] make the --help short and let the manual remain long.
  * [ ] Add graph traversal engine for finding paths and relationships between project components.
  * [ ] Add multi-project graph support for connecting related repositories and shared dependencies.
  * [ ] Add project metadata indexing including languages, frameworks, build systems, and configuration files.
  * [ ] Add duplicate code and similarity detection using graph relationships and code analysis.
  * [ ] Add symbol reference tracking to find where functions, classes, and types are used across the project.
  * [ ] Add unused code detection by identifying isolated symbols and unreachable components.
  * [ ] Add API and interface relationship tracking between modules and external dependencies.
  * [ ] Add test relationship tracking by connecting test files with the code they validate.
  * [ ] Add documentation relationship tracking by connecting documentation files with related source code.
  * [ ] Add build system analysis for detecting dependencies from files such as `Cargo.toml`, `package.json`, and `pyproject.toml`.
  * [ ] Add configuration relationship tracking for understanding how configuration files affect project components.
  * [ ] Add release and version history tracking through Git tags and project snapshots.
  * [ ] Add code evolution analysis to show how project components change over time.
  * [ ] Add project health analysis using graph metrics such as complexity, coupling, and dependency depth.
  * [ ] Add graph-based project summaries for generating architecture documentation automatically.
  * [ ] Add incremental indexing to update only changed project components instead of rebuilding the entire graph.
  * [ ] Add background indexing support for keeping the project graph synchronized with file changes.
  * [ ] Add graph filtering commands for exploring specific languages, modules, directories, or dependencies.
  * [ ] Add graph comparison between project versions to visualize structural changes.
  * [ ] Add import cycle detection and dependency loop analysis.





## AI Context Tooling & Product Roadmap

The goal of this roadmap is to evolve ccp from a project snapshot/scaffolding CLI into a reliable local-first toolkit that helps AI coding agents understand repositories, select relevant context, and measure whether that context is useful. Build the local engine and validate its value before investing in hosting, dashboards, or other expensive infrastructure.

### 1. Build a Task-Aware Context Engine (Context-as-a-Service Foundation)

- [ ] Define the problem and scope for task-aware context selection.
  - [ ] Document the difference between a full repository snapshot and task-specific context: a snapshot exports a broad view of the repository, while task-aware context selects the files and code sections most likely to help with one concrete task.
  - [ ] Define initial use cases such as fixing a bug, adding a feature, writing tests, reviewing a pull request, and understanding an unfamiliar module.
  - [ ] Write down the expected inputs and outputs: task description, repository root, token budget, include/exclude rules, selected files or code sections, selection explanations, and a reproducible context artifact.
  - [ ] Establish a baseline using ccp's current snapshot output and compare against existing tools before committing to a distinct product direction.
- [ ] Design a deterministic, local-first context-selection pipeline.
  - [ ] Reuse the existing file walker, ignore rules, filtering options, and output machinery wherever practical rather than creating a separate repository scanner.
  - [ ] Parse a task description into search terms and technical entities such as module names, error messages, symbols, file paths, and technologies.
  - [ ] Rank candidate files using explainable signals: filename/path match, text match, import or dependency relationships, symbol references, test relationships, recent Git changes, and file type.
  - [ ] Add dependency expansion so that selecting a source file can include relevant definitions, callers, interfaces, configuration, and tests without automatically including the whole repository.
  - [ ] Prefer a deterministic baseline before adding embeddings or model-based ranking, so selection can be debugged and evaluated without API costs.
  - [ ] Make ranking factors configurable and report why each file or code section was included.
- [ ] Add token-budget-aware context assembly.
  - [ ] Accept a target token budget and estimate token counts for candidate content before assembling the final context.
  - [ ] Select the highest-value candidates that fit the budget while avoiding the omission of essential relationships, interfaces, or tests.
  - [ ] Clearly distinguish estimated token counts from exact counts for a specific model tokenizer.
  - [ ] Support prioritization rules, maximum per-file size, file-specific exclusions, and user-provided include/exclude patterns.
  - [ ] Report what was omitted because of the budget, why it was omitted, and whether the result may be incomplete.
  - [ ] Keep current snapshot and raw-output workflows working independently of the new context-selection feature.
- [ ] Add code and project understanding incrementally.
  - [ ] Extract imports, module declarations, functions, classes, types, and other useful symbols for supported languages.
  - [ ] Start with a small number of high-value languages and make language support explicit instead of implying that every language is understood equally well.
  - [ ] Connect source files with tests, configuration files, API/interface definitions, documentation, and build manifests.
  - [ ] Use language-aware parsers where practical; fall back safely to file-level or text-level ranking when parsing is unavailable or fails.
  - [ ] Record parser failures and partial analysis in the output rather than silently treating an incomplete graph as complete.
- [ ] Add a context-generation command and artifact format.
  - [ ] Design a CLI interface, for example a future command such as ccp context with a task description and token budget; finalize the command names after checking consistency with the existing CLI.
  - [ ] Support task descriptions supplied directly, from a text file, or through standard input for scripting.
  - [ ] Produce a readable Markdown context bundle first, including the task, repository revision, selected content, selection reasons, and limitations.
  - [ ] Consider a structured JSON representation as the machine-readable source of truth, with Markdown rendered from it.
  - [ ] Make the result reproducible: record relevant options and the repository revision so users can understand which source state produced a bundle.
  - [ ] Add dry-run or preview mode to inspect the selection before exporting file contents.
- [ ] Measure whether task-aware context is useful.
  - [ ] Build a small benchmark of real repository tasks covering bug fixes, feature additions, code explanations, and test creation.
  - [ ] For each task, record a baseline context assembled manually or with existing tools and a reference set of relevant files identified through review.
  - [ ] Measure useful-file coverage, irrelevant-content volume, token count, missing dependencies, and generation time.
  - [ ] Run the same tasks with different context strategies and compare downstream agent outcomes where feasible.
  - [ ] Do not describe a ranking score as a success probability unless experiments support that interpretation.
  - [ ] Document known failure cases, including dynamically loaded modules, reflection, generated code, and implicit dependencies.
- [ ] Validate demand before building a hosted Context-as-a-Service product.
  - [ ] Demonstrate the local engine to 10–20 developers who actively use AI coding agents.
  - [ ] Ask participants to use it on real tasks instead of relying only on opinions about the idea.
  - [ ] Record whether it saves time, reduces unnecessary context, improves task completion, or helps avoid repeated agent requests for missing files.
  - [ ] Test a paid Pro or Team offer only after the workflow demonstrates repeatable value; treat any initial prices as hypotheses rather than established market rates.
  - [ ] Keep the core selection engine usable locally even if a hosted service is never built.

### 2. Integrate ccp with AI Agents Through MCP and IDE Workflows

- [ ] Design a reusable integration layer before building separate IDE extensions.
  - [ ] Keep repository scanning and context selection in the ccp engine so multiple integrations can reuse the same implementation.
  - [ ] Define a stable interface for listing repository structure, searching for relevant files, retrieving symbol information, finding related tests, and building a task-specific context bundle.
  - [ ] Keep the interface read-only at first; context tools should not edit or execute project code.
  - [ ] Return structured errors and clear limitations when a path is excluded, parsing fails, a budget is exceeded, or the repository cannot be inspected.
- [ ] Build a local Model Context Protocol (MCP) server.
  - [ ] Research the current MCP specification and client configuration requirements before implementation; avoid hard-coding behavior for one AI vendor.
  - [ ] Expose narrowly scoped tools such as project overview, relevant-file search, symbol lookup, related-test discovery, and context-bundle generation.
  - [ ] Give every tool clear input schemas, output schemas, descriptions, and examples so an agent can choose the correct operation without guesswork.
  - [ ] Return concise structured results by default and let the agent request full file content only when needed.
  - [ ] Reuse the same ranking, filtering, token budgeting, and security rules as the CLI.
  - [ ] Provide installation and configuration examples for at least one supported MCP client, then expand only after the first integration is reliable.
  - [ ] Test tool behavior with realistic multi-step agent tasks, not just by checking that the server starts successfully.
- [ ] Make MCP operation safe by default.
  - [ ] Restrict access to the explicitly selected repository root and prevent path traversal outside it.
  - [ ] Respect existing ignore and exclusion rules, including user-defined exclusions, in every tool call.
  - [ ] Do not include secrets in tool descriptions, logs, diagnostic messages, or error reports.
  - [ ] Keep all file access local by default and explain clearly if a future integration sends content to an external service.
  - [ ] Add limits for output size, file size, request duration, and repeated expensive scans.
  - [ ] Test behavior on symlinks, unusual paths, large repositories, malformed files, and permission errors.
- [ ] Package an AI skill or agent-instruction bundle.
  - [ ] Create concise instructions explaining when an agent should request a project overview, search for related files, inspect dependencies, or generate a bounded context bundle.
  - [ ] Include examples for bug fixing, feature development, tests, code review, and architecture questions.
  - [ ] Make the instructions describe the actual available tools and avoid promising capabilities that are not implemented.
  - [ ] Version the skill separately or clearly document which ccp/MCP versions it supports.
  - [ ] Test whether the instructions improve tool selection and reduce redundant requests compared with an agent using the tools without guidance.
- [ ] Add a VS Code extension only after the MCP workflow is useful.
  - [ ] Provide a minimal command to select a task and request context from the local ccp engine.
  - [ ] Show the selected files, estimated token count, excluded files, and reasons for inclusion.
  - [ ] Let the developer preview and copy or export the resulting context bundle before it is sent to an AI agent.
  - [ ] Keep extension-specific code thin and reuse the CLI or a stable local API.
  - [ ] Evaluate whether the extension materially improves discoverability and usability beyond MCP alone before maintaining a large UI.
- [ ] Evaluate additional integrations based on actual user demand.
  - [ ] Investigate JetBrains and other coding-agent integrations only after the shared interface is stable.
  - [ ] Maintain a compatibility matrix for tested clients instead of claiming universal compatibility.
  - [ ] Document installation, troubleshooting, supported features, and how to disable the integration.
- [ ] Decide how integrations support the business model.
  - [ ] Keep a useful local CLI and basic integration available for free to encourage adoption.
  - [ ] Consider paid features only for demonstrated additional value, such as shared team policies, managed context profiles, usage analytics, or enterprise administration.
  - [ ] Do not charge merely for exposing existing free CLI functions through MCP.

### 3. Build a Context Quality Evaluator

- [ ] Define context quality as a set of observable checks, not one unexplained score.
  - [ ] Measure token usage and budget compliance directly.
  - [ ] Measure coverage of known relevant files and code relationships for benchmark tasks.
  - [ ] Check whether relevant tests, interfaces, configuration, and dependency definitions are present when the task requires them.
  - [ ] Detect duplicate or redundant content and files that are likely unrelated to the task.
  - [ ] Report stale information when the working tree or Git revision differs from the revision used to create an indexed context bundle.
  - [ ] Clearly label heuristic findings and uncertainty; do not claim that a context is complete or that an agent will succeed based only on static checks.
- [ ] Implement a machine-readable evaluation report.
  - [ ] Include repository revision, task description, context-generation settings, selected files, token estimates, warnings, and the checks performed.
  - [ ] Explain each warning in plain language and identify the affected path or symbol without exposing sensitive content.
  - [ ] Provide actionable suggestions, such as including a missing test, adding a related interface, excluding generated files, or increasing the token budget.
  - [ ] Support JSON output for scripts and a readable summary for humans.
  - [ ] Use stable report fields so future CI tools and IDE integrations do not depend on terminal formatting.
- [ ] Build an evaluation benchmark and test the evaluator.
  - [ ] Assemble representative tasks and manually reviewed relevant-file sets.
  - [ ] Test precision and recall of file selection so the tool measures both irrelevant inclusions and important omissions.
  - [ ] Compare the evaluator's warnings with expert review and record false positives and false negatives.
  - [ ] Test across multiple project sizes and languages and document which checks are language-independent.
  - [ ] Keep quality metrics separate from downstream coding-agent outcomes, which are affected by the model, prompt, and task difficulty as well as context quality.
- [ ] Add optional CI checks for team workflows.
  - [ ] Provide a non-interactive mode with clear exit codes suitable for automation.
  - [ ] Allow repositories to define policies such as required context metadata, maximum bundle size, or prohibited files and content.
  - [ ] Support warning-only mode before introducing any mode that fails a build.
  - [ ] Ensure CI output does not upload or print full source files or secret values by default.
  - [ ] Document how teams can disable checks or tune policies for generated code and unusual repository layouts.
- [ ] Package the evaluator as a standalone capability and as part of context generation.
  - [ ] Allow a generated context bundle to be checked before it is pasted into or consumed by an AI agent.
  - [ ] Allow developers to evaluate a previously generated bundle and identify omissions or stale references.
  - [ ] Use benchmark results and real user feedback to decide which metrics belong in the free version and which, if any, justify a paid team plan.

### 4. Add Project Memory That Is Portable Across AI Agents

- [ ] Define a local, versioned project-memory format separate from the current source code.
  - [ ] Store architecture notes, module responsibilities, important decisions, test relationships, known constraints, and references to source locations.
  - [ ] Keep evidence links to file paths, symbols, commit hashes, or other source references wherever possible.
  - [ ] Distinguish verified facts from inferred suggestions and user-written notes.
  - [ ] Record when a memory entry was created or verified and detect when its supporting source has changed.
- [ ] Implement memory creation and retrieval workflows.
  - [ ] Generate an initial architecture summary from the project graph without presenting inferred relationships as guaranteed facts.
  - [ ] Let users add, edit, approve, invalidate, or delete memory entries.
  - [ ] Retrieve only memory relevant to the current task to avoid adding another large, noisy context source.
  - [ ] Support export and import so memory is not tied to one provider, IDE, or hosted service.
  - [ ] Provide a way to rebuild derived memory after source changes rather than treating generated notes as permanently valid.
- [ ] Connect project memory to context generation and MCP.
  - [ ] Include relevant verified memory when building context for a task.
  - [ ] Show which memory entries contributed to a context bundle and where their claims came from.
  - [ ] Warn about unsupported, conflicting, or stale memory.
  - [ ] Keep source code as the primary evidence when memory and current code disagree.
- [ ] Evaluate the usefulness of project memory before adding cloud synchronization.
  - [ ] Test whether memory reduces repeated repository exploration across separate tasks and agent sessions.
  - [ ] Gather user feedback about trust, editing, and correction workflows.
  - [ ] Consider team synchronization only if multiple users need shared memory and are willing to maintain it.

### 5. Strengthen Security and Prepare an Enterprise Offering

- [ ] Review the existing security scan and threat model.
  - [ ] Document what the current scan detects, what it does not detect, and why it is disabled by default.
  - [ ] Test common credential types, false positives, multiline secrets, unusual encodings, and large files.
  - [ ] Ensure matched secret values are never printed in warnings, logs, or reports.
  - [ ] Make clear that pattern-based scanning is a mitigation, not a guarantee that a bundle contains no secrets.
- [ ] Add security policies for context export.
  - [ ] Support configurable deny-lists and allow-lists for paths, file types, and known sensitive content.
  - [ ] Provide a strict mode that refuses to export when a configured policy is violated.
  - [ ] Add an optional redaction step with tests that verify sensitive values are removed from every output format.
  - [ ] Make policy behavior consistent across CLI, MCP, and future IDE integrations.
  - [ ] Provide a preview or report so developers understand which files were excluded without exposing their contents.
- [ ] Establish a local-first and privacy-conscious design.
  - [ ] Keep core scanning, ranking, and context creation local unless the user explicitly chooses an external service.
  - [ ] Avoid uploading repository contents, context bundles, or sensitive diagnostics without clear consent.
  - [ ] Document network access, update checks, external integrations, and any telemetry before introducing them.
  - [ ] Provide an offline path for core workflows.
- [ ] Explore enterprise features only after validating demand.
  - [ ] Support centrally managed policy files and repeatable configurations.
  - [ ] Consider private deployment, internal package distribution, audit reports, and support contracts.
  - [ ] Write a deployment and security guide describing data flows, permissions, limitations, and update procedures.
  - [ ] Validate enterprise requirements through interviews and a small paid pilot instead of building a full administration platform speculatively.

### 6. Establish an Open-Core and Sustainable Maintenance Strategy

- [ ] Decide which capabilities should remain free and open source.
  - [ ] Keep the core CLI, basic snapshot/scaffolding features, and a useful local context workflow available to individual developers.
  - [ ] Make the boundary between free functionality and proposed paid services explicit before the product grows more complex.
  - [ ] Review the implications of the current MIT license before making licensing or distribution changes; do not assume the license prevents commercial forks.
- [ ] Validate paid features before implementing billing or a hosted dashboard.
  - [ ] Interview active users and record the specific operational problem for which they would pay.
  - [ ] Test a small paid pilot or manual service before building subscription infrastructure.
  - [ ] Consider team policies, managed sharing, reports, support, and private deployment as possible paid value rather than arbitrarily limiting the local CLI.
  - [ ] Track active usage, repeat usage, user-reported benefit, and actual payments rather than relying on downloads or repository stars alone.
- [ ] Document a sustainable maintenance plan.
  - [ ] Define how bug reports, feature requests, releases, and security reports are handled.
  - [ ] Publish a clear roadmap and changelog.
  - [ ] Decide how much time can be sustained for free maintenance versus paid support and development.
  - [ ] Keep the project useful even if no hosted service or paid tier is launched.

### 7. Create High-Quality Project Templates as an Adoption and Revenue Experiment

- [ ] Audit the bundled templates for correctness and usefulness.
  - [ ] Verify that each template builds or runs with its documented toolchain.
  - [ ] Add minimal tests or validation scripts for templates where practical.
  - [ ] Ensure templates do not contain real secrets, unnecessary dependencies, or outdated configuration.
- [ ] Build a small set of task-specific professional templates.
  - [ ] Consider templates with meaningful CI, tests, linting, formatting, error handling, documentation, and release workflows rather than folder structures alone.
  - [ ] Add templates for high-value use cases such as production-minded Rust CLI tools, Python packages, and data-science projects only where the expected audience is clear.
  - [ ] Include short documentation explaining what the template generates, how to run it, and which decisions users may want to customize.
- [ ] Test whether premium templates can generate revenue.
  - [ ] Publish a useful free baseline and offer a clearly differentiated professional package.
  - [ ] Measure actual usage and purchases before investing in a template marketplace.
  - [ ] Treat templates primarily as a possible adoption channel if users do not show willingness to pay.

### 8. Evolve the Output Format Toward an Interoperable Context Specification

- [ ] Define the problem that a structured context format should solve.
  - [ ] Distinguish the existing human-readable .tree blueprint from a machine-readable context bundle that may include task details, repository revision, selection reasons, token metadata, and relationships.
  - [ ] Avoid introducing a new format unless current Markdown and .tree workflows cannot represent the required data reliably.
- [ ] Design a versioned machine-readable schema.
  - [ ] Represent repository metadata, file paths, content hashes, selected sections, relationships, exclusions, and generation settings.
  - [ ] Define compatibility and migration rules so clients can reject or gracefully handle unsupported schema versions.
  - [ ] Provide JSON export and validation before considering a wider specification.
  - [ ] Treat content hashes as identifiers for source state, not as proof that the content is safe or correct.
- [ ] Demonstrate interoperability before pursuing a standard.
  - [ ] Provide readers and writers for the CLI, MCP server, and evaluation report.
  - [ ] Publish examples and a concise schema specification.
  - [ ] Invite feedback from users of independent tools and adapt the format based on real integration needs.
  - [ ] Defer standardization efforts until multiple independent consumers have a concrete reason to use the format.

### 9. Competitor Research, User Validation, and Release Planning

- [ ] Compare ccp against existing repository-packing and AI-coding tools.
  - [ ] Evaluate relevant alternatives such as Repomix and Aider on installation, context selection, token budgeting, symbol/dependency understanding, MCP integration, security, and reproducibility.
  - [ ] Record what ccp already does well and where a genuinely differentiated workflow is missing.
  - [ ] Avoid positioning ccp as unique for a capability that comparable tools already provide.
- [ ] Maintain a small real-world benchmark corpus.
  - [ ] Use repositories and tasks that can legally be used for testing and avoid publishing confidential code or evaluation data.
  - [ ] Record the baseline method, context generated, task outcome, token usage, time, and known limitations.
  - [ ] Keep benchmark results reproducible by documenting versions, settings, and repository revisions.
- [ ] Follow a staged release plan.
  - [ ] Deliver and test the local context engine first.
  - [ ] Add MCP integration after the engine's behavior is stable.
  - [ ] Add context evaluation and benchmark reporting alongside the integration.
  - [ ] Interview users and measure outcomes before adding cloud hosting, synchronization, billing, or enterprise administration.
  - [ ] Publish clear examples and limitations with each release, and promote only capabilities that are implemented and tested.


## AI-Powered Hybrid Code Search Roadmap

This roadmap tracks the planned implementation of local-first, AI-assisted code search in `ccp`. It is the source of truth for the feature's objectives, architecture decisions, milestone scope, and acceptance criteria. Update the checkboxes and status table only after a milestone has been implemented, tested, reviewed, and accepted.

The goal is to let a developer ask a natural-language question about a repository and quickly find the most relevant implementation, with accurate file paths and line numbers. Search must remain useful without an LLM or a remote API.

### Delivery status

| Milestone | Scope | Status |
|---|---|---|
| 1 | Repository scanning and file inventory | [x] Accepted |
| 2 | Tree-sitter parsing and symbol-aware chunks | [x] Accepted |
| 3 | SQLite persistence and full-text index foundation | [x] Accepted |
| 4 | Lexical search with BM25 | [x] Accepted |
| 5 | Local semantic search with embeddings | [x] Accepted |
| 6 | Hybrid retrieval, ranking, and evaluation | [x] Accepted |
| 7 | Optional LLM provider integration | [x] Accepted |
| 8 | Hardening, documentation, and release readiness | [ ] Pending independent review |

A milestone is complete only when its acceptance criteria pass. A pushed commit by itself does not mean that a milestone is accepted. Keep the status table and milestone checkboxes synchronized after review.

### Product requirements

- **Local-first:** repository scanning, indexing, lexical retrieval, semantic retrieval, and hybrid ranking run locally.
- **Useful without an LLM:** no LLM account, API key, or remote model is required for indexing or searching.
- **Hybrid by default:** the normal search mode combines lexical and semantic results. Users can select either retrieval method independently for diagnosis and comparison.
- **Code-aware:** prefer syntax-aware chunks such as functions, methods, classes, structs, enums, and other declarations over arbitrary fixed-size text windows.
- **Traceable results:** every result identifies its repository-relative path, symbol when available, and exact source line range. Search results must never invent source locations.
- **Incremental:** unchanged files should not be reparsed or re-embedded unnecessarily. Modified and deleted files must be reflected in the index.
- **Privacy-conscious:** source code stays on the machine unless the user explicitly configures and invokes a remote provider. Remote LLM features must be opt-in and clearly disclosed.
- **Composable:** the search engine should be reusable from the CLI and future integrations; core search logic must not depend on terminal presentation.
- **Additive:** existing snapshot, reverse, generate/create, launcher, configuration, and update functionality must continue to work.

### Architecture decisions

These decisions are the initial implementation direction. Revisit them only when implementation evidence or benchmarks justify a change, and document the reason in the relevant milestone.

1. **Keep the current single-package Cargo project initially.** Implement search as a module under `src/search/` and expose a reusable library API. Do not convert the repository into a Cargo workspace or split out a new crate just to begin this feature. Consider a separate crate only if a real reuse or maintenance boundary emerges.
2. **Reuse existing repository traversal.** The project already depends on `ignore`; reuse its ignore-aware traversal and existing filtering behavior where practical instead of creating a competing scanner.
3. **Use Tree-sitter for syntax-aware extraction.** Begin with Rust, Python, and TypeScript/JavaScript. Treat parsing as syntax extraction, not full type resolution or guaranteed semantic understanding.
4. **Use SQLite for persistent metadata and lexical search.** Use `rusqlite` and SQLite FTS5 for the first persistent index. Verify at build and test time that the selected SQLite build actually has FTS5 enabled.
5. **Use FastEmbed for local embeddings.** Keep embedding generation behind a provider abstraction. Record the embedding model and dimensions in the index; changing models requires regenerating vectors.
6. **Start vector retrieval with a simple exact similarity search.** Store vectors locally, for example as binary blobs in SQLite, and use cosine similarity. Do not add a separate vector database or HNSW dependency until repository-size benchmarks show that exact search is insufficient.
7. **Use Reciprocal Rank Fusion (RRF) for hybrid retrieval.** Fuse ranked lexical and semantic result lists rather than directly adding incomparable BM25 and cosine scores.
8. **Keep LLM and embedding providers separate.** Embeddings power semantic retrieval; an optional LLM may explain retrieved results or rerank a bounded candidate set. Neither should be required for the other.
9. **Preserve the current synchronous CLI initially.** Do not add an async runtime solely for this feature. Reassess if measured needs justify asynchronous provider or indexing work.
10. **Store indexes outside project directories by default.** Use a platform-appropriate user cache location, with a documented override. Do not create untracked index files inside repositories by default.

### Intended CLI

The following is the target interface, not a claim that these commands already exist. Keep names and behavior consistent across milestones; document any deliberate change here before implementation.

```bash
# Create an index, or incrementally update an existing one
ccp index
ccp index --status
ccp index --rebuild

# Search using hybrid retrieval by default
ccp search "Where are incoming HTTP requests handled?"
ccp search "Where is authentication enforced?" --limit 10
ccp search "database connection pooling" --path src/database/

# Select one retrieval channel for comparison or troubleshooting
ccp search "JWT validation" --lexical-only
ccp search "JWT validation" --semantic-only

# Inspect exact source context and optionally ask an LLM to explain results
ccp show src/auth/middleware.rs --lines 40:85
ccp explain "Explain the authentication flow"
```

The normal `ccp search` command must not call an LLM. `ccp explain` is an explicit, optional model-assisted operation built on top of the same retrieval engine. `ccp show` must read the current source file rather than treating an old indexed copy as authoritative.

## Milestone 1 — Repository scanning and file inventory

**Goal:** Build a reliable, reusable inventory of files eligible for code indexing, using the repository's existing ignore and filtering behavior.

**Implementation tasks**

- [x] Inspect and reuse the current `ignore`-based traversal and relevant snapshot/filtering code. Avoid duplicating ignore semantics.
- [x] Define a search-specific file record containing at least the repository-relative path, file size, content hash, and enough metadata to identify the file type.
- [x] Respect `.gitignore`, `.ignore`, the project's existing default exclusions, and user-specified exclusions. Define and document how hidden files and explicit include/exclude options behave.
- [x] Exclude binary files, unsupported file types, and files over a configurable size limit from code parsing. Do not read an entire large repository into memory.
- [x] Avoid following symbolic links by default and prevent paths from escaping the selected repository root.
- [x] Detect additions, modifications, and deletions so later milestones can update the index incrementally.
- [x] Keep scanner output independent of CLI formatting so it can be reused by tests and the library API.

**Acceptance criteria**

- [x] Tests demonstrate correct handling of nested directories, `.gitignore`, `.ignore`, default exclusions, custom exclusions, hidden files, binary files, oversized files, and unreadable paths.
- [x] Tests demonstrate stable repository-relative paths and content hashes.
- [x] Tests demonstrate that added, changed, and deleted files can be identified between scans.
- [x] Symlinks do not cause traversal outside the selected root or unexpected recursive loops.
- [x] Existing snapshot and scaffold commands continue to pass their tests.
- [x] The scanner handles large file inventories without retaining all file contents in memory.

**Deliverable:** a tested scanner/file-inventory API that later indexing stages can consume.

## Milestone 2 — Tree-sitter parsing and symbol-aware chunks

**Goal:** Turn source files into meaningful, traceable code units instead of arbitrary text fragments.

**Implementation tasks**

- [x] Add Tree-sitter and compatible grammar dependencies for Rust, Python, and TypeScript/JavaScript. Verify runtime/grammar compatibility before choosing versions.
- [x] Parse supported files and extract useful declarations such as functions, methods, classes, structs, enums, traits, interfaces, and module-level declarations where the grammar supports them.
- [x] Associate documentation comments and relevant declaration context with the appropriate code chunk where practical.
- [x] Preserve exact source line ranges and, where useful, byte ranges. Preserve file paths and symbol names.
- [x] Define a stable `CodeChunk` representation with an identifier, path, optional symbol name and kind, source range, source text, and content hash.
- [x] Handle nested declarations without accidentally indexing the same source range multiple times unless the overlap is intentional and documented.
- [x] Define a fallback strategy for unsupported languages and parser errors. Do not silently discard useful source code or pretend a failed parse succeeded.
- [x] Split exceptionally large declarations using bounded, deterministic sub-chunks while retaining their parent symbol and source locations. Do not make arbitrary fixed-size windows the primary chunking strategy.
- [x] Document that Tree-sitter extracts syntax and does not by itself resolve types, imports, dynamic calls, or complete cross-file semantics.

**Acceptance criteria**

- [x] Fixture-based tests cover representative Rust, Python, and TypeScript/JavaScript source files.
- [x] Tests verify symbol names, kinds, parent/context metadata where available, and exact line ranges.
- [x] Malformed or partially edited source files produce controlled parser errors or useful partial results without crashing the indexer.
- [x] Large declarations are split deterministically and retain source traceability.
- [x] Unsupported languages have an explicit, tested fallback behavior.
- [x] Existing ccp functionality continues to pass its tests.

**Deliverable:** a deterministic parser/chunker that returns source-linked code chunks.

## Milestone 3 — SQLite persistence and full-text index foundation

**Goal:** Persist repository metadata and parsed chunks so indexing does not need to be repeated for every search.

**Implementation tasks**

- [x] Add SQLite access through `rusqlite` and create an explicit, versioned schema with migrations or a controlled rebuild path.
- [x] Store repository identity and root metadata, indexed files, code chunks, hashes, source ranges, and index metadata.
- [x] Create an FTS5 virtual table for searchable chunk content and useful metadata. Verify that FTS5 is available in the SQLite library used by supported builds.
- [x] Store indexes in a platform-appropriate user cache directory by default and provide a documented configuration override.
- [x] Use transactions for related file/chunk updates so a failed update cannot leave a partially updated index.
- [x] Upsert changed files, remove stale chunks for modified/deleted files, and skip unchanged content based on hashes.
- [x] Store schema version, parser/chunker version, and other metadata needed to determine whether an index must be rebuilt.
- [x] Define behavior for corrupt, missing, locked, or incompatible index databases and provide actionable errors.
- [x] Keep database operations behind an index API; do not make CLI code issue ad hoc SQL.

**Acceptance criteria**

- [x] Tests cover creating, opening, closing, and reopening an index.
- [x] Tests verify that unchanged files are not unnecessarily reprocessed and that modifications/deletions remove stale records.
- [x] Tests verify transaction rollback and recovery behavior after an injected indexing failure.
- [x] FTS5 availability is tested rather than assumed.
- [x] Schema incompatibility is detected and handled explicitly.
- [x] Index data is not written into the project directory by default.
- [x] Existing ccp commands continue to pass their tests.

**Deliverable:** a persistent, versioned SQLite index with an FTS5 foundation.

## Milestone 4 — Lexical search with BM25

**Goal:** Deliver a useful first version of `ccp search` using conventional full-text retrieval.

**Implementation tasks**

- [x] Implement lexical retrieval over indexed code chunks using SQLite FTS5 ranking/BM25.
- [x] Process query input safely and handle punctuation, identifiers, quoted phrases, and common code-search terms without constructing unsafe SQL.
- [x] Support result limits and repository-relative path filters.
- [x] Return a structured search result containing path, symbol metadata, source line range, snippet, and lexical rank/score.
- [x] Deduplicate overlapping or repeated results where appropriate without hiding distinct useful symbols.
- [x] Add the initial `ccp search <QUERY>` CLI command and readable terminal output.
- [x] Make ranking and result ordering deterministic when scores tie.
- [x] Keep retrieval logic in the library layer, independent of terminal formatting.

**Acceptance criteria**

- [x] Tests cover exact identifiers, partial terms, phrases, common words, punctuation, and queries with no matches.
- [x] Tests verify path filters, result limits, stable ordering, and accurate file/line references.
- [x] Search results include enough context to identify why a candidate matched.
- [x] The command works without embeddings, network access, an LLM, or an API key.
- [x] A small set of manually reviewed code-search queries has expected relevant results.
- [x] Existing ccp commands continue to pass their tests.

**Deliverable:** a working keyword-based `ccp search` implementation.

## Milestone 5 — Local semantic search with embeddings

**Goal:** Find relevant code by meaning even when the query and implementation use different words.

**Implementation tasks**

- [x] Define an embedding-provider abstraction that supports batching and reports model identity and vector dimensions.
- [x] Integrate FastEmbed as the first local embedding backend.
- [x] Select and document an initial embedding model suitable for code and natural-language queries; record its exact identity and revision when available.
- [x] Embed code chunks with useful surrounding metadata, such as file path, symbol name, and parent declaration, without allowing metadata to overwhelm the source content.
- [x] Store vectors locally and associate each vector with its chunk, model identity, and dimensions.
- [x] Implement cosine-similarity retrieval with input validation and deterministic handling of invalid or zero-length vectors.
- [x] Generate embeddings only for new or changed chunks. Reuse existing vectors for unchanged chunks when the model and chunking inputs match.
- [x] Detect model/dimension changes and require a controlled re-embedding or index rebuild rather than mixing incompatible vectors.
- [x] Explain first-run model download behavior and provide a way to use an already available model in offline workflows.
- [x] Start with exact vector comparison. Defer HNSW or a separate vector database until benchmarks demonstrate a need.

**Acceptance criteria**

- [x] Tests cover vector serialization/deserialization, dimension validation, cosine similarity, and nearest-result ordering.
- [x] Tests verify that changing a file only regenerates embeddings for its changed chunks.
- [x] Tests verify that incompatible embedding model metadata is detected.
- [x] A documented set of natural-language queries retrieves relevant code even when exact query terms are absent from the source.
- [x] Semantic indexing and querying work locally; no source code is sent to a remote service.
- [x] The lexical search path remains functional if the embedding model is unavailable or semantic indexing has not been run.

**Deliverable:** local semantic retrieval over indexed code chunks.

## Milestone 6 — Hybrid retrieval, ranking, and evaluation

**Goal:** Make hybrid retrieval the default search behavior and measure whether it improves result quality.

**Implementation tasks**

- [x] Run lexical and semantic retrieval for a normal search query and retain their ranked result lists.
- [x] Implement Reciprocal Rank Fusion (RRF) to combine result rankings without directly adding incomparable BM25 and cosine-similarity scores.
- [x] Use a documented default RRF smoothing constant (initially 60) and make tuning possible without requiring users to understand ranking internals.
- [x] Deduplicate by chunk identity while retaining both ranks. RRF uses no extra ranking signals.
- [x] Add `--lexical-only` and `--semantic-only` search modes for comparison and troubleshooting.
- [x] Keep optional model-based reranking out of the default retrieval path; it belongs to the later LLM milestone.
- [x] Build a small, version-controlled evaluation dataset of repository questions and manually reviewed relevant code chunks/files.
- [x] Compare lexical-only, semantic-only, and hybrid retrieval using Recall@5, Precision@5, and Mean Reciprocal Rank (MRR).
- [x] Record representative indexing time, query latency, and memory use. Treat benchmarks as measurements, not marketing claims.

**Acceptance criteria**

- [x] Unit tests verify RRF scores, rank ordering, duplicate handling, and behavior when a candidate appears in only one retrieval list.
- [x] Integration tests cover the default hybrid mode and both single-channel modes.
- [x] Evaluation results are reproducible and include dataset version, index/model settings, and relevant code references.
- [x] Hybrid results are compared against lexical and semantic baselines; any regression or trade-off is documented.
- [x] Search output identifies the matched file, symbol when available, and exact source lines.
- [x] The default hybrid search remains fully functional without an LLM or network access after local models are available.

**Deliverable:** hybrid search with measured retrieval quality and documented ranking behavior.

See [the evaluation report](examples/hybrid-eval.md) for the frozen corpus,
relevance judgments, and measurements.

## Milestone 7 — Optional LLM provider integration

**Goal:** Add explanations and optional reranking without making an LLM part of indexing or ordinary search.

**Implementation tasks**

- [x] Define an LLM-provider interface independent of the embedding-provider interface.
- [x] Support an Ollama local provider and an OpenAI-compatible remote API provider. Keep provider-specific behavior behind adapters.
- [x] Reuse the existing HTTP dependency where appropriate; do not add an async runtime solely for this milestone.
- [x] Implement `ccp explain <QUERY>` by retrieving a bounded set of code chunks through the same hybrid search engine and asking the selected model to explain the evidence.
- [x] Require explanations to reference the supplied file paths and line ranges. Make clear when the retrieved context is incomplete or insufficient to answer confidently.
- [ ] Optionally support LLM reranking of a limited candidate set, disabled by default and measured against the non-LLM baseline.
- [x] Add configuration for provider, model, endpoint, credentials, timeouts, and context limits. Never commit credentials or print them in diagnostics.
- [x] Make remote execution explicit and opt-in. Do not transmit repository source code to a remote endpoint during indexing or normal `ccp search`.
- [x] Bound the amount of source sent to a model and explain what will be transmitted before the first remote operation.
- [x] Handle unavailable providers, invalid credentials, rate limits, timeouts, malformed responses, and cancellation without breaking ordinary local search.

**Acceptance criteria**

- [x] Tests use mocked provider responses and do not require live credentials.
- [x] Tests verify that `ccp index` and ordinary `ccp search` do not invoke an LLM.
- [x] Tests verify that local retrieval works when no provider is configured or a provider is unavailable.
- [x] Remote source transmission requires explicit configuration and an explicit model-assisted command.
- [x] Explanations cite retrieved source locations and do not present unsupported claims as verified code behavior.
- [x] Provider errors are actionable and do not expose credentials or full source content in logs.

**Deliverable:** optional model-assisted explanation and, if justified, opt-in reranking.

## Milestone 8 — Hardening, documentation, and release readiness

**Goal:** Make code search dependable to install, maintain, use, and troubleshoot alongside the existing ccp commands.

**Implementation tasks**

- [x] Review CLI consistency, command help, exit codes, quiet/verbose behavior, and configuration precedence.
- [x] Add machine-readable JSON output for search results if the library and CLI interfaces are stable enough to support it.
- [x] Generate/update relevant man pages and document every implemented search/index option.
- [x] Document supported languages, parser limitations, indexing storage, model downloads, offline behavior, privacy, and recovery/rebuild procedures.
- [x] Add integration tests for new repositories, empty repositories, large repositories, ignored files, malformed files, interrupted indexing, and stale indexes.
- [x] Test performance and memory use on representative small, medium, and large repositories. Set documented limits only after measurement.
- [x] Check concurrency and database locking behavior when multiple ccp processes access the same index.
- [x] Verify that existing snapshot, reverse, generate/create, launcher, configuration, update, and man-page workflows remain intact.
- [x] Review dependency footprint, platform support, package installation, and model download size.
- [x] Add troubleshooting guidance for missing grammars, unavailable FTS5, unavailable embedding models, incompatible indexes, and provider failures.
- [x] Publish a release note that distinguishes implemented capabilities from future ideas.

**Acceptance criteria**

- [ ] The complete test suite passes on supported development platforms.
- [ ] Existing ccp workflows have regression coverage and remain compatible.
- [ ] A clean installation can index and search a sample repository using the documented commands.
- [ ] Offline lexical and hybrid search behavior is documented accurately, including any first-run local-model download requirement.
- [ ] Privacy and network behavior are documented and match actual implementation.
- [ ] CLI help, README, configuration examples, and man pages agree with the implemented interface.
- [ ] Performance measurements and known limitations are published without unsupported claims.

**Deliverable:** release-ready local-first hybrid code search integrated into ccp.

### Out of scope for the initial eight milestones

These ideas may be considered later, but must not delay the first reliable search release:

- [ ] Cross-file type resolution, complete call graphs, and whole-program semantic analysis.
- [ ] Agentic repository exploration that autonomously performs repeated searches and reads.
- [ ] MCP server, IDE extensions, editor integrations, or hosted services.
- [ ] HNSW or a dedicated vector database before exact-search benchmarks justify it.
- [ ] Automatic code modification, patch generation, or command execution.
- [ ] Cloud indexing, telemetry, repository uploads, or account-based features.

### Milestone execution and review protocol

Implementation is deliberately divided into small, reviewable pushes:

1. Work on one milestone at a time. Do not begin the next milestone in the same implementation task.
2. Before implementation, prepare an agent prompt that names the current milestone, links it to this roadmap, lists the relevant acceptance criteria, and requires tests and a concise implementation report.
3. The coding agent must inspect the current repository before editing, preserve existing behavior, and avoid implementing unchecked future milestones.
4. After implementation, review the actual diff, run the relevant tests and checks, and compare the result against every acceptance criterion. Do not accept claims of completion without evidence.
5. Fix or document failures before proceeding. Push the milestone commit only after the implementation has been reviewed.
6. Mark a milestone accepted here only after its acceptance criteria pass. Then prepare the prompt for the next milestone using the current repository state and this roadmap.
7. If a design change becomes necessary, update this roadmap with the rationale before allowing the implementation to drift.

The milestone status table above is authoritative. Unchecked items are not implemented or have not yet been verified and accepted.

## Code chunking library

Use `search::chunker::chunk_inventory_file` with a reusable
`search::parser::SourceParser`, an inventory from `scan_repository`, and the
same scan options. The file is read once and checked against its recorded size
and SHA-256 hash before parsing. Rescan if the file changed. For source already
in memory, use `SourceParser::parse` followed by `chunk_parsed`.

File extensions select the Rust, Python, TypeScript, TSX, or JavaScript
grammar. The official JavaScript grammar also handles JSX. Tree-sitter
extracts syntax; it does not resolve types, imports, dynamic calls, or
cross-file relationships. The result distinguishes clean parses, recovered
parses with positioned diagnostics, and unsupported languages. Fatal parser
or file access failures return errors. Unsupported files and files with no
recognized declarations produce labeled file chunks; recovered files also
keep nonblank text outside recognized declarations. Empty files yield no chunks.

Chunks hold exact UTF-8 slices. Byte offsets are zero-based and half-open;
line numbers are one-based and inclusive, counting LF line endings. Adjacent
Rust doc comments and JSDoc are included when they start on their own line and
there is no intervening blank line or ordinary comment. Python groups
decorators with their declarations and records a first-statement docstring.
Documentation spans point into the same original source.

Parent and child chunks can overlap so callers can retrieve either the
container or the individual symbol. Equal byte ranges keep the innermost
declaration. Splitting caps each chunk at 4096 bytes by default and prefers
statement or member boundaries, followed by other syntax boundaries and line
breaks. Very long tokens may split at a UTF-8 character boundary. Each piece
retains the same symbol and parent information. Chunk IDs hash the native
relative path, byte range, and SHA-256 content digest under a version tag;
moving a declaration changes its ID, and path identity is platform-specific.

## Local code index

```bash
ccp index
ccp index /path/to/project
ccp index --status
ccp index --rebuild
ccp index --index-dir /path/to/indexes
```

The default index is `ccp/indexes/<repository-id>/index.db` under the platform's
user cache directory (on Linux, `$XDG_CACHE_HOME` or `~/.cache`). The default
location must be outside the repository. Override the parent of the
per-repository directories with `--index-dir` or `index_dir` in `.ccprc`.
For `index`, local configuration comes from the selected repository. Explicit
CLI flags override global configuration, which overrides local configuration.
Relative CLI paths are resolved from the working directory; relative config
paths are resolved next to their config file. Use the same override for
updates, status, and rebuilds.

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
next index or embedding update. Lexical search can still read version 1 directly.
For a corrupt or incompatible database, keep the original and use a fresh
`--index-dir`. The index API is available in `search::index`.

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

## Hybrid and keyword search

With the [local model files provisioned](#local-semantic-retrieval), point
`ccp` at the installed ONNX Runtime library:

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
remains usable. Hybrid and semantic search report missing, stale or
incompatible embeddings and tell you how to refresh them. Search reads the
saved index; it does not detect changes in the working tree until you reindex.

Hybrid search ranks up to 100 candidates from each channel within the same
index snapshot. Reciprocal Rank Fusion adds `1 / (60 + rank)` for each
channel where a chunk appears, using one-based ranks. It does not add the
BM25 and cosine scores. Matching chunk IDs produce one hit with both ranks.
Ties sort by native path, starting line, ending line, then chunk ID.
`--rrf-k` adjusts smoothing: smaller values emphasize top ranks, while larger
values flatten rank differences. The library's `IndexLocation::search_hybrid`
returns the fused score and rank, both channel ranks, symbol, path, exact indexed
line range and source text. The CLI shows a preview and uses `-` when a
channel did not retrieve the chunk.

For keyword search without model assets or ONNX Runtime:

```bash
ccp index
ccp search "authentication middleware" --lexical-only
ccp search '"request validation"' --lexical-only --path src/ --limit 5
ccp search handleReq --lexical-only --root /path/to/project
```

Search reads the existing index without scanning the repository or contacting
any service. Use the same `--root` and `--index-dir` settings as the index
(the root is positional for `ccp index`). Run `ccp index` again to pick up
source changes. Paths in results and in `--path` are relative to the root.

In the lexical channel, unquoted words must all match in a chunk and can
match token prefixes. Code punctuation such as underscores, dots, and
parentheses separates terms. Put
double quotes around words to require a contiguous phrase. Raw FTS operators
are treated as ordinary input. An unclosed quote returns an error; a query
without words has no lexical matches.

Keyword results show the indexed line range, symbol, and a snippet with matched
text in brackets. BM25 gives extra weight to symbol names; equal scores sort
by native path and source position. Repeated or overlapping matches for the
same symbol are coalesced; distinct symbols can appear at overlapping ranges.
The default result limit is 10, and the maximum is 100. Library callers can
use `search::index::IndexLocation::search_lexical`.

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

JSON schema version 1 has `schema_version`, `mode` (`lexical`, `semantic`,
or `hybrid`), and a `results` array in rank order. Each hit has `path`
(a repository-relative display path, potentially lossy for non-UTF-8
filenames), `start_line` and `end_line` (one-based inclusive), `symbol_kind`,
`symbol` (qualified where available), `rank`, `score`, `lexical_rank`, and
`semantic_rank`. Ranks are one-based. Absent symbols and channel ranks are
`null`. Score is negated BM25, cosine similarity, or RRF for the chosen mode;
compare scores only within that mode. Zero hits produce an empty array with
exit code 0. Errors go to stderr and return nonzero; Clap argument errors
return 2, and runtime errors return 1.

## Local semantic retrieval

The library's `IndexLocation::synchronize_embeddings` embeds the chunks saved
by `ccp index`. `IndexLocation::search_semantic` compares them by exact cosine
similarity. Vectors are stored in SQLite as little-endian 32-bit floats, with
model ID, revision, dimensions, and input format version. Short symbol,
parent, and path context is prepended within a quarter of the source character
count, capped at 128 characters. Removed chunks lose their vectors in the same
transaction. Stable chunk IDs retain their vectors unless their input context
changes; moving code to different byte offsets can change its ID.

After a lexical update, synchronize embeddings again before semantic search.
To replace the model or recompute all vectors, pass `EmbeddingUpdate::Reembed`
(or `--reembed` to the example). This replaces only vectors and model metadata
and rolls back on failure.

The `semantic-fastembed` feature is enabled by default so that the standard
binary can run hybrid search. It adds build dependencies, but loads ONNX
Runtime dynamically only when embedding is needed. To build without those
dependencies and keep clipboard support, use
`cargo build --no-default-features --features clipboard`; use
`ccp search --lexical-only` with that build.

The backend uses quantized Jina Embeddings v2
Base Code (`jinaai/jina-embeddings-v2-base-code`, revision
`516f4baf13dec4ddddda8631e019b5737c8bc250`), with mean pooling, 768 dimensions,
and a 512-token input limit. Install a trusted ONNX Runtime CPU library
compatible with API 24 or newer and pass its path with `--runtime`. Building
and running the tests does not download a model or require the runtime.

Provision the model once using these commands, or copy the same files from
another machine. The CLI and example use the platform cache by default. On Linux:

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
`--model-dir` to reuse a cache on another machine or in another directory.
Once build dependencies and model files are available, run the example offline:

```bash
cargo run --offline --features semantic-fastembed --example semantic_search -- \
  --root examples/semantic-fixture --model-dir "$model_dir" \
  --runtime /path/to/libonnxruntime.so --index-dir "$(mktemp -d)" \
  'Progressively wait longer after each failed request' \
  'Hide credentials before writing diagnostic output' \
  'Discard outdated entries from memory'
```

On Linux with ONNX Runtime 1.29.0, the five-function fixture returned these
top results even though the matching functions do not use the query's terms:

| Query | Top symbol | Cosine |
|---|---|---:|
| Progressively wait longer after each failed request | `backoff` | 0.4193 |
| Hide credentials before writing diagnostic output | `redact` | 0.3900 |
| Discard outdated entries from memory | `evict_expired` | 0.5277 |

The cached rerun generated zero vectors and reused all five. This fixture is
a reproducible relevance check; it does not measure quality across repositories.

## Explain indexed code with an LLM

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

Set `provider`, `model`, `endpoint`, `api_key_env`, `timeout_secs`, `limit`,
and `context_tokens` in the optional `[llm]` section of `.ccprc`. CLI options
override the global file, which overrides the repository file. Keep remote
settings in a trusted configuration and put only the **name** of a credential
environment variable in the config (`OPENAI_API_KEY` by default). The Ollama
endpoint defaults to `http://127.0.0.1:11434` and must be a literal loopback
address. Use a trusted daemon with its cloud features disabled.

Remote explanations require an explicitly configured remote provider, an
HTTPS endpoint, and `--allow-remote` on each invocation. Before sending the
question and the selected indexed chunks, the CLI prints the destination,
file ranges, and estimated prompt size to stderr. Redirects and environment
proxies are disabled. Use `--path` to narrow what can be shared. The default
limit is six chunks (maximum 20), the default context budget is 4,096 estimated
tokens (maximum 16,384), and the default timeout is 60 seconds per request.
The budget includes the question and instructions; chunks that do not fit
are skipped. Ctrl-C stops the local command; a request already received by a
server may continue there.

The model is asked to treat repository text as data and report when evidence
is insufficient. Each displayed citation comes from a chunk actually sent to
the model. Citation validation does not prove that model prose is correct;
check the cited code before relying on an explanation.

| `ccp explain QUERY` option | Behavior |
| --- | --- |
| `--root DIR`, `--index-dir DIR` | Repository root (defaults to current directory) and index parent. |
| `--path PATH` | Restrict retrieved evidence to a repository-relative file or directory. |
| `--model-dir DIR`, `--runtime FILE` | Local embedding model directory and ONNX Runtime library; separate from the LLM. |
| `--provider PROVIDER` | Select `ollama` or `openai-compatible`; no default provider. |
| `--llm-model MODEL`, `--endpoint URL` | Provider model and base URL; include a path like `/v1` if required by the remote API. |
| `--api-key-env NAME` | Remote credential environment variable name, default `OPENAI_API_KEY`. |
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
| Explanation provider missing or unavailable | Check `--provider`, model, endpoint, and credential variable name. For Ollama, verify the local daemon and installed model. For remote providers, check HTTPS, per-call consent, and chat-completions JSON support. Retry a rate limit later; increase `--timeout-secs` if appropriate. Use ordinary search while the provider is unavailable. |

No model download occurs during indexing, searching, or explaining. With the
files available, lexical and hybrid searches run offline. Benchmarks and
reproduction commands are in [the release performance report](examples/search-benchmark.md).

## License 📜

GPLv3 (GPL-3.0-or-later) – see [LICENSE](LICENSE).  
Copyright (c) 2026 Arad Pilevar Javid.

---

## Contributing 🤝

Feedback, issues, and pull requests are welcome. See
[CONTRIBUTING.md](CONTRIBUTING.md) for development checks and pull request
guidance. To add a built-in template, place a `.tree` file in the `templates/`
directory; the build script picks it up automatically.

Please report security vulnerabilities privately according to
[SECURITY.md](SECURITY.md), not through a public issue.

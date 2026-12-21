# Contributing to ccp

Thanks for helping improve `ccp`. Please keep changes focused, explain the
user-facing impact, and update documentation when behavior changes.

## Development checks

The project requires a current stable Rust toolchain. From the repository root,
run:

```bash
cargo test --all-targets --all-features
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
```

Run `cargo fmt --all` to format code before committing. If you change a
dependency or build-related file, include the resulting `Cargo.lock` changes.

To verify the documented lexical-only clean install workflow, run
`bash scripts/smoke-clean-install.sh`. It installs into a temporary prefix,
uses an isolated HOME and cache directory, checks indexing and JSON search,
and removes the temporary files on exit or failure.

## Continuous integration

CI runs on pushes and pull requests targeting `master`, except changes limited
to the top-level documentation files listed in
[ci.yml](.github/workflows/ci.yml) and Markdown under `roadmaps/`. Changes to
source, workflows, scripts, templates, configuration and test fixtures still
trigger CI, even when accompanied by documentation edits.

Linux checks formatting, all-feature and lexical-only tests, pseudo-terminal
setup, Clippy and clean lexical installation. macOS and Windows run the
lexical-only suite; this is not a claim that semantic inference or interactive
setup has been validated on those platforms. Dependency/build caches are scoped
by OS and configuration and saved only by trusted runs on master. New runs
supersede older in-flight runs for the same event/ref. Use **Actions → CI →
Run workflow** to request checks manually, including after documentation-only
changes.

If branch protection later requires CI status checks for merging, replace
workflow-level filters with an always-reporting gate and conditional test
jobs; otherwise skipped workflows can block documentation-only pull requests.

## Submitting changes

1. Create a focused branch from `master`.
2. Make the smallest change that addresses the issue.
3. Add or update tests and documentation as appropriate.
4. Run the checks above.
5. Open a pull request describing the problem, the solution, and validation
   results.

Please do not include credentials, generated build artifacts, or unrelated
formatting changes.

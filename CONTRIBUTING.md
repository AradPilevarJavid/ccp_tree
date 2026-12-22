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

## Package releases

`Cargo.toml` is the version source for the Rust crate, Maturin wheels and
Debian packages. Commit the version and matching lockfile, then push a
`vX.Y.Z` tag. [release.yml](.github/workflows/release.yml) validates the tag,
reuses the CI checks, and builds the five native wheels with Cargo defaults.
Both Linux Debian packages reuse the tested manylinux wheel binaries. The
release jobs run isolated pipx and uv tool installation/removal tests and
Ubuntu 22.04 and Debian 12 container tests for each Debian architecture before publishing.

For tags created before the packaging workflow existed, open **Actions →
Release packages → Run workflow** on `master` and enter the existing tag.
The workflow extracts the source from the tag's exact commit and supplies packaging metadata
when it is absent from that tag. It preserves the existing tag and release.
For a GitHub-only release, clear the PyPI publishing checkbox. The historical
`v2.0.0` tag predates Windows support and fails Windows-specific cache-location
tests. Clear **Include Windows** when backfilling that tag. Standard tag
pushes always build and validate all five platforms.

The PyPI project `ccp-tree` uses [GitHub Actions Trusted Publishing](https://docs.pypi.org/trusted-publishers/). For the
first release, register a pending publisher in the PyPI account with owner
`AradPilevarJavid`, repository `ccp_tree`, workflow `release.yml`, and
environment `pypi` (project name `ccp-tree`). Subsequent uploads use OIDC
short-lived credentials. The GitHub Release job uses the scoped workflow token.
Neither package build requires publication credentials.

Existing crates.io, AUR and Nix packaging continue to use their current
release procedures.

### APT repository evaluation

GitHub Release assets can be installed with APT directly. For automatic
updates, a signed Debian repository is the preferred extension. It can host
the same amd64 and arm64 packages and publish `Packages` indexes and signed
`InRelease` metadata over HTTPS (for example, on GitHub Pages). Clients should
use a repository-specific public key with APT's `Signed-By` setting.
Maintainers need to provision and rotate a dedicated offline-backed signing
key, authorize its CI use, configure hosting, and verify upgrades on supported
Debian and Ubuntu releases.

An [Ubuntu PPA](https://documentation.ubuntu.com/launchpad/user/reference/packaging/ppas/) provides managed signed metadata but Launchpad builds from
uploaded source packages. CCP's Cargo dependencies would need vendoring and
an offline Debian source build for each supported Ubuntu series. This is
additional packaging work and a PPA would primarily serve Ubuntu users.
A signed APT repository can reuse the release artifacts for both Debian and
Ubuntu. Until its signing and hosting configuration is established, direct
GitHub Release installation is the supported APT distribution method.

## Submitting changes

1. Create a focused branch from `master`.
2. Make the smallest change that addresses the issue.
3. Add or update tests and documentation as appropriate.
4. Run the checks above.
5. Open a pull request describing the problem, the solution, and validation
   results.

Please do not include credentials, generated build artifacts, or unrelated
formatting changes.

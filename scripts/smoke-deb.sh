#!/usr/bin/env bash
# Run in a disposable Debian/Ubuntu container as root.
set -euxo pipefail

package="$1"
version="$2"
apt-get update
# Minimal container images often exclude manual pages in dpkg configuration.
# Enable their extraction so the test covers the complete package.
apt-get -o 'Dpkg::Options::=--path-include=/usr/share/man/man1/*' \
    install -y --no-install-recommends "$package"
work="$(mktemp -d)"
export HOME="$work/home" XDG_CACHE_HOME="$work/cache"
mkdir -p "$HOME" "$XDG_CACHE_HOME" "$work/sample"
printf 'pub fn verify_authentication() {}\n' > "$work/sample/auth.rs"
cd "$work"
test "$(ccp --version)" = "ccp $version"
ccp --help > /dev/null
ccp "$work/sample" --structure | grep -F auth.rs
ccp index "$work/sample"
ccp search authentication --root "$work/sample" --lexical-only --json | grep -F verify_authentication
test -f /usr/share/man/man1/ccp.1.gz
test ! -e "$XDG_CACHE_HOME/ccp/models"
apt-get remove -y ccp-tree
# Bash caches executable paths until its command hash is reset.
hash -r
test ! -e /usr/bin/ccp
if command -v ccp; then
    echo "CCP executable remains after removal" >&2
    exit 1
fi
test ! -e /usr/share/man/man1/ccp.1.gz
test -f "$work/sample/auth.rs"

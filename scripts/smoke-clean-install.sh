#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/ccp-clean-install.XXXXXX")"

cleanup() {
    rm -rf "$work"
}
trap cleanup EXIT

prefix="$work/prefix"
home="$work/home"
cache="$work/cache"
sample="$work/sample"
mkdir -p "$home" "$cache" "$sample/src"

cat > "$sample/src/auth.rs" <<'EOF'
/// Verify authentication credentials for a request.
pub fn verify_authentication(token: &str) -> bool {
    !token.is_empty()
}
EOF

ccp="$prefix/bin/ccp"

run_ccp() {
    (
        cd "$work"
        env -i PATH="$PATH" HOME="$home" XDG_CACHE_HOME="$cache" "$ccp" "$@"
    )
}

echo "Installing lexical-only ccp into $prefix"
cargo install --locked --path "$repo_root" --no-default-features --root "$prefix"

if [ ! -x "$ccp" ]; then
    echo "Installed binary missing: $ccp" >&2
    exit 1
fi

echo "Checking --help"
run_ccp --help > /dev/null

echo "Checking offline diagnostics and redirected setup"
run_ccp doctor "$sample" > /dev/null
if run_ccp setup </dev/null >/dev/null 2>&1; then
    echo "Setup unexpectedly accepted redirected input" >&2
    exit 1
fi
if [ -e "$home/.ccprc" ]; then
    echo "Unexpected user preferences from redirected setup" >&2
    exit 1
fi

echo "Checking snapshot output"
snapshot="$(run_ccp "$sample" --structure)"
if ! grep -Fq "auth.rs" <<< "$snapshot"; then
    echo "Unexpected snapshot output" >&2
    exit 1
fi

echo "Indexing sample repository"
index_output="$(run_ccp index "$sample")"
printf '%s\n' "$index_output"
if ! grep -Fq "1 files, 1 chunks" <<< "$index_output"; then
    echo "Unexpected index summary" >&2
    exit 1
fi

echo "Searching with lexical-only JSON output"
json="$(run_ccp search "authentication" --root "$sample" --lexical-only --json)"
printf '%s\n' "$json"

python3 - "$json" "$sample/src/auth.rs" <<'PY'
import json
import sys
from pathlib import Path

data = json.loads(sys.argv[1])
source = Path(sys.argv[2]).read_text(encoding="utf-8").splitlines()

assert data["schema_version"] == 1, data
assert data["mode"] == "lexical", data
hits = data["results"]
assert isinstance(hits, list) and len(hits) == 1, hits

hit = hits[0]
expected_keys = {
    "path",
    "start_line",
    "end_line",
    "symbol_kind",
    "symbol",
    "rank",
    "score",
    "lexical_rank",
    "semantic_rank",
}
assert set(hit) == expected_keys, hit
assert hit["path"] == "src/auth.rs", hit
assert hit["symbol"] == "verify_authentication", hit
assert hit["symbol_kind"] == "function", hit
start, end = hit["start_line"], hit["end_line"]
assert isinstance(start, int) and isinstance(end, int) and 1 <= start <= end <= len(source), hit
assert any("verify_authentication" in line for line in source[start - 1 : end]), hit
assert hit["rank"] == 1, hit
assert hit["lexical_rank"] == 1, hit
assert hit["semantic_rank"] is None, hit
assert isinstance(hit["score"], (int, float)), hit
PY

if [ -e "$cache/ccp/models" ]; then
    echo "Unexpected model files in isolated cache" >&2
    exit 1
fi

echo "Clean lexical installation smoke test passed"

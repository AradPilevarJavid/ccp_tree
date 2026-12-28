#!/usr/bin/env python3
"""Build the pinned retrieval indexes used by the benchmark and dataset tooling."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import common  # noqa: E402

BENCHMARK_REPOS = ["ccp-bench", "requests-bench", "express-bench"]


def main() -> int:
    repos = common.ROOT / "repos"
    common.INDEX_DIR.mkdir(parents=True, exist_ok=True)
    for repo in BENCHMARK_REPOS:
        root = repos / repo
        if not root.is_dir():
            raise SystemExit(f"Missing repository {root}; run scripts/fetch_repos.py first")
        command = [
            str(common.CCP_BIN),
            "index",
            str(root),
            "--index-dir",
            str(common.INDEX_DIR),
            "--embeddings",
            "--runtime",
            common.ONNX_RUNTIME,
        ]
        print("+", " ".join(command), flush=True)
        subprocess.run(command, check=True)
    config = common.load_json(common.CONFIG_DIR / "dataset_repos.json")
    for repo in config["repositories"]:
        root = repos / repo["id"]
        if not root.is_dir():
            raise SystemExit(f"Missing repository {root}; run scripts/fetch_repos.py first")
        command = [
            str(common.CCP_BIN),
            "index",
            str(root),
            "--index-dir",
            str(common.INDEX_DIR),
        ]
        print("+", " ".join(command), flush=True)
        subprocess.run(command, check=True)
    print("Indexes are ready under", common.INDEX_DIR)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Clone the pinned benchmark and dataset repositories into research/ccplm/repos."""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import common  # noqa: E402

BENCHMARK_REPOS = [
    ("ccp-bench", "https://github.com/AradPilevarJavid/ccp_tree", "d5e9d2a", "archive"),
    ("requests-bench", "https://github.com/psf/requests", "0e322af87745eff34caffe4df68456ebc20d9068", "clone"),
    ("express-bench", "https://github.com/expressjs/express", "1faf228935aa0a13111f92c28ee795be64ce3f0f", "clone"),
]


def run(*args: str, cwd: Path | None = None) -> None:
    subprocess.run(args, cwd=cwd, check=True)


def main() -> int:
    repos = common.ROOT / "repos"
    repos.mkdir(parents=True, exist_ok=True)
    # ccp-bench is an exported archive of the pinned project commit.
    ccp_dir = repos / "ccp-bench"
    if not (ccp_dir / "src").is_dir():
        ccp_dir.mkdir(exist_ok=True)
        archive = subprocess.run(
            ["git", "-C", str(common.PROJECT), "archive", "d5e9d2a"], check=True, capture_output=True
        )
        subprocess.run(["tar", "-x", "-C", str(ccp_dir)], input=archive.stdout, check=True)
    for name, url, commit, mode in BENCHMARK_REPOS[1:]:
        target = repos / name
        if not target.is_dir():
            run("git", "clone", "--quiet", url, str(target))
        current = subprocess.run(
            ["git", "-C", str(target), "rev-parse", "HEAD"], capture_output=True, text=True
        )
        if current.returncode != 0 or not current.stdout.strip().startswith(commit[:12]):
            run("git", "-C", str(target), "fetch", "--quiet", "--depth", "1", "origin", commit)
            run("git", "-C", str(target), "checkout", "--quiet", commit)
    dataset_config = common.load_json(common.CONFIG_DIR / "dataset_repos.json")
    for repo in dataset_config["repositories"]:
        target = repos / repo["id"]
        if not target.is_dir():
            run("git", "clone", "--quiet", repo["url"], str(target))
        current = subprocess.run(
            ["git", "-C", str(target), "rev-parse", "HEAD"], capture_output=True, text=True
        )
        if current.returncode != 0 or current.stdout.strip() != repo["commit"]:
            run("git", "-C", str(target), "fetch", "--quiet", "--depth", "1", "origin", repo["commit"])
            run("git", "-C", str(target), "checkout", "--quiet", repo["commit"])
    print("Repositories are pinned in", repos)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

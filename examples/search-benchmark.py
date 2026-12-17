"""Measure ccp subprocess wall time and peak RSS on Linux."""

import argparse
import os
from pathlib import Path
import sqlite3
import statistics
import subprocess
import tempfile
import time


def run(binary, env, *args):
    with tempfile.TemporaryFile() as output:
        start = time.perf_counter()
        child = subprocess.Popen([binary, *args], stdout=output, env=env)
        _, status, usage = os.wait4(child.pid, 0)
        child.returncode = os.waitstatus_to_exitcode(status)
        elapsed = time.perf_counter() - start
        if child.returncode:
            raise subprocess.CalledProcessError(child.returncode, child.args)
        output.seek(0)
        return elapsed, usage.ru_maxrss, output.read().decode()


def benchmark(args, scratch):
    env = dict(os.environ, HOME=str(scratch), XDG_CACHE_HOME=str(scratch / "cache"))
    index = scratch / "index"
    common = ["--index-dir", index]
    update = ["index", args.root, *common]
    search = ["search", args.query, "--root", args.root, "--limit", "5", *common]
    elapsed, rss, output = run(args.ccp, env, *update)
    print(f"fresh lexical: {elapsed:.3f} s, {rss:,} KiB peak RSS", flush=True)
    database = next(Path(line[7:]) for line in output.splitlines() if line.startswith("Index: "))
    with sqlite3.connect(database) as connection:
        files, size = connection.execute("SELECT count(*), coalesce(sum(size_bytes), 0) FROM files").fetchone()
        chunks = connection.execute("SELECT count(*) FROM chunks").fetchone()[0]
    print(f"indexed: {files} files, {size:,} source bytes, {chunks} chunks, {database.stat().st_size:,} database bytes", flush=True)

    def measure_search(mode, *options):
        samples = [run(args.ccp, env, *search, *options) for _ in range(5)]
        latency = statistics.median(sample[0] for sample in samples) * 1000
        peak = max(sample[1] for sample in samples)
        print(f"{mode} CLI: {latency:.3f} ms median, {peak:,} KiB max peak RSS", flush=True)

    measure_search("lexical", "--lexical-only")
    if args.model_dir is not None:
        model = ["--model-dir", args.model_dir, "--runtime", args.runtime]
        elapsed, rss, output = run(args.ccp, env, *update, "--embeddings", *model)
        report = next(line for line in output.splitlines() if line.startswith("Embeddings: "))
        print(f"embedding sync: {elapsed:.3f} s, {rss:,} KiB peak RSS, {report}, {database.stat().st_size:,} database bytes", flush=True)
        measure_search("hybrid", *model)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ccp", default="target/release/ccp")
    parser.add_argument("--model-dir", type=Path)
    parser.add_argument("--runtime", type=Path)
    parser.add_argument("root", type=Path)
    parser.add_argument("query")
    args = parser.parse_args()
    if (args.model_dir is None) != (args.runtime is None):
        parser.error("--model-dir and --runtime must be supplied together")
    with tempfile.TemporaryDirectory(prefix="ccp-bench-") as scratch:
        benchmark(args, Path(scratch))


if __name__ == "__main__":
    main()

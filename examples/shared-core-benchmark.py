"""Compare two Linux CCP builds on a deterministic snapshot and lexical corpus."""

import argparse
import json
import os
from pathlib import Path
import runpy
import statistics
import tempfile

run = runpy.run_path(str(Path(__file__).with_name("search-benchmark.py")))["run"]


def fixture(root):
    for number in range(256):
        module = root / f"module_{number // 16:02}"
        module.mkdir(exist_ok=True)
        functions = [
            f"pub fn verify_token_{number:03}_{item:02}(input: &str) -> bool {{\n"
            '    input.starts_with("fixture") && input.len() > 8\n'
            "}\n"
            for item in range(12)
        ]
        (module / f"source_{number:03}.rs").write_text("\n".join(functions), encoding="utf-8")


def compare(baseline, candidate, root, scratch, repeats):
    home = scratch / "home"
    home.mkdir()
    env = dict(os.environ, HOME=str(home), XDG_CACHE_HOME=str(scratch / "cache"), NO_COLOR="1")
    targets = [(baseline, scratch / "before"), (candidate, scratch / "after")]
    for binary, cache in targets:
        run(binary, env, "index", root, "--index-dir", cache)

    summaries = [{}, {}]
    identical = True
    for operation in ("snapshot", "lexical"):
        measurements = [[], []]
        for repetition in range(repeats):
            for index in (range(2) if repetition % 2 == 0 else reversed(range(2))):
                binary, cache = targets[index]
                if operation == "snapshot":
                    result = run(binary, env, root, "--json")
                else:
                    result = run(
                        binary, env, "search", "verify_token", "--root", root,
                        "--index-dir", cache, "--lexical-only", "--limit", "5", "--json",
                    )
                measurements[index].append(result)
        identical &= measurements[0][0][2] == measurements[1][0][2]
        for index, samples in enumerate(measurements):
            outputs = [result for _, _, result in samples]
            assert all(result == outputs[0] for result in outputs)
            summary = {
                "median_ms": round(statistics.median(elapsed for elapsed, _, _ in samples) * 1000, 2),
                "max_rss_kib": max(rss for _, rss, _ in samples),
                "output_bytes": len(outputs[0].encode("utf-8")),
            }
            if operation == "lexical":
                summary["ranks"] = [
                    [hit["rank"], hit["path"], hit["start_line"], hit["end_line"]]
                    for hit in json.loads(outputs[0])["results"]
                ]
            summaries[index][operation] = summary
    return summaries, identical


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--repeats", type=int, default=21)
    args = parser.parse_args()
    if args.repeats < 1:
        parser.error("--repeats must be positive")
    with tempfile.TemporaryDirectory(prefix="ccp-core-bench-") as temp:
        directory = Path(temp)
        root = directory / "fixture"
        root.mkdir()
        fixture(root)
        (baseline, candidate), identical = compare(
            args.baseline.resolve(), args.candidate.resolve(), root, directory, args.repeats
        )
        print(json.dumps({
            "repeats": args.repeats,
            "baseline": baseline,
            "candidate": candidate,
            "outputs_identical": identical,
        }, indent=2))
        if not identical:
            raise SystemExit(1)


if __name__ == "__main__":
    main()

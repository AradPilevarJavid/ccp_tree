#!/usr/bin/env python3
"""Resolve benchmark evidence selectors to frozen indexed chunks.

Reads benchmark/benchmark.json, looks up each selector in the pinned repository
index, writes benchmark/evidence.json with full chunk content and content
hashes, and stores the resolved chunk IDs on each question.
"""

from __future__ import annotations

import hashlib
import sqlite3
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import common  # noqa: E402


def connect(repo: str) -> sqlite3.Connection:
    database = common.repository_index(repo) / "index.db"
    if not database.is_file():
        raise RuntimeError(f"Expected index database at {database}")
    return sqlite3.connect(f"file:{database}?mode=ro", uri=True)


def resolve(connection: sqlite3.Connection, selector: dict[str, Any]) -> dict[str, Any]:
    path = selector["path"]
    symbol = selector["symbol"]
    rows = connection.execute(
        "SELECT hex(c.id), f.display_path, c.symbol_kind, c.qualified_name, c.symbol_name, "
        "c.start_line, c.end_line, c.content, c.language FROM chunks c "
        "JOIN files f ON c.file_id = f.id WHERE f.display_path = ? AND "
        "(c.qualified_name = ? OR c.symbol_name = ?) ORDER BY c.start_line, c.end_line, c.id",
        (path, symbol, symbol),
    ).fetchall()
    if "start_line" in selector:
        rows = [row for row in rows if row[5] == selector["start_line"]]
    if len(rows) != 1:
        positions = [(row[5], row[6], row[3]) for row in rows]
        raise RuntimeError(f"Selector {selector} matched {len(rows)} chunks: {positions}")
    row = rows[0]
    content = row[7]
    return {
        "chunk_id": row[0],
        "path": row[1],
        "kind": row[2],
        "symbol": row[3] or row[4],
        "start_line": row[5],
        "end_line": row[6],
        "source": content,
        "language": row[8],
        "sha256": hashlib.sha256(content.encode("utf-8")).hexdigest(),
    }


def main() -> int:
    benchmark_path = common.BENCHMARK_DIR / "benchmark.json"
    output_path = common.BENCHMARK_DIR / "evidence.json"
    benchmark = common.load_json(benchmark_path)
    existing = common.load_json(output_path) if output_path.is_file() else {}
    connections: dict[str, sqlite3.Connection] = {}
    resolved: dict[str, dict[str, Any]] = dict(existing)

    for question in benchmark["questions"]:
        connection = connections.setdefault(question["repo"], connect(question["repo"]))
        chunk_ids: list[str] = []
        for selector in question["evidence_spec"]:
            chunk = resolve(connection, selector)
            resolved[chunk["chunk_id"]] = chunk
            chunk_ids.append(chunk["chunk_id"])
        question["evidence"] = chunk_ids
        extra_chunks = question.pop("extra_chunks", None)
        if extra_chunks:
            extras: list[dict[str, Any]] = []
            for selector in extra_chunks:
                chunk = resolve(connection, selector)
                resolved[chunk["chunk_id"]] = chunk
                extras.append(
                    {
                        "path": chunk["path"],
                        "symbol": chunk["symbol"],
                        "start_line": chunk["start_line"],
                        "end_line": chunk["end_line"],
                        "source": chunk["source"],
                        "chunk_id": chunk["chunk_id"],
                    }
                )
            question["extra_evidence"] = question.get("extra_evidence", []) + extras

    for connection in connections.values():
        connection.close()
    # Keep only chunks referenced by the current benchmark.
    referenced: set[str] = set()
    for question in benchmark["questions"]:
        referenced.update(question["evidence"])
        for extra in question.get("extra_evidence", []):
            if extra.get("chunk_id"):
                referenced.add(extra["chunk_id"])
    resolved = {key: value for key, value in resolved.items() if key in referenced}
    common.write_json(output_path, resolved)
    common.write_json(benchmark_path, benchmark)
    print(f"Froze {len(resolved)} chunks for {len(benchmark['questions'])} questions")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

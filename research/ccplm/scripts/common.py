"""Shared helpers for the CCP-LM research track.

The prompt builder, context budget and answer validator mirror the Rust
implementation in src/explain.rs. The system prompt text and limits are read
from that file so the harness cannot drift from the CCP contract silently.
"""

from __future__ import annotations

import json
import os
import re
import sqlite3
import subprocess
import time
import urllib.request
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
PROJECT = ROOT.parents[1]
CCP_BIN = Path(
    os.environ.get(
        "CCPLM_CCP_BIN",
        ROOT / "work" / "ccp" if (ROOT / "work" / "ccp").is_file() else PROJECT / "target" / "release" / "ccp",
    )
)
# The frozen explanation contract comes from the pinned ccp-bench checkout so
# unrelated changes in the working tree cannot silently alter the benchmark.
CONTRACT_SOURCE = ROOT / "repos" / "ccp-bench" / "src" / "explain.rs"
LLM_SOURCE = ROOT / "repos" / "ccp-bench" / "src" / "llm.rs"
ONNX_RUNTIME = os.environ.get("CCPLM_ONNX_RUNTIME", "/usr/lib/libonnxruntime.so")
OLLAMA_ENDPOINT = os.environ.get("OLLAMA_HOST", "http://127.0.0.1:11434")
INDEX_DIR = ROOT / "indexes"
BENCHMARK_DIR = ROOT / "benchmark"
CONFIG_DIR = ROOT / "config"
RESULTS_DIR = ROOT / "results"
DATASET_DIR = ROOT / "dataset"
ARTIFACTS_DIR = ROOT / "artifacts"

_tokenizer = None


def _constants() -> dict[str, str]:
    source = CONTRACT_SOURCE.read_text(encoding="utf-8")
    values: dict[str, str] = {}
    for name in ("MAX_CHUNKS", "MAX_CONTEXT_TOKENS", "MAX_PROMPT_BYTES"):
        match = re.search(rf"const {name}: usize = ([0-9_ *+]+);", source)
        if not match:
            raise RuntimeError(f"Cannot find {name} in src/explain.rs")
        expression = match.group(1).replace("_", "")
        if not re.fullmatch(r"[0-9 *+]+", expression):
            raise RuntimeError(f"Unsupported {name} expression: {expression}")
        values[name] = str(eval(expression, {"__builtins__": {}}, {}))  # noqa: S307 - digits/operators only
    match = re.search(r'const SYSTEM: &str = r#"(.*?)"#;', source, re.S)
    if not match:
        raise RuntimeError("Cannot find SYSTEM prompt in src/explain.rs")
    values["SYSTEM"] = match.group(1)
    return values


_CONST = _constants()
SYSTEM_PROMPT = _CONST["SYSTEM"]
MAX_CHUNKS = int(_CONST["MAX_CHUNKS"])
MAX_CONTEXT_TOKENS = int(_CONST["MAX_CONTEXT_TOKENS"])
MAX_PROMPT_BYTES = int(_CONST["MAX_PROMPT_BYTES"])
MAX_OUTPUT_TOKENS = int(
    re.search(
        r"const MAX_OUTPUT_TOKENS: u32 = ([0-9_ *+]+);",
        LLM_SOURCE.read_text(encoding="utf-8"),
    ).group(1).replace("_", "")
)


def estimate_tokens(text: str) -> int:
    global _tokenizer
    if _tokenizer is None:
        import tiktoken

        _tokenizer = tiktoken.get_encoding("o200k_base")
    return len(_tokenizer.encode(text, disallowed_special=()))


def load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def write_json(path: Path, value: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def repository_index(repo: str) -> Path:
    direct = INDEX_DIR / repo
    if direct.is_dir():
        return direct
    for database in sorted(INDEX_DIR.glob("*/index.db")):
        try:
            connection = sqlite3.connect(f"file:{database}?mode=ro", uri=True)
            row = connection.execute("SELECT root FROM repository LIMIT 1").fetchone()
            connection.close()
        except sqlite3.Error:
            continue
        if row and row[0] is not None:
            root = os.fsdecode(row[0]) if isinstance(row[0], (bytes, bytearray)) else str(row[0])
            if Path(root).name == repo:
                return database.parent
    raise FileNotFoundError(f"Missing index directory for {repo} under {INDEX_DIR}")


def fetch_chunks(repo: str, path_prefix: str | None = None) -> list[dict[str, Any]]:
    index_dir = repository_index(repo)
    database = index_dir / "index.db"
    if not database.is_file():
        raise RuntimeError(f"Expected one index database at {database}")
    connection = sqlite3.connect(f"file:{database}?mode=ro", uri=True)
    query = (
        "SELECT hex(c.id), f.display_path, c.symbol_kind, c.qualified_name, c.symbol_name, "
        "c.start_line, c.end_line, c.content, c.language FROM chunks c "
        "JOIN files f ON c.file_id = f.id"
    )
    params: tuple[Any, ...] = ()
    if path_prefix:
        query += " WHERE f.display_path = ? OR f.display_path LIKE ?"
        params = (path_prefix, path_prefix.rstrip("/") + "/%")
    query += " ORDER BY f.display_path, c.start_line, c.end_line, c.id"
    rows = connection.execute(query, params).fetchall()
    connection.close()
    return [
        {
            "chunk_id": row[0],
            "path": row[1],
            "kind": row[2],
            "symbol": row[3],
            "symbol_name": row[4],
            "start_line": row[5],
            "end_line": row[6],
            "source": row[7],
            "language": row[8],
        }
        for row in rows
    ]


def build_context(
    question: str,
    evidence: list[dict[str, Any]],
    token_budget: int,
) -> dict[str, Any]:
    """Mirror ccp_tree::explain::Context::new."""
    if not (1 <= token_budget <= MAX_CONTEXT_TOKENS):
        raise ValueError(f"Context budget must be between 1 and {MAX_CONTEXT_TOKENS} tokens")
    if not question.strip():
        raise ValueError("Provide a question to explain")
    system_tokens = estimate_tokens(SYSTEM_PROMPT)
    input_obj: dict[str, Any] = {"question": question, "evidence": []}
    user_message = json.dumps(input_obj, ensure_ascii=False, separators=(",", ":"))

    def fits(message: str) -> bool:
        return (
            len(SYSTEM_PROMPT.encode("utf-8")) + len(message.encode("utf-8")) <= MAX_PROMPT_BYTES
            and system_tokens + estimate_tokens(message) <= token_budget
        )

    if not fits(user_message):
        raise ValueError(
            "The question and instructions exceed the context budget; shorten the question "
            "or increase --context-tokens"
        )
    for index, item in enumerate(evidence[:MAX_CHUNKS]):
        input_obj["evidence"].append(
            {
                "id": index + 1,
                "path": item["path"],
                "symbol": item.get("symbol"),
                "start_line": item["start_line"],
                "end_line": item["end_line"],
                "source": item["source"],
            }
        )
        next_message = json.dumps(input_obj, ensure_ascii=False, separators=(",", ":"))
        if fits(next_message):
            user_message = next_message
        else:
            input_obj["evidence"].pop()
    return {
        "system": SYSTEM_PROMPT,
        "user": user_message,
        "evidence": input_obj["evidence"],
        "omitted": len(evidence) - len(input_obj["evidence"]),
        "estimated_tokens": system_tokens + estimate_tokens(user_message),
    }


def _is_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def validate_answer(raw: str, evidence_count: int) -> dict[str, Any]:
    """Mirror ccp_tree::explain::Context::explain validation."""
    result: dict[str, Any] = {
        "raw": raw,
        "ok": False,
        "failure": None,
        "error": None,
        "insufficient_evidence": None,
        "claims": [],
        "citation_valid": False,
    }
    try:
        answer = json.loads(raw)
    except json.JSONDecodeError:
        result.update(failure="json_parse", error="The LLM did not return the expected explanation JSON")
        return result
    if not isinstance(answer, dict) or set(answer) != {"insufficient_evidence", "claims"}:
        result.update(failure="schema", error="Missing or unknown answer fields")
        return result
    if not isinstance(answer["insufficient_evidence"], bool) or not isinstance(answer["claims"], list):
        result.update(failure="schema", error="Wrong answer field types")
        return result
    for claim in answer["claims"]:
        if not isinstance(claim, dict) or set(claim) != {"text", "evidence"}:
            result.update(failure="schema", error="Missing or unknown claim fields")
            return result
        if not isinstance(claim["text"], str) or not isinstance(claim["evidence"], list) or not all(
            _is_int(item) for item in claim["evidence"]
        ):
            result.update(failure="schema", error="Wrong claim field types")
            return result
    if not answer["claims"] and not answer["insufficient_evidence"]:
        result.update(failure="contract", error="The LLM returned an explanation without cited claims")
        return result
    claims: list[dict[str, Any]] = []
    for claim in answer["claims"]:
        text = claim["text"]
        ids = claim["evidence"]
        if not text.strip() or not ids:
            result.update(failure="contract", error="The LLM returned an empty or uncited claim")
            return result
        sources: list[int] = []
        for evidence_id in ids:
            if not (1 <= evidence_id <= evidence_count):
                result.update(
                    failure="citation", error="The LLM cited evidence outside the supplied context"
                )
                return result
            if evidence_id not in sources:
                sources.append(evidence_id)
        claims.append({"text": text, "evidence": sources})
    result.update(
        ok=True,
        insufficient_evidence=answer["insufficient_evidence"],
        claims=claims,
        citation_valid=True,
    )
    return result


def ollama_chat(
    model: str,
    system: str,
    user: str,
    *,
    options: dict[str, Any] | None = None,
    timeout: float = 300.0,
) -> dict[str, Any]:
    body = {
        "model": model,
        "stream": False,
        "format": "json",
        "options": {"num_predict": MAX_OUTPUT_TOKENS, **(options or {})},
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
    }
    request = urllib.request.Request(
        OLLAMA_ENDPOINT.rstrip("/") + "/api/chat",
        data=json.dumps(body).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    started = time.perf_counter()
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            payload = json.loads(response.read().decode("utf-8"))
        return {
            "ok": True,
            "content": payload.get("message", {}).get("content", ""),
            "total_wall_ms": round((time.perf_counter() - started) * 1000, 1),
            "total_duration_ms": payload.get("total_duration", 0) / 1e6,
            "load_duration_ms": payload.get("load_duration", 0) / 1e6,
            "prompt_eval_count": payload.get("prompt_eval_count"),
            "prompt_eval_duration_ms": payload.get("prompt_eval_duration", 0) / 1e6,
            "eval_count": payload.get("eval_count"),
            "eval_duration_ms": payload.get("eval_duration", 0) / 1e6,
        }
    except Exception as error:  # noqa: BLE001 - report provider failures as data
        return {
            "ok": False,
            "content": "",
            "error": str(error),
            "total_wall_ms": round((time.perf_counter() - started) * 1000, 1),
        }


def ollama_show(model: str, timeout: float = 30.0) -> dict[str, Any]:
    request = urllib.request.Request(
        OLLAMA_ENDPOINT.rstrip("/") + "/api/show",
        data=json.dumps({"model": model}).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return json.loads(response.read().decode("utf-8"))


def ollama_unload(model: str, timeout: float = 30.0) -> None:
    request = urllib.request.Request(
        OLLAMA_ENDPOINT.rstrip("/") + "/api/generate",
        data=json.dumps({"model": model, "keep_alive": 0}).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    try:
        urllib.request.urlopen(request, timeout=timeout).read()
    except Exception:  # noqa: BLE001 - unload is best effort
        pass


def run_ccp(
    args: list[str], *, timeout: float = 600.0, env: dict[str, str] | None = None
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(CCP_BIN), *args],
        capture_output=True,
        text=True,
        timeout=timeout,
        env={**os.environ, **(env or {})},
    )


def explain_via_ccp(
    root: Path,
    question: str,
    model: str,
    *,
    endpoint: str,
    context_tokens: int,
    limit: int,
    timeout: float = 600.0,
    model_dir: str | None = None,
    runtime: str | None = None,
) -> dict[str, Any]:
    args = [
        "explain",
        question,
        "--root",
        str(root),
        "--index-dir",
        str(INDEX_DIR),
        "--provider",
        "ollama",
        "--endpoint",
        endpoint,
        "--llm-model",
        model,
        "--context-tokens",
        str(context_tokens),
        "--limit",
        str(limit),
        "--timeout-secs",
        "300",
    ]
    if model_dir:
        args += ["--model-dir", model_dir]
    if runtime:
        args += ["--runtime", runtime]
    started = time.perf_counter()
    completed = run_ccp(args, timeout=timeout)
    elapsed = (time.perf_counter() - started) * 1000
    return {
        "exit_code": completed.returncode,
        "stdout": completed.stdout,
        "stderr": completed.stderr,
        "wall_ms": round(elapsed, 1),
    }

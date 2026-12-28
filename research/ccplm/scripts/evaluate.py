#!/usr/bin/env python3
"""Evaluate local models on the CCP-LM explanation benchmark.

Two modes:
  fixed  - the benchmark's frozen evidence is passed through the same prompt,
           token budget and validator as ccp explain.
  e2e    - real `ccp explain` runs with hybrid retrieval. A loopback proxy in
           front of Ollama records the exact prompt, evidence and timings.
"""

from __future__ import annotations

import argparse
import http.server
import json
import re
import statistics
import sys
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import common  # noqa: E402


class OllamaProxy:
    """Loopback /api/show and /api/chat proxy that records exchanges."""

    def __init__(self) -> None:
        self.captures: list[dict[str, Any]] = []
        self.lock = threading.Lock()
        proxy = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_args: Any) -> None:
                return

            def do_POST(self) -> None:  # noqa: N802
                length = int(self.headers.get("Content-Length", "0"))
                raw = self.rfile.read(length)
                target = common.OLLAMA_ENDPOINT.rstrip("/") + self.path
                request = urllib.request.Request(
                    target,
                    data=raw,
                    headers={"Content-Type": "application/json"},
                    method="POST",
                )
                started = time.perf_counter()
                try:
                    with urllib.request.urlopen(request, timeout=600) as response:
                        status = response.status
                        body = response.read()
                except urllib.error.HTTPError as error:
                    status = error.code
                    body = error.read()
                except Exception as error:  # noqa: BLE001
                    status = 502
                    body = json.dumps({"error": str(error)}).encode("utf-8")
                elapsed = (time.perf_counter() - started) * 1000
                if self.path.rstrip("/") == "/api/chat":
                    payload = json.loads(raw.decode("utf-8"))
                    try:
                        parsed = json.loads(body.decode("utf-8"))
                    except Exception:  # noqa: BLE001
                        parsed = {}
                    capture = {
                        "request": payload,
                        "status": status,
                        "body": parsed if status == 200 else None,
                        "proxy_ms": round(elapsed, 1),
                    }
                    with proxy.lock:
                        proxy.captures.append(capture)
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.server.server_address[1]
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        self.thread.start()

    @property
    def endpoint(self) -> str:
        return f"http://127.0.0.1:{self.port}"

    def take(self) -> dict[str, Any] | None:
        with self.lock:
            if not self.captures:
                return None
            return self.captures.pop(0)

    def close(self) -> None:
        self.server.shutdown()
        self.server.server_close()


def hydrate_evidence(question: dict[str, Any], frozen: dict[str, Any]) -> list[dict[str, Any]]:
    evidence: list[dict[str, Any]] = []
    for chunk_id in question.get("evidence", []):
        if chunk_id not in frozen:
            raise KeyError(f"{question['id']}: missing frozen evidence chunk {chunk_id}")
        chunk = frozen[chunk_id]
        evidence.append(
            {
                "path": chunk["path"],
                "symbol": chunk.get("symbol"),
                "start_line": chunk["start_line"],
                "end_line": chunk["end_line"],
                "source": chunk["source"],
            }
        )
    for extra in question.get("extra_evidence", []):
        evidence.append(
            {
                "path": extra["path"],
                "symbol": extra.get("symbol"),
                "start_line": extra.get("start_line", 1),
                "end_line": extra.get("end_line", 1),
                "source": extra["source"],
            }
        )
    return evidence


def _matches_any(patterns: list[str], text: str) -> bool:
    return any(re.search(pattern, text, re.I) for pattern in patterns)


def _match_length(patterns: list[str], text: str) -> int:
    """Return the length of the longest matching pattern, or 0 for no match.

    A claim can satisfy several facts. The longest matched pattern is used to
    choose the most specific fact for evidence-support scoring.
    """
    lengths = [len(match.group(0)) for pattern in patterns if (match := re.search(pattern, text, re.I))]
    return max(lengths, default=0)


def _support_ok(
    evidence_ids: list[int],
    evidence: list[dict[str, Any]],
    support: list[dict[str, Any]],
) -> bool:
    for evidence_id in evidence_ids:
        if not (1 <= evidence_id <= len(evidence)):
            continue
        item = evidence[evidence_id - 1]
        for rule in support:
            if "path" in rule and not re.search(rule["path"], item["path"]):
                continue
            if "path_regex" in rule and not re.search(rule["path_regex"], item["path"]):
                continue
            if "symbol" in rule and not (item.get("symbol") and re.search(rule["symbol"], item["symbol"], re.I)):
                continue
            if "line_range" in rule:
                low, high = rule["line_range"]
                if not (item["start_line"] <= high and item["end_line"] >= low):
                    continue
            if "contains" in rule and not any(
                re.search(pattern, item["source"], re.I) for pattern in rule["contains"]
            ):
                continue
            return True
    return False


def score_answer(
    question: dict[str, Any],
    evidence: list[dict[str, Any]],
    validation: dict[str, Any],
) -> dict[str, Any]:
    expected = question["expected"]
    facts = expected.get("facts", [])
    forbidden = expected.get("forbidden", [])
    claims = validation["claims"] if validation["ok"] else []
    result: dict[str, Any] = {
        "schema_ok": validation["failure"] not in {"json_parse", "schema"},
        "contract_ok": validation["ok"],
        "failure": validation["failure"],
        "abstained": validation["insufficient_evidence"] if validation["ok"] else None,
        "expected_abstain": bool(expected.get("abstain", False)),
        "abstention_correct": None,
        "fact_matches": {},
        "fact_coverage": None,
        "claim_count": len(claims),
        "claims": claims,
        "claim_precision": None,
        "evidence_support": None,
        "grounded_claim_rate": None,
        "forbidden_hits": [],
        "exact": False,
    }
    if validation["ok"]:
        result["abstention_correct"] = result["abstained"] == result["expected_abstain"]
    if validation["failure"] is None and validation["ok"]:
        result["citation_valid"] = True
    else:
        result["citation_valid"] = False

    if not validation["ok"]:
        result["claim_precision"] = 0.0
        result["grounded_claim_rate"] = 0.0
        result["evidence_support"] = None
        result["exact"] = False
        result["fact_coverage"] = 0.0 if facts else None
        return result

    fact_claims: dict[str, list[int]] = {fact["id"]: [] for fact in facts}
    mapped_fact: dict[int, dict[str, Any]] = {}
    for claim_index, claim in enumerate(claims):
        hit_forbidden = _matches_any(forbidden, claim["text"])
        if hit_forbidden:
            result["forbidden_hits"].append(claim["text"])
        best_fact: dict[str, Any] | None = None
        best_score = -1
        for fact in facts:
            matched_length = _match_length(fact["match"], claim["text"])
            if matched_length > 0:
                fact_claims[fact["id"]].append(claim_index)
                if matched_length > best_score:
                    best_score = matched_length
                    best_fact = fact
        if best_fact is not None:
            mapped_fact[claim_index] = best_fact
    for fact in facts:
        result["fact_matches"][fact["id"]] = bool(fact_claims[fact["id"]])
    if facts:
        result["fact_coverage"] = round(
            sum(1 for value in result["fact_matches"].values() if value) / len(facts), 4
        )
    else:
        result["fact_coverage"] = None

    correct_claims = 0
    supported_claims = 0
    supported_mapped = 0
    mapped_claims = 0
    for claim_index, claim in enumerate(claims):
        if claim_index in mapped_fact and not _matches_any(forbidden, claim["text"]):
            correct_claims += 1
            mapped_claims += 1
            fact = mapped_fact[claim_index]
            if _support_ok(claim["evidence"], evidence, fact.get("support", [])):
                supported_claims += 1
                supported_mapped += 1
        elif "allowed" in expected and _matches_any(expected["allowed"], claim["text"]):
            correct_claims += 1
    result["claim_precision"] = round(correct_claims / len(claims), 4) if claims else 1.0
    result["grounded_claim_rate"] = round(supported_claims / len(claims), 4) if claims else 1.0
    result["evidence_support"] = round(supported_mapped / mapped_claims, 4) if mapped_claims else None
    result["exact"] = bool(
        validation["ok"]
        and result["abstention_correct"]
        and result["claim_precision"] == 1.0
        and (not facts or result["fact_coverage"] == 1.0)
        and (result["evidence_support"] in (None, 1.0))
    )
    return result


def mean(values: list[float]) -> float | None:
    return round(statistics.fmean(values), 4) if values else None


def percentile(values: list[float], fraction: float) -> float | None:
    if not values:
        return None
    ordered = sorted(values)
    index = min(len(ordered) - 1, max(0, round((len(ordered) - 1) * fraction)))
    return round(ordered[index], 1)


def aggregate(records: list[dict[str, Any]]) -> dict[str, Any]:
    n = len(records)
    reasons: dict[str, int] = {}
    for record in records:
        reason = record["failure"] or "ok"
        reasons[reason] = reasons.get(reason, 0) + 1
    return {
        "n": n,
        "outcomes": reasons,
        "schema_valid_rate": mean([1.0 if r["schema_ok"] else 0.0 for r in records]),
        "contract_valid_rate": mean([1.0 if r["contract_ok"] else 0.0 for r in records]),
        "citation_valid_rate": mean([1.0 if r["citation_valid"] else 0.0 for r in records]),
        "abstention_accuracy": mean(
            [1.0 if r["abstention_correct"] else 0.0 for r in records if r["abstention_correct"] is not None]
        ),
        "fact_coverage": mean([r["fact_coverage"] for r in records if r["fact_coverage"] is not None]),
        "claim_precision": mean([r["claim_precision"] for r in records if r["claim_precision"] is not None]),
        "evidence_support": mean(
            [r["evidence_support"] for r in records if r["evidence_support"] is not None]
        ),
        "grounded_claim_rate": mean(
            [r["grounded_claim_rate"] for r in records if r["grounded_claim_rate"] is not None]
        ),
        "exact_rate": mean([1.0 if r["exact"] else 0.0 for r in records]),
    }


def timing_summary(records: list[dict[str, Any]]) -> dict[str, Any]:
    keys = [
        "total_wall_ms",
        "model_total_ms",
        "load_ms",
        "prompt_eval_ms",
        "prompt_tokens",
        "eval_ms",
        "gen_tokens",
        "tokens_per_sec",
        "overhead_ms",
    ]
    summary: dict[str, Any] = {}
    for key in keys:
        values = [r["timing"][key] for r in records if r["timing"].get(key) is not None]
        summary[key] = {
            "mean": round(statistics.fmean(values), 1) if values else None,
            "median": round(statistics.median(values), 1) if values else None,
            "p95": percentile(values, 0.95),
        }
    return summary


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["fixed", "e2e"], default="fixed")
    parser.add_argument("--models", required=True, help="Comma-separated model aliases")
    parser.add_argument("--benchmark", default=str(common.BENCHMARK_DIR / "benchmark.json"))
    parser.add_argument("--output", required=True)
    parser.add_argument("--context-tokens", type=int, default=4096)
    parser.add_argument("--num-ctx", type=int, default=4096)
    parser.add_argument("--limit", type=int, default=6)
    parser.add_argument("--temperature", type=float, default=0.0)
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--repeat", type=int, default=1)
    parser.add_argument("--only", help="Comma-separated question ids")
    parser.add_argument("--unload-between", action="store_true")
    parser.add_argument("--repos", default=str(common.ROOT / "repos"))
    args = parser.parse_args()

    benchmark = common.load_json(Path(args.benchmark))
    repo_meta = {repo["id"]: repo for repo in benchmark["repositories"]}
    frozen = common.load_json(common.BENCHMARK_DIR / "evidence.json")
    questions = benchmark["questions"]
    if args.only:
        wanted = set(args.only.split(","))
        questions = [q for q in questions if q["id"] in wanted]
    models = [name.strip() for name in args.models.split(",") if name.strip()]

    report: dict[str, Any] = {
        "version": benchmark["version"],
        "mode": args.mode,
        "settings": {
            "context_tokens": args.context_tokens,
            "num_ctx": args.num_ctx,
            "limit": args.limit,
            "temperature": args.temperature,
            "seed": args.seed,
            "repeat": args.repeat,
            "max_output_tokens": common.MAX_OUTPUT_TOKENS,
        },
        "models": {},
    }

    proxy = OllamaProxy() if args.mode == "e2e" else None
    try:
        for model in models:
            info: dict[str, Any] = {"model": model}
            try:
                shown = common.ollama_show(model)
                info["details"] = shown.get("details", {})
                info["digest"] = shown.get("model_info", {}).get("general.basename")
                info["capabilities"] = shown.get("capabilities")
                info["parameters"] = shown.get("parameters")
            except Exception as error:  # noqa: BLE001
                info["show_error"] = str(error)
            records: list[dict[str, Any]] = []
            for repeat in range(args.repeat):
                for question in questions:
                    evidence: list[dict[str, Any]] = []
                    timing: dict[str, Any] = {}
                    raw = ""
                    validation: dict[str, Any]
                    ccp_exit: int | None = None
                    if args.mode == "fixed":
                        if repeat == 0 and args.unload_between:
                            common.ollama_unload(model)
                        evidence = hydrate_evidence(question, frozen)
                        try:
                            context = common.build_context(question["question"], evidence, args.context_tokens)
                        except ValueError as error:
                            record = {
                                "question_id": question["id"],
                                "repo": question["repo"],
                                "category": question["category"],
                                "repeat": repeat,
                                "error": str(error),
                                "failure": "context",
                                "schema_ok": False,
                                "contract_ok": False,
                                "citation_valid": False,
                                "abstention_correct": None,
                                "fact_coverage": None,
                                "claim_precision": None,
                                "evidence_support": None,
                                "grounded_claim_rate": None,
                                "exact": False,
                                "claims": [],
                                "timing": {},
                            }
                            records.append(record)
                            continue
                        response = common.ollama_chat(
                            model,
                            context["system"],
                            context["user"],
                            options={
                                "temperature": args.temperature,
                                "seed": args.seed,
                                "num_ctx": args.num_ctx,
                            },
                        )
                        evidence = context["evidence"]
                        raw = response.get("content", "")
                        if not response.get("ok"):
                            validation = {
                                "ok": False,
                                "failure": "provider",
                                "error": response.get("error"),
                                "claims": [],
                                "insufficient_evidence": None,
                                "citation_valid": False,
                            }
                        else:
                            validation = common.validate_answer(raw, len(evidence))
                        timing = {
                            "total_wall_ms": response.get("total_wall_ms"),
                            "model_total_ms": response.get("total_duration_ms"),
                            "load_ms": response.get("load_duration_ms"),
                            "prompt_eval_ms": response.get("prompt_eval_duration_ms"),
                            "prompt_tokens": response.get("prompt_eval_count"),
                            "eval_ms": response.get("eval_duration_ms"),
                            "gen_tokens": response.get("eval_count"),
                            "tokens_per_sec": (
                                round(response["eval_count"] / (response["eval_duration_ms"] / 1000), 2)
                                if response.get("eval_count") and response.get("eval_duration_ms")
                                else None
                            ),
                            "omitted": context["omitted"],
                            "estimated_prompt_tokens": context["estimated_tokens"],
                        }
                    else:
                        assert proxy is not None
                        repo_root = Path(args.repos) / question["repo"]
                        if repeat == 0 and args.unload_between:
                            common.ollama_unload(model)
                        proxy.take()
                        ccp_args = [
                            "explain",
                            question.get("retrieval_query", question["question"]),
                            "--root",
                            str(repo_root),
                            "--index-dir",
                            str(common.INDEX_DIR),
                            "--provider",
                            "ollama",
                            "--endpoint",
                            proxy.endpoint,
                            "--llm-model",
                            model,
                            "--context-tokens",
                            str(args.context_tokens),
                            "--limit",
                            str(args.limit),
                            "--timeout-secs",
                            "300",
                            "--runtime",
                            common.ONNX_RUNTIME,
                        ]
                        if question.get("path_filter"):
                            ccp_args += ["--path", question["path_filter"]]
                        started = time.perf_counter()
                        completed = common.run_ccp(ccp_args, timeout=900)
                        wall_ms = (time.perf_counter() - started) * 1000
                        ccp_exit = completed.returncode
                        capture = proxy.take()
                        if capture is None:
                            # No supplied evidence: Context::explain abstains without calling the provider.
                            evidence = []
                            validation = common.validate_answer(
                                json.dumps({"insufficient_evidence": True, "claims": []}), 0
                            )
                            timing = {"total_wall_ms": round(wall_ms, 1), "overhead_ms": round(wall_ms, 1)}
                            raw = ""
                        else:
                            request = capture["request"]
                            user_message = request["messages"][1]["content"]
                            system_message = request["messages"][0]["content"]
                            parsed_user = json.loads(user_message)
                            evidence = parsed_user["evidence"]
                            body = capture["body"] or {}
                            raw = body.get("message", {}).get("content", "")
                            if capture["status"] != 200:
                                validation = {
                                    "ok": False,
                                    "failure": "provider",
                                    "error": f"HTTP {capture['status']}",
                                    "claims": [],
                                    "insufficient_evidence": None,
                                    "citation_valid": False,
                                }
                            elif ccp_exit != 0:
                                # ccp already ran the validator; record its reported error class.
                                stderr = completed.stderr.strip()
                                if "expected explanation JSON" in stderr:
                                    failure = "json_parse"
                                elif "cited evidence outside" in stderr:
                                    failure = "citation"
                                elif "empty or uncited" in stderr or "without cited claims" in stderr:
                                    failure = "contract"
                                else:
                                    failure = "ccp_error"
                                validation = common.validate_answer(raw, len(evidence))
                                if validation["ok"]:
                                    validation = {
                                        **validation,
                                        "ok": False,
                                        "failure": failure,
                                        "error": stderr,
                                    }
                            else:
                                validation = common.validate_answer(raw, len(evidence))
                            timing = {
                                "total_wall_ms": round(wall_ms, 1),
                                "model_total_ms": body.get("total_duration", 0) / 1e6,
                                "overhead_ms": round(
                                    max(0.0, wall_ms - body.get("total_duration", 0) / 1e6), 1
                                ),
                                "load_ms": body.get("load_duration", 0) / 1e6,
                                "prompt_eval_ms": body.get("prompt_eval_duration", 0) / 1e6,
                                "prompt_tokens": body.get("prompt_eval_count"),
                                "eval_ms": body.get("eval_duration", 0) / 1e6,
                                "gen_tokens": body.get("eval_count"),
                                "tokens_per_sec": (
                                    round(body["eval_count"] / (body["eval_duration"] / 1e9), 2)
                                    if body.get("eval_count") and body.get("eval_duration")
                                    else None
                                ),
                                "system_bytes": len(system_message.encode("utf-8")),
                                "user_bytes": len(user_message.encode("utf-8")),
                                "evidence_count": len(evidence),
                                "ccp_exit": ccp_exit,
                                "ccp_stdout": completed.stdout,
                                "ccp_stderr": completed.stderr,
                            }
                    scored = score_answer(question, evidence, validation)
                    record = {
                        "question_id": question["id"],
                        "repo": question["repo"],
                        "category": question["category"],
                        "repeat": repeat,
                        "question": question["question"],
                        "raw": raw,
                        "validation_error": validation.get("error"),
                        **scored,
                        "timing": timing,
                        "evidence": [
                            {
                                "id": index + 1,
                                "path": item["path"],
                                "symbol": item.get("symbol"),
                                "start_line": item["start_line"],
                                "end_line": item["end_line"],
                            }
                            for index, item in enumerate(evidence)
                        ],
                        "answer": validation.get("insufficient_evidence") if validation["ok"] else None,
                        "claims": scored["claims"],
                    }
                    records.append(record)
                    print(
                        f"[{model}] {question['id']} failure={record['failure']} "
                        f"exact={record['exact']} coverage={record['fact_coverage']} "
                        f"precision={record['claim_precision']} support={record['evidence_support']}",
                        flush=True,
                    )
            first = [r for r in records if r["repeat"] == 0]
            info["aggregate"] = aggregate(records)
            info["aggregate_repeat0"] = aggregate(first)
            info["timing"] = timing_summary(records)
            info["records"] = records
            report["models"][model] = info
            print(json.dumps({"model": model, "aggregate": info["aggregate"], "timing": info["timing"]}, indent=2))
    finally:
        if proxy is not None:
            proxy.close()

    report["repositories"] = [
        {key: repo[key] for key in ("id", "url", "commit", "license", "language", "loc") if key in repo}
        for repo in benchmark["repositories"]
    ]
    output = Path(args.output)
    common.write_json(output, report)
    print(f"Wrote {output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

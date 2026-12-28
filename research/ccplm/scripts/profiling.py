#!/usr/bin/env python3
"""Profile Ollama timing components, context budgets and CCP provider overhead."""

from __future__ import annotations

import argparse
import json
import statistics
import sys
import time
import urllib.request
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import common  # noqa: E402
import evaluate  # noqa: E402


def ollama_ps() -> list[dict[str, Any]]:
    try:
        with urllib.request.urlopen(common.OLLAMA_ENDPOINT.rstrip("/") + "/api/ps", timeout=15) as response:
            return json.loads(response.read().decode("utf-8")).get("models", [])
    except Exception:  # noqa: BLE001
        return []


def model_memory(model: str) -> dict[str, Any]:
    for item in ollama_ps():
        name = item.get("name", "")
        if name == model or name.startswith(model + ":"):
            return {
                "name": name,
                "size_bytes": item.get("size"),
                "vram_bytes": item.get("size_vram"),
                "context_length": item.get("context_length"),
            }
    return {}


def direct_measurement(
    model: str,
    system: str,
    user: str,
    *,
    num_ctx: int,
    num_predict: int,
    temperature: float,
    seed: int,
) -> dict[str, Any]:
    started = time.perf_counter()
    response = common.ollama_chat(
        model,
        system,
        user,
        options={
            "temperature": temperature,
            "seed": seed,
            "num_ctx": num_ctx,
            "num_predict": num_predict,
        },
    )
    wall = (time.perf_counter() - started) * 1000
    result = {
        "ok": response.get("ok"),
        "wall_ms": round(wall, 1),
        "total_ms": response.get("total_duration_ms"),
        "load_ms": response.get("load_duration_ms"),
        "prompt_tokens": response.get("prompt_eval_count"),
        "prompt_eval_ms": response.get("prompt_eval_duration_ms"),
        "gen_tokens": response.get("eval_count"),
        "eval_ms": response.get("eval_duration_ms"),
        "tokens_per_sec": (
            round(response["eval_count"] / (response["eval_duration_ms"] / 1000), 2)
            if response.get("eval_count") and response.get("eval_duration_ms")
            else None
        ),
        "memory": model_memory(model),
    }
    return result


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--models", default="ccplm-base-15b,ccplm-base-3b,ccplm-base-7b")
    parser.add_argument("--budgets", default="1024,2048,4096,8192")
    parser.add_argument("--output", default=str(common.RESULTS_DIR / "profile.json"))
    parser.add_argument("--temperature", type=float, default=0.0)
    parser.add_argument("--seed", type=int, default=42)
    args = parser.parse_args()

    benchmark = common.load_json(common.BENCHMARK_DIR / "benchmark.json")
    frozen = common.load_json(common.BENCHMARK_DIR / "evidence.json")
    question = next(q for q in benchmark["questions"] if q["id"] == "ccp-context-new")
    evidence = evaluate.hydrate_evidence(question, frozen)
    budgets = [int(value) for value in args.budgets.split(",") if value.strip()]
    results: dict[str, Any] = {
        "hardware": common.load_json(common.CONFIG_DIR / "models.json")["hardware"],
        "question": question["id"],
        "sample_question": question["question"],
        "budgets": {},
        "provider_overhead": {},
    }
    for model in [name.strip() for name in args.models.split(",") if name.strip()]:
        model_budgets: dict[str, Any] = {}
        for budget in budgets:
            context = common.build_context(question["question"], evidence, budget)
            common.ollama_unload(model)
            cold = direct_measurement(
                model,
                context["system"],
                context["user"],
                num_ctx=budget,
                num_predict=common.MAX_OUTPUT_TOKENS,
                temperature=args.temperature,
                seed=args.seed,
            )
            warm_runs = [
                direct_measurement(
                    model,
                    context["system"],
                    context["user"],
                    num_ctx=budget,
                    num_predict=common.MAX_OUTPUT_TOKENS,
                    temperature=args.temperature,
                    seed=args.seed,
                )
                for _ in range(2)
            ]
            model_budgets[str(budget)] = {
                "estimated_prompt_tokens": context["estimated_tokens"],
                "evidence_chunks": len(context["evidence"]),
                "cold": cold,
                "warm": warm_runs,
                "warm_median": {
                    key: statistics.median([run[key] for run in warm_runs if run.get(key) is not None])
                    if any(run.get(key) is not None for run in warm_runs)
                    else None
                    for key in ("wall_ms", "total_ms", "load_ms", "prompt_eval_ms", "eval_ms", "tokens_per_sec")
                },
            }
            print(
                f"[{model}] budget={budget} cold_load={cold['load_ms']} warm={model_budgets[str(budget)]['warm_median']}",
                flush=True,
            )
        results["budgets"][model] = model_budgets

    # CCP provider path overhead for the smallest baseline model.
    model = "ccplm-base-15b"
    proxy = evaluate.OllamaProxy()
    try:
        repo_root = common.ROOT / "repos" / "ccp-bench"
        proxy.take()
        started = time.perf_counter()
        completed = common.run_ccp(
            [
                "explain",
                question["question"],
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
                "4096",
                "--runtime",
                common.ONNX_RUNTIME,
            ],
            timeout=900,
        )
        wall_ms = (time.perf_counter() - started) * 1000
        capture = proxy.take()
        body = (capture or {}).get("body") or {}
        model_total_ms = body.get("total_duration", 0) / 1e6
        results["provider_overhead"][model] = {
            "command": "ccp explain (Ollama provider, hybrid retrieval)",
            "exit_code": completed.returncode,
            "wall_ms": round(wall_ms, 1),
            "model_total_ms": round(model_total_ms, 1),
            "overhead_ms": round(max(0.0, wall_ms - model_total_ms), 1),
            "overhead_fraction": round(max(0.0, wall_ms - model_total_ms) / wall_ms, 4) if wall_ms else None,
            "prompt_tokens": body.get("prompt_eval_count"),
            "gen_tokens": body.get("eval_count"),
            "stdout": completed.stdout,
            "stderr": completed.stderr,
        }
        print("provider overhead:", results["provider_overhead"][model], flush=True)
    finally:
        proxy.close()

    common.write_json(Path(args.output), results)
    print(f"Wrote {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

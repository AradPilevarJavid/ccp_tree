#!/usr/bin/env python3
"""Evaluate a model on the dataset validation split with identical evidence."""

from __future__ import annotations

import argparse
import json
import re
import statistics
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import common  # noqa: E402
import build_dataset  # noqa: E402

STOPWORDS = {
    "the", "a", "an", "and", "or", "of", "to", "in", "is", "it", "that", "this", "for", "on",
    "with", "by", "as", "be", "are", "from", "at", "if", "when", "which", "can", "will", "not",
    "function", "returns", "uses", "into", "its", "has", "have", "does", "do", "or", "also",
}


def tokens(text: str) -> set[str]:
    return {
        token
        for token in re.findall(r"[a-z0-9_]+|[A-Z][A-Za-z0-9_]*", text.lower())
        if len(token) > 2 and token not in STOPWORDS
    }


def f1(reference: str, candidate: str) -> float:
    ref = tokens(reference)
    cand = tokens(candidate)
    if not ref and not cand:
        return 1.0
    if not ref or not cand:
        return 0.0
    common_tokens = len(ref & cand)
    if common_tokens == 0:
        return 0.0
    precision = common_tokens / len(cand)
    recall = common_tokens / len(ref)
    return round(2 * precision * recall / (precision + recall), 4)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--split", choices=["train", "validation"], default="validation")
    parser.add_argument("--data-dir", default=str(common.DATASET_DIR))
    parser.add_argument("--output", required=True)
    parser.add_argument("--limit", type=int, default=0)
    args = parser.parse_args()

    path = Path(args.data_dir) / f"{args.split}.jsonl"
    records_in = [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]
    if args.limit:
        records_in = records_in[: args.limit]
    records_out: list[dict[str, Any]] = []
    for record in records_in:
        context = common.build_context(record["question"], record["evidence"], 4096)
        response = common.ollama_chat(
            args.model,
            context["system"],
            context["user"],
            options={"temperature": 0, "seed": 42, "num_ctx": 4096},
        )
        raw = response.get("content", "")
        validation = common.validate_answer(raw, len(context["evidence"])) if response.get("ok") else {
            "ok": False, "failure": "provider", "error": response.get("error"), "claims": [], "insufficient_evidence": None
        }
        expected_abstain = record["category"] == "insufficient_evidence"
        target_id = record.get("provenance", {}).get("target_evidence_id")
        claims = validation["claims"] if validation["ok"] else []
        reference_text = " ".join(claim["text"] for claim in record["answer"].get("claims", []))
        generated_text = " ".join(claim["text"] for claim in claims)
        issues: list[str] = []
        if claims:
            issues = build_dataset.identifier_issues(claims, context["evidence"])
        target_cited = bool(
            target_id is not None and any(target_id in claim["evidence"] for claim in claims)
        )
        out = {
            "id": record["id"],
            "category": record["category"],
            "expected_abstain": expected_abstain,
            "failure": validation.get("failure"),
            "schema_ok": validation.get("failure") not in {"json_parse", "schema", "provider"},
            "contract_ok": validation["ok"],
            "citation_valid": validation.get("citation_valid", False),
            "abstained": validation.get("insufficient_evidence") if validation["ok"] else None,
            "abstention_correct": (validation.get("insufficient_evidence") == expected_abstain) if validation["ok"] else False,
            "claim_count": len(claims),
            "target_cited": target_cited if not expected_abstain else None,
            "identifier_issues": issues[:5],
            "grounded": bool(claims) and not issues and not any(build_dataset.has_secret(c["text"]) for c in claims),
            "token_f1_vs_reference": f1(reference_text, generated_text) if not expected_abstain else None,
            "claims": claims,
            "raw": raw,
            "timing": {
                "wall_ms": response.get("total_wall_ms"),
                "prompt_tokens": response.get("prompt_eval_count"),
                "gen_tokens": response.get("eval_count"),
                "tokens_per_sec": (
                    round(response["eval_count"] / (response["eval_duration_ms"] / 1000), 2)
                    if response.get("eval_count") and response.get("eval_duration_ms")
                    else None
                ),
            },
        }
        records_out.append(out)
        print(
            f"{record['id']} failure={out['failure']} abst_ok={out['abstention_correct']} "
            f"target={out['target_cited']} grounded={out['grounded']} f1={out['token_f1_vs_reference']}",
            flush=True,
        )

    def mean(values: list[float]) -> float | None:
        return round(statistics.fmean(values), 4) if values else None

    positives = [r for r in records_out if not r["expected_abstain"]]
    negatives = [r for r in records_out if r["expected_abstain"]]
    aggregate = {
        "n": len(records_out),
        "positives": len(positives),
        "negatives": len(negatives),
        "schema_valid_rate": mean([1.0 if r["schema_ok"] else 0.0 for r in records_out]),
        "contract_valid_rate": mean([1.0 if r["contract_ok"] else 0.0 for r in records_out]),
        "citation_valid_rate": mean([1.0 if r["citation_valid"] else 0.0 for r in records_out]),
        "abstention_accuracy": mean([1.0 if r["abstention_correct"] else 0.0 for r in records_out]),
        "abstention_accuracy_negatives": mean([1.0 if r["abstention_correct"] else 0.0 for r in negatives]),
        "abstention_accuracy_positives": mean([1.0 if r["abstention_correct"] else 0.0 for r in positives]),
        "target_citation_rate": mean([1.0 if r["target_cited"] else 0.0 for r in positives]),
        "grounded_claim_rate": mean([1.0 if r["grounded"] else 0.0 for r in positives if r["claim_count"] > 0]),
        "token_f1_vs_reference": mean(
            [r["token_f1_vs_reference"] for r in positives if r["token_f1_vs_reference"] is not None]
        ),
        "mean_claims": mean([r["claim_count"] for r in records_out]),
    }
    report = {
        "model": args.model,
        "split": args.split,
        "aggregate": aggregate,
        "records": records_out,
    }
    common.write_json(Path(args.output), report)
    print(json.dumps(aggregate, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

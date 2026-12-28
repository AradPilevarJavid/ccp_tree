#!/usr/bin/env python3
"""Recompute benchmark metrics from saved raw model replies after rubric edits."""

from __future__ import annotations

import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import common  # noqa: E402
import evaluate  # noqa: E402


def rescore_report(report: dict[str, Any]) -> dict[str, Any]:
    benchmark = common.load_json(common.BENCHMARK_DIR / "benchmark.json")
    frozen = common.load_json(common.BENCHMARK_DIR / "evidence.json")
    questions = {q["id"]: q for q in benchmark["questions"]}
    for model_info in report.get("models", {}).values():
        records = model_info.get("records", [])
        for record in records:
            if record.get("failure") == "context" or "raw" not in record:
                continue
            question = questions[record["question_id"]]
            if record["timing"].get("evidence_count") is not None:
                # e2e records: rebuild evidence metadata from retrieved paths if present
                evidence = record.get("evidence", [])
            else:
                evidence = evaluate.hydrate_evidence(question, frozen)
            validation = common.validate_answer(record["raw"], len(evidence))
            if record.get("failure") in {"provider", "ccp_error"}:
                continue
            scored = evaluate.score_answer(question, evidence, validation)
            recovered = {
                "schema_ok": scored["schema_ok"],
                "contract_ok": scored["contract_ok"],
                "failure": scored["failure"],
                "abstained": scored["abstained"],
                "expected_abstain": scored["expected_abstain"],
                "abstention_correct": scored["abstention_correct"],
                "fact_matches": scored["fact_matches"],
                "fact_coverage": scored["fact_coverage"],
                "claim_count": scored["claim_count"],
                "claims": scored["claims"],
                "claim_precision": scored["claim_precision"],
                "evidence_support": scored["evidence_support"],
                "grounded_claim_rate": scored["grounded_claim_rate"],
                "forbidden_hits": scored["forbidden_hits"],
                "exact": scored["exact"],
                "citation_valid": validation["citation_valid"],
            }
            record.update(recovered)
        model_info["aggregate"] = evaluate.aggregate(records)
        model_info["aggregate_repeat0"] = evaluate.aggregate([r for r in records if r.get("repeat", 0) == 0])
    return report


def main() -> int:
    if len(sys.argv) < 3:
        print("usage: rescore.py INPUT.json OUTPUT.json", file=sys.stderr)
        return 2
    report = common.load_json(Path(sys.argv[1]))
    report = rescore_report(report)
    common.write_json(Path(sys.argv[2]), report)
    for model, info in report["models"].items():
        print(model, info["aggregate"])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

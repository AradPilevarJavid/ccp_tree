#!/usr/bin/env python3
"""Generate REPORT.md from the recorded CCP-LM experiment results."""

from __future__ import annotations

import hashlib
import json
import statistics
import sys
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import common  # noqa: E402


def load(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8")) if path.is_file() else None


def fmt(value: Any, digits: int = 3) -> str:
    if value is None:
        return "n/a"
    if isinstance(value, bool):
        return "yes" if value else "no"
    if isinstance(value, int):
        return f"{value:,}"
    if isinstance(value, float):
        return f"{value:.{digits}f}"
    return str(value)


def aggregate_table(report: dict[str, Any] | None, labels: dict[str, str] | None = None) -> list[str]:
    if not report:
        return ["_Not recorded._"]
    lines = [
        "| Model | Schema | Contract | Citation | Abstention | Fact coverage | Claim precision | Evidence support | Exact | Median wall (ms) | Tokens/s (median) |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]
    for model, info in report["models"].items():
        a = info["aggregate"]
        t = info.get("timing", {})
        label = (labels or {}).get(model, model)
        lines.append(
            "| {label} | {schema} | {contract} | {citation} | {abst} | {cov} | {prec} | {support} | {exact} | {wall} | {tps} |".format(
                label=label,
                schema=fmt(a.get("schema_valid_rate")),
                contract=fmt(a.get("contract_valid_rate")),
                citation=fmt(a.get("citation_valid_rate")),
                abst=fmt(a.get("abstention_accuracy")),
                cov=fmt(a.get("fact_coverage")),
                prec=fmt(a.get("claim_precision")),
                support=fmt(a.get("evidence_support")),
                exact=fmt(a.get("exact_rate")),
                wall=fmt((t.get("total_wall_ms") or {}).get("median"), 0),
                tps=fmt((t.get("tokens_per_sec") or {}).get("median"), 1),
            )
        )
    return lines


def validation_table(name: str, report: dict[str, Any] | None) -> list[str]:
    if not report:
        return [f"- {name}: _not recorded._"]
    a = report["aggregate"]
    return [
        f"- {name}: schema {fmt(a.get('schema_valid_rate'))}, contract {fmt(a.get('contract_valid_rate'))}, "
        f"citation {fmt(a.get('citation_valid_rate'))}, abstention {fmt(a.get('abstention_accuracy'))} "
        f"(negatives {fmt(a.get('abstention_accuracy_negatives'))}, positives {fmt(a.get('abstention_accuracy_positives'))}), "
        f"target citation {fmt(a.get('target_citation_rate'))}, grounded {fmt(a.get('grounded_claim_rate'))}, "
        f"token F1 vs teacher reference {fmt(a.get('token_f1_vs_reference'))}, mean claims {fmt(a.get('mean_claims'), 2)}."
    ]


def gate_results(gates: dict[str, Any], baseline_fixed: Any, final_fixed: Any, validation_baseline: Any, validation_student: Any, profile: Any) -> list[str]:
    if not gates:
        return ["_No predeclared gates recorded._"]
    lines = [
        "| Gate | Target | Measured | Result |",
        "| --- | --- | --- | --- |",
    ]
    checks: list[tuple[str, str, Any]] = []
    vg = gates.get("validation", {})
    if validation_student:
        a = validation_student["aggregate"]
        for key, label in (
            ("schema_valid_rate", "Validation schema valid rate"),
            ("contract_valid_rate", "Validation contract valid rate"),
            ("citation_valid_rate", "Validation citation valid rate"),
            ("abstention_accuracy_negatives", "Validation abstention accuracy on negatives"),
            ("grounded_claim_rate", "Validation grounded claim rate"),
            ("target_citation_rate", "Validation target citation rate"),
        ):
            if key in vg:
                checks.append((label, f">= {vg[key]}", a.get(key)))
        if "token_f1_vs_reference" in vg:
            checks.append(
                ("Validation token F1 vs teacher reference", f">= {vg['token_f1_vs_reference']}", a.get("token_f1_vs_reference"))
            )
    fg = gates.get("held_out", {})
    if final_fixed:
        student = None
        for model in final_fixed["models"]:
            if "student" in model:
                student = final_fixed["models"][model]
        if student:
            a = student["aggregate"]
            t = student.get("timing", {})
            for key, label in (
                ("schema_valid_rate", "Held-out schema valid rate"),
                ("contract_valid_rate", "Held-out contract valid rate"),
                ("citation_valid_rate", "Held-out citation valid rate"),
                ("abstention_accuracy", "Held-out abstention accuracy"),
                ("fact_coverage", "Held-out fixed fact coverage"),
                ("claim_precision", "Held-out claim precision"),
                ("evidence_support", "Held-out evidence support"),
                ("exact_rate", "Held-out exact rate"),
            ):
                if key in fg:
                    checks.append((label, f">= {fg[key]}", a.get(key)))
    for label, target, value in checks:
        passed = False
        if value is not None:
            threshold = float(target.split(">=")[1].strip()) if target.startswith(">=") else float(target.split("<=")[1].strip())
            passed = float(value) >= threshold if target.startswith(">=") else float(value) <= threshold
        lines.append(f"| {label} | {target} | {fmt(value)} | {'PASS' if passed else 'FAIL'} |")
    return lines


def resource_gate_results(final_fixed: Any, baseline_fixed: Any, export: Any, training: Any, gates: dict[str, Any]) -> list[tuple[str, str, Any]]:
    res = gates.get("resources", {})
    checks: list[tuple[str, str, Any]] = []
    if export and export.get("quantized_gguf"):
        gguf = Path(export["quantized_gguf"])
        if gguf.is_file() and "artifact_size_gb_max" in res:
            checks.append(("Resource artifact size (GB)", f"<= {res['artifact_size_gb_max']}", round(gguf.stat().st_size / 1e9, 3)))
    student = None
    base7 = None
    if final_fixed:
        for model in final_fixed["models"]:
            if "student" in model:
                student = final_fixed["models"][model]
    if baseline_fixed and "ccplm-base-7b" in baseline_fixed["models"]:
        base7 = baseline_fixed["models"]["ccplm-base-7b"]
    if student and base7:
        st = student.get("timing", {})
        bt = base7.get("timing", {})
        wall_student = (st.get("total_wall_ms") or {}).get("median")
        wall_7b = (bt.get("total_wall_ms") or {}).get("median")
        if wall_student and wall_7b and "median_wall_vs_7b_max" in res:
            checks.append(("Resource median wall vs 7B (ratio)", f"<= {res['median_wall_vs_7b_max']}", round(wall_student / wall_7b, 3)))
        tps_student = (st.get("tokens_per_sec") or {}).get("median")
        tps_7b = (bt.get("tokens_per_sec") or {}).get("median")
        if tps_student and tps_7b and "tokens_per_sec_vs_7b_min" in res:
            checks.append(("Resource tokens/s vs 7B (ratio)", f">= {res['tokens_per_sec_vs_7b_min']}", round(tps_student / tps_7b, 3)))
    if training and training.get("peak_vram_bytes") is not None and "training_peak_vram_gb_max" in res:
        checks.append(("Resource training peak VRAM (GB)", f"<= {res['training_peak_vram_gb_max']}", round(training["peak_vram_bytes"] / 1e9, 3)))
    return checks


def retrieval_recall(report: dict[str, Any] | None, benchmark: dict[str, Any]) -> dict[str, float]:
    """Fraction of answerable questions whose retrieved evidence overlaps any supporting range."""
    if not report:
        return {}
    questions = {q["id"]: q for q in benchmark["questions"]}
    result: dict[str, float] = {}
    for model, info in report["models"].items():
        hits = 0
        total = 0
        for record in info["records"]:
            if record.get("repeat", 0) != 0:
                continue
            question = questions[record["question_id"]]
            supports = [
                rule
                for fact in question["expected"].get("facts", [])
                for rule in fact.get("support", [])
            ]
            if not supports:
                continue
            total += 1
            retrieved = record.get("evidence", [])
            found = False
            for item in retrieved:
                for rule in supports:
                    if "path" in rule and not __import__("re").search(rule["path"], item["path"]):
                        continue
                    if "line_range" in rule:
                        low, high = rule["line_range"]
                        if not (item["start_line"] <= high and item["end_line"] >= low):
                            continue
                    found = True
                    break
                if found:
                    break
            hits += 1 if found else 0
        result[model] = round(hits / total, 4) if total else 0.0
    return result


def main() -> int:
    root = common.ROOT
    benchmark = load(common.BENCHMARK_DIR / "benchmark.json")
    baseline_fixed = load(common.RESULTS_DIR / "baseline-fixed.json")
    baseline_e2e = load(common.RESULTS_DIR / "baseline-e2e.json")
    final_fixed = load(common.RESULTS_DIR / "final-fixed.json")
    final_e2e = load(common.RESULTS_DIR / "final-e2e.json")
    profile = load(common.RESULTS_DIR / "profile.json")
    dataset_manifest = load(common.DATASET_DIR / "manifest.json")
    validation_baseline = load(common.RESULTS_DIR / "validation-baseline.json")
    validation_student = load(common.RESULTS_DIR / "validation-student.json")
    training = load(common.RESULTS_DIR / "student" / "training_config.json")
    export = load(common.RESULTS_DIR / "export.json")
    gates = load(common.CONFIG_DIR / "gates.json")
    models_config = load(common.CONFIG_DIR / "models.json")

    categories: dict[str, int] = {}
    for question in benchmark["questions"]:
        categories[question["category"]] = categories.get(question["category"], 0) + 1
    variants = [q for q in benchmark["questions"] if q.get("variant")]

    lines: list[str] = []
    lines.append("# CCP-LM experiment report")
    lines.append("")
    lines.append("This report records the CCP-LM research track in `research/ccplm/`. It is separate from the Cargo build and the default CCP runtime. The model is optional. A clean CCP installation does not depend on it.")
    lines.append("")
    lines.append("## Summary")
    lines.append("")
    lines.append("- Goal: test whether a small, task-trained local model can explain retrieved CCP evidence with valid citations, useful coverage and lower cost than a 7B general coding model.")
    lines.append("- Result: see the gate table and final held-out evaluation below. The decision follows the predeclared gates, not a post-hoc claim.")
    lines.append("")

    lines.append("## Hardware and runtime")
    lines.append("")
    hw = models_config["hardware"]
    lines.append(f"- GPU present: {hw.get('gpu')} ({hw.get('vram_gb')} GB VRAM), driver {hw.get('driver')}, system CUDA {hw.get('cuda')}.")
    lines.append(f"- Ollama: {hw.get('ollama')}. **The installed Ollama package has no GPU backend** (no CUDA/ROCm libraries under `/usr/lib/ollama`). `/api/ps` reported `size_vram=0`, so all provider and benchmark measurements in this report are CPU-only. No Ollama model was offloaded to the GPU.")
    lines.append("- PyTorch 2.6.0+cu124 did see the GPU, so supervised training used the RTX 3050. Peak training VRAM is reported below.")
    lines.append("- ONNX Runtime 1.32.0 (`/usr/lib/libonnxruntime.so`) and the pinned Jina embeddings model were used for hybrid retrieval.")
    lines.append("")

    lines.append("## Milestone 1 — Baseline and evaluation")
    lines.append("")
    lines.append(f"Benchmark version `{benchmark['version']}` has {len(benchmark['questions'])} questions across {len(benchmark['repositories'])} pinned repositories: " + ", ".join(f"`{r['id']}` ({r['language']}, {r['loc']:,} LOC, {r['license']})" for r in benchmark["repositories"]) + ".")
    lines.append("")
    lines.append("Categories: " + ", ".join(f"{key} ({count})" for key, count in sorted(categories.items())) + f". Variants: {', '.join(q['id'] + ' [' + q['variant'] + ']' for q in variants)}.")
    lines.append("")
    lines.append("Evidence chunks are frozen in `benchmark/evidence.json` (resolved from the pinned index with SHA-256 hashes). Fixed-evidence mode mirrors `Context::new` and the existing validator. End-to-end mode runs the real `ccp explain` binary through a loopback Ollama proxy that records the exact prompt and timings.")
    lines.append("")
    lines.append("The scoring rubric is deterministic: each question declares required supported observations, matching patterns and supporting evidence ranges. It measures JSON/schema validity, contract validity, citation validity, fact coverage, claim precision, evidence support, abstention accuracy and exact answers. An existing evidence ID is not counted as support unless the cited chunk matches the expected support range.")
    lines.append("")
    lines.append("### Held-out fixed-evidence baselines")
    lines.append("")
    lines.extend(aggregate_table(baseline_fixed))
    lines.append("")
    if baseline_e2e:
        lines.append("### Held-out end-to-end baselines (real `ccp explain`, hybrid retrieval)")
        lines.append("")
        lines.extend(aggregate_table(baseline_e2e))
        lines.append("")
        recall = retrieval_recall(baseline_e2e, benchmark)
        lines.append("Retrieval evidence recall (question-level, retrieved chunk overlaps any expected supporting range): " + ", ".join(f"`{model}` {value:.3f}" for model, value in recall.items()) + ". Recall is reported separately from explanation quality.")
        lines.append("")
    lines.append("Representative baseline observations:")
    lines.append("")
    if baseline_fixed:
        for model in baseline_fixed["models"]:
            info = baseline_fixed["models"][model]
            records = info["records"]
            placeholder = sum(1 for r in records if "One supported observation" in r.get("raw", ""))
            abstain_wrong = [r["question_id"] for r in records if r["abstention_correct"] is False]
            exact = [r["question_id"] for r in records if r["exact"]]
            lines.append(f"- `{model}`: {placeholder}/{len(records)} replies contain the schema placeholder text; {len(abstain_wrong)} wrong abstention decisions; exact answers: {', '.join(exact) if exact else 'none'}.")
    lines.append("- The 7B model gives precise, grounded claims when it answers, but abstains on many answerable questions. The 3B baseline often echoes the schema placeholder. The 1.5B baseline produces short claims with low coverage.")
    lines.append("")

    lines.append("## Milestone 2 — Inference efficiency and dataset preparation")
    lines.append("")
    if profile:
        lines.append("Timing components were measured with Ollama `/api/chat` (cold load after unload, then warm repeats). All values are CPU-only as noted above.")
        lines.append("")
        lines.append("| Model | Budget | Cold load (ms) | Warm median wall (ms) | Warm prompt eval (ms) | Warm eval (ms) | Warm tokens/s | Process size (MB) | VRAM (MB) |")
        lines.append("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |")
        for model, budgets in profile["budgets"].items():
            for budget, data in budgets.items():
                cold = data["cold"]
                warm = data["warm_median"]
                memory = cold.get("memory") or {}
                lines.append(
                    f"| {model} | {budget} | {fmt(cold.get('load_ms'), 0)} | {fmt(warm.get('wall_ms'), 0)} | "
                    f"{fmt(warm.get('prompt_eval_ms'), 0)} | {fmt(warm.get('eval_ms'), 0)} | {fmt(warm.get('tokens_per_sec'), 1)} | "
                    f"{fmt((memory.get('size_bytes') or 0) / 1e6, 1)} | {fmt((memory.get('vram_bytes') or 0) / 1e6, 1)} |"
                )
        lines.append("")
        for model, data in profile.get("provider_overhead", {}).items():
            lines.append(f"- CCP provider path (`{model}`): wall {fmt(data.get('wall_ms'), 0)} ms, model total {fmt(data.get('model_total_ms'), 0)} ms, non-model overhead {fmt(data.get('overhead_ms'), 0)} ms ({fmt((data.get('overhead_fraction') or 0) * 100, 1)}%).")
        lines.append("- The non-model overhead is small relative to model time on this CPU-only setup. A separate llama.cpp provider was therefore not proposed or built; the profiling script stays outside the default build.")
        lines.append("- The prompt/evidence selection code was left unchanged to preserve the existing contract and validator. Context budgets 1024, 4096 and 8192 all ran without context errors; the 4096 default fits the 6 GB class target in process memory.")
    else:
        lines.append("_Profile results not recorded._")
    lines.append("")
    if dataset_manifest:
        lines.append("### Pilot dataset")
        lines.append("")
        lines.append(f"Teacher: `{dataset_manifest['teacher']}` (local 7B proxy; Qwen3-Coder-Next was not available on the 6 GB device). Splits are by repository with no benchmark repository overlap. Specification: `dataset/SPEC.md`.")
        lines.append("")
        lines.append("Splits: " + ", ".join(f"{k}={v}" for k, v in dataset_manifest["splits"].items()) + ".")
        lines.append("")
        lines.append("| Repo | Split | Candidates | Attempts | Positives | Negatives |")
        lines.append("| --- | --- | ---: | ---: | ---: | ---: |")
        for row in dataset_manifest["rows"]:
            lines.append(f"| {row['repo']} | {row['split']} | {row['selected_candidates']} | {row['attempts']} | {row['positives']} | {row['negatives']} |")
        lines.append("")
        lines.append("Rejections: " + ", ".join(f"{k}: {v}" for k, v in sorted(dataset_manifest.get("rejections", {}).items())) + ".")
        lines.append("")
        lines.append("Verification: existing CCP answer validator, target-citation check, identifier-grounding check, secret-pattern scan, and question/claim deduplication. Negative examples remove the target chunk and expect abstention. Review status is `automated-only`; human review is required before any dataset release. The pilot is smaller than the 1,000–5,000 target because local 7B generation on CPU is slow; expansion is later work.")
    else:
        lines.append("_Dataset manifest not recorded._")
    lines.append("")

    lines.append("## Milestone 3 — Student training and export")
    lines.append("")
    if validation_baseline or validation_student:
        lines.append("Validation split (disjoint repositories, fixed evidence, identical settings):")
        lines.append("")
        lines.extend(validation_table("Untouched 1.5B student", validation_baseline))
        lines.extend(validation_table("Fine-tuned 1.5B student", validation_student))
        lines.append("")
    if training:
        lines.append(f"- Base: `{training['base']}` at revision `{training['base_revision']}`; QLoRA 4-bit NF4, rank {training['lora']['r']}, alpha {training['lora']['alpha']}, dropout {training['lora']['dropout']}, targets {', '.join(training['lora']['target_modules'])}.")
        hp = training["hyperparameters"]
        lines.append(f"- Hyperparameters: {hp['epochs']} epochs, lr {hp['learning_rate']}, gradient accumulation {hp['gradient_accumulation']}, max length {hp['max_length']}, seed {hp['seed']}, cosine schedule with warmup, gradient checkpointing.")
        lines.append(f"- Data: {training['data']['train_rows']} train rows, {training['data']['validation_rows']} validation rows; skipped for length/format: train {training['data']['train_skipped']}, validation {training['data']['validation_skipped']}; token length min/mean/max {training['data']['train_token_length']['min']}/{training['data']['train_token_length']['mean']}/{training['data']['train_token_length']['max']}.")
        lines.append(f"- Environment: PyTorch {training['environment']['torch']} CUDA {training['environment']['cuda']} on {training['environment']['gpu']}; peak training VRAM {fmt((training.get('peak_vram_bytes') or 0) / 1e6, 0)} MB (reserved {fmt((training.get('peak_vram_reserved_bytes') or 0) / 1e6, 0)} MB); training time {fmt(training.get('train_sec'), 0)} s.")
        epochs = [item for item in training["history"] if "val_loss" in item]
        if epochs:
            lines.append("- Validation loss by epoch: " + ", ".join(f"epoch {item['epoch']}: {item['val_loss']}" for item in epochs) + ".")
    else:
        lines.append("_Training configuration not recorded._")
    lines.append("")
    if export:
        lines.append(f"- Export: merged adapter and converted with llama.cpp commit `{export.get('llama_cpp_commit')}`; quantized `{export.get('quantized_gguf')}`; Ollama model `{export.get('ollama_model')}`.")
        gguf = Path(export.get("quantized_gguf", ""))
        if gguf.is_file():
            lines.append(f"- Artifact: {gguf.stat().st_size / 1e9:.2f} GB, SHA-256 `{hashlib.sha256(gguf.read_bytes()).hexdigest()}`.")
    else:
        lines.append("_Export record not recorded._")
    lines.append("")

    lines.append("## Milestone 4 — Held-out evaluation, gates and release decision")
    lines.append("")
    if gates:
        lines.append("Predeclared gates (frozen in `config/gates.json` before final held-out evaluation):")
        lines.append("")
        lines.append("```json")
        lines.append(json.dumps(gates, indent=2))
        lines.append("```")
        lines.append("")
        gate_lines = gate_results(gates, baseline_fixed, final_fixed, validation_baseline, validation_student, profile)
        lines.extend(gate_lines)
        for label, target, value in resource_gate_results(final_fixed, baseline_fixed, export, training, gates):
            threshold = float(target.split(">=")[1].strip()) if target.startswith(">=") else float(target.split("<=")[1].strip())
            passed = float(value) >= threshold if target.startswith(">=") else float(value) <= threshold
            lines.append(f"| {label} | {target} | {fmt(value)} | {'PASS' if passed else 'FAIL'} |")
        lines.append("")
        passed_gates = sum(1 for line in gate_lines if "| PASS |" in line)
        failed_gates = sum(1 for line in gate_lines if "| FAIL |" in line)
        if failed_gates == 0 and passed_gates > 0:
            lines.append("Decision: all predeclared validation and held-out gates passed. The student may be offered as an optional locally installed model, still subject to human review and license compatibility; it is not the default provider.")
        else:
            lines.append(f"Decision: {failed_gates} predeclared gates failed. The student is not recommended for release or as a default model. This report and the local artifact are kept for review only. Use it at most as an explicitly installed experiment.")
        lines.append("")
    if final_fixed:
        lines.append("### Final held-out fixed-evidence results")
        lines.append("")
        lines.extend(aggregate_table(final_fixed))
        lines.append("")
    if final_e2e:
        lines.append("### Final held-out end-to-end results")
        lines.append("")
        lines.extend(aggregate_table(final_e2e))
        lines.append("")
        recall = retrieval_recall(final_e2e, benchmark)
        lines.append("Retrieval evidence recall (question-level): " + ", ".join(f"`{model}` {value:.3f}" for model, value in recall.items()) + ".")
        lines.append("")
    if final_fixed:
        for model, info in final_fixed["models"].items():
            if "student" not in model:
                continue
            fails = [r for r in info["records"] if not r["exact"]]
            lines.append(f"Representative student failures ({len(fails)} non-exact records; first 8):")
            lines.append("")
            for record in fails[:8]:
                lines.append(f"- `{record['question_id']}`: failure={record['failure']}, coverage={fmt(record['fact_coverage'])}, precision={fmt(record['claim_precision'])}, abstained={record['abstained']}, expected_abstain={record['expected_abstain']}; raw: `{record.get('raw', '')[:160].replace(chr(10), ' ')}`")
            lines.append("")
    lines.append("## Limitations and later work")
    lines.append("")
    lines.append("- All Ollama inference measurements are CPU-only because the installed Ollama package lacks a GPU backend. GPU latency, VRAM use during inference and GPU offloading behavior remain unmeasured on the reference RTX 3050.")
    lines.append("- The pilot dataset is small, teacher-generated and not human-reviewed. The local 7B teacher is a proxy, not ground truth. Regenerate or expand to 1,000–5,000 reviewed examples before any release.")
    lines.append("- The deterministic rubric rewards expected observations and may miss valid paraphrases. Report raw failures and review examples manually before drawing strong quality conclusions.")
    lines.append("- Follow-up work: retrieval and chunk-selection improvements measured separately; larger reviewed datasets; distillation from a stronger teacher; alternative students; GPU-enabled profiling; native provider only if measurements justify it.")
    lines.append("")
    lines.append("No release version, performance claim or training deadline is committed by this report.")
    lines.append("")

    output = common.ROOT / "REPORT.md"
    output.write_text("\n".join(lines), encoding="utf-8")
    print(f"Wrote {output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

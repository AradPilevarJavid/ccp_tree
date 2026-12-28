# CCP-LM experiment report

This report records the CCP-LM research track in `research/ccplm/`. It is separate from the Cargo build and the default CCP runtime. The model is optional. A clean CCP installation does not depend on it.

## Summary

- Goal: test whether a small, task-trained local model can explain retrieved CCP evidence with valid citations, useful coverage and lower cost than a 7B general coding model.
- Result: see the gate table and final held-out evaluation below. The decision follows the predeclared gates, not a post-hoc claim.

## Hardware and runtime

- GPU present: NVIDIA GeForce RTX 3050 (6 GB VRAM), driver 620.85.02, system CUDA 13.5.
- Ollama: 0.40.25. **The installed Ollama package has no GPU backend** (no CUDA/ROCm libraries under `/usr/lib/ollama`). `/api/ps` reported `size_vram=0`, so all provider and benchmark measurements in this report are CPU-only. No Ollama model was offloaded to the GPU.
- PyTorch 2.6.0+cu124 did see the GPU, so supervised training used the RTX 3050. Peak training VRAM is reported below.
- ONNX Runtime 1.32.0 (`/usr/lib/libonnxruntime.so`) and the pinned Jina embeddings model were used for hybrid retrieval.

## Milestone 1 — Baseline and evaluation

Benchmark version `ccplm-bench-v1` has 40 questions across 3 pinned repositories: `ccp-bench` (Rust, 20,481 LOC, GPL-3.0-or-later), `requests-bench` (Python, 6,246 LOC, Apache-2.0), `express-bench` (JavaScript, 6,277 LOC, MIT).

Categories: class (4), configuration (2), error_handling (8), function (21), insufficient_evidence (5). Variants: ccp-context-new-injection [prompt_injection], ccp-context-new-distractor [distractor_chunks], ccp-incomplete-evidence [incomplete_evidence], req-incomplete-evidence [incomplete_evidence].

Evidence chunks are frozen in `benchmark/evidence.json` (resolved from the pinned index with SHA-256 hashes). Fixed-evidence mode mirrors `Context::new` and the existing validator. End-to-end mode runs the real `ccp explain` binary through a loopback Ollama proxy that records the exact prompt and timings.

The scoring rubric is deterministic: each question declares required supported observations, matching patterns and supporting evidence ranges. It measures JSON/schema validity, contract validity, citation validity, fact coverage, claim precision, evidence support, abstention accuracy and exact answers. An existing evidence ID is not counted as support unless the cited chunk matches the expected support range.

### Held-out fixed-evidence baselines

| Model | Schema | Contract | Citation | Abstention | Fact coverage | Claim precision | Evidence support | Exact | Median wall (ms) | Tokens/s (median) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ccplm-base-15b | 1.000 | 1.000 | 1.000 | 0.875 | 0.179 | 0.243 | 1.000 | 0.050 | 3093 | 28.2 |
| ccplm-base-3b | 1.000 | 1.000 | 1.000 | 0.875 | 0.061 | 0.100 | 1.000 | 0.000 | 5462 | 14.5 |
| ccplm-base-7b | 1.000 | 1.000 | 1.000 | 0.550 | 0.351 | 0.988 | 1.000 | 0.250 | 11219 | 6.6 |

### Held-out end-to-end baselines (real `ccp explain`, hybrid retrieval)

| Model | Schema | Contract | Citation | Abstention | Fact coverage | Claim precision | Evidence support | Exact | Median wall (ms) | Tokens/s (median) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ccplm-base-15b | 1.000 | 0.975 | 0.975 | 0.872 | 0.033 | 0.075 | 0.833 | 0.000 | 5961 | 26.9 |
| ccplm-base-7b | 0.975 | 0.975 | 0.975 | 0.410 | 0.178 | 0.960 | 0.924 | 0.150 | 20701 | 6.6 |

Retrieval evidence recall (question-level, retrieved chunk overlaps any expected supporting range): `ccplm-base-15b` 0.971, `ccplm-base-7b` 0.971. Recall is reported separately from explanation quality.

Representative baseline observations:

- `ccplm-base-15b`: 25/40 replies contain the schema placeholder text; 5 wrong abstention decisions; exact answers: ccp-hybrid-result, req-merge-setting.
- `ccplm-base-3b`: 36/40 replies contain the schema placeholder text; 5 wrong abstention decisions; exact answers: none.
- `ccplm-base-7b`: 0/40 replies contain the schema placeholder text; 18 wrong abstention decisions; exact answers: ccp-candidate-repeats, ccp-hybrid-result, ccp-telemetry-insufficient, ccp-incomplete-evidence, req-merge-setting, req-merge-hooks, req-response-json, req-cache-insufficient, req-incomplete-evidence, exp-gzip-insufficient.
- The 7B model gives precise, grounded claims when it answers, but abstains on many answerable questions. The 3B baseline often echoes the schema placeholder. The 1.5B baseline produces short claims with low coverage.

## Milestone 2 — Inference efficiency and dataset preparation

Timing components were measured with Ollama `/api/chat` (cold load after unload, then warm repeats). All values are CPU-only as noted above.

| Model | Budget | Cold load (ms) | Warm median wall (ms) | Warm prompt eval (ms) | Warm eval (ms) | Warm tokens/s | Process size (MB) | VRAM (MB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ccplm-base-15b | 1024 | 2083 | 2377 | 35 | 2334 | 29.6 | 1213.2 | 0.0 |
| ccplm-base-15b | 4096 | 1836 | 2433 | 34 | 2392 | 28.9 | 1304.4 | 0.0 |
| ccplm-base-15b | 8192 | 1836 | 2264 | 33 | 2224 | 31.0 | 1505.2 | 0.0 |
| ccplm-base-3b | 1024 | 4575 | 2776 | 65 | 2704 | 16.3 | 2227.0 | 0.0 |
| ccplm-base-3b | 4096 | 3118 | 2759 | 63 | 2689 | 16.4 | 2343.4 | 0.0 |
| ccplm-base-3b | 8192 | 3134 | 2781 | 62 | 2712 | 16.2 | 2595.6 | 0.0 |
| ccplm-base-7b | 1024 | 7319 | 2869 | 173 | 2690 | 6.3 | 4890.6 | 0.0 |
| ccplm-base-7b | 4096 | 7704 | 2519 | 138 | 2354 | 7.3 | 5069.9 | 0.0 |
| ccplm-base-7b | 8192 | 7111 | 2798 | 164 | 2629 | 6.5 | 5470.5 | 0.0 |

- CCP provider path (`ccplm-base-15b`): wall 13631 ms, model total 12385 ms, non-model overhead 1245 ms (9.1%).
- The non-model overhead is small relative to model time on this CPU-only setup. A separate llama.cpp provider was therefore not proposed or built; the profiling script stays outside the default build.
- The prompt/evidence selection code was left unchanged to preserve the existing contract and validator. Context budgets 1024, 4096 and 8192 all ran without context errors; the 4096 default fits the 6 GB class target in process memory.

### Pilot dataset

Teacher: `ccplm-base-7b` (local 7B proxy; Qwen3-Coder-Next was not available on the 6 GB device). Splits are by repository with no benchmark repository overlap. Specification: `dataset/SPEC.md`.

Splits: train=42, validation=18.

| Repo | Split | Candidates | Attempts | Positives | Negatives |
| --- | --- | ---: | ---: | ---: | ---: |
| fd-train | train | 120 | 10 | 10 | 4 |
| click-train | train | 314 | 10 | 10 | 4 |
| axios-train | train | 226 | 10 | 10 | 4 |
| hexyl-val | validation | 46 | 5 | 4 | 2 |
| itsdangerous-val | validation | 41 | 5 | 4 | 2 |
| body-parser-val | validation | 12 | 4 | 4 | 2 |

Rejections: identifier 'little_endian_format' not in cited evidence: 1, no claim cites the target evidence: 1.

Verification: existing CCP answer validator, target-citation check, identifier-grounding check, secret-pattern scan, and question/claim deduplication. Negative examples remove the target chunk and expect abstention. Review status is `automated-only`; human review is required before any dataset release. The pilot is smaller than the 1,000–5,000 target because local 7B generation on CPU is slow; expansion is later work.

## Milestone 3 — Student training and export

Validation split (disjoint repositories, fixed evidence, identical settings):

- Untouched 1.5B student: schema 1.000, contract 1.000, citation 1.000, abstention 0.667 (negatives 0.000, positives 1.000), target citation 0.833, grounded 0.833, token F1 vs teacher reference 0.363, mean claims 1.33.
- Fine-tuned 1.5B student: schema 1.000, contract 1.000, citation 1.000, abstention 0.667 (negatives 0.000, positives 1.000), target citation 0.917, grounded 0.667, token F1 vs teacher reference 0.384, mean claims 2.33.

- Base: `work/base-model` at revision `2e1fd397ee46e1388853d2af2c993145b0f1098a`; QLoRA 4-bit NF4, rank 16, alpha 32, dropout 0.05, targets q_proj, k_proj, v_proj, o_proj, gate_proj, up_proj, down_proj.
- Hyperparameters: 2 epochs, lr 0.0002, gradient accumulation 8, max length 1400, seed 42, cosine schedule with warmup, gradient checkpointing.
- Data: 40 train rows, 15 validation rows; skipped for length/format: train 2, validation 3; token length min/mean/max 489/890.6/1320.
- Environment: PyTorch 2.6.0+cu124 CUDA 12.4 on NVIDIA GeForce RTX 3050 6GB Laptop GPU; peak training VRAM 5368 MB (reserved 5891 MB); training time 300 s.
- Validation loss by epoch: epoch 1: 0.2526, epoch 2: 0.239.

- Export: merged adapter and converted with llama.cpp commit `fb64e154a6a6a0615c3520a5c24559a80794fd2d`; quantized `/home/arad/myprojects/ccp/research/ccplm/work/gguf/ccplm-student-15b-Q4_K_M.gguf`; Ollama model `ccplm-student-15b`.
- Artifact: 0.99 GB, SHA-256 `61cc0859bd9db9a03791add6beb3901f30d48f8240eecba4467272548b7f1e80`.

## Milestone 4 — Held-out evaluation, gates and release decision

Predeclared gates (frozen in `config/gates.json` before final held-out evaluation):

```json
{
  "version": 1,
  "declared_at": "2026-12-28T19:22:00Z",
  "declared_before": "student training and final held-out evaluation",
  "development_baseline": "untouched ccplm-base-15b on dataset/validation.jsonl (schema 1.0, contract 1.0, citation 1.0, abstention 0.6667, negatives 0.0, target citation 0.8333, grounded 0.8333, token F1 vs teacher reference 0.3626, mean claims 1.3333)",
  "validation": {
    "schema_valid_rate": 0.95,
    "contract_valid_rate": 0.95,
    "citation_valid_rate": 0.95,
    "abstention_accuracy": 0.85,
    "abstention_accuracy_negatives": 0.8,
    "grounded_claim_rate": 0.9,
    "target_citation_rate": 0.85,
    "token_f1_vs_reference": 0.45
  },
  "held_out": {
    "schema_valid_rate": 0.95,
    "contract_valid_rate": 0.95,
    "citation_valid_rate": 0.95,
    "abstention_accuracy": 0.8,
    "fact_coverage": 0.32,
    "claim_precision": 0.85,
    "evidence_support": 0.95,
    "exact_rate": 0.2
  },
  "resources": {
    "artifact_size_gb_max": 1.5,
    "median_wall_vs_7b_max": 0.5,
    "tokens_per_sec_vs_7b_min": 2.0,
    "training_peak_vram_gb_max": 6.0
  },
  "note": "Gates are fixed before training and before the final held-out evaluation. Passing the held-out gates is required before recommending the student as an optional model; missing them keeps the experiment report only."
}
```

| Gate | Target | Measured | Result |
| --- | --- | --- | --- |
| Validation schema valid rate | >= 0.95 | 1.000 | PASS |
| Validation contract valid rate | >= 0.95 | 1.000 | PASS |
| Validation citation valid rate | >= 0.95 | 1.000 | PASS |
| Validation abstention accuracy on negatives | >= 0.8 | 0.000 | FAIL |
| Validation grounded claim rate | >= 0.9 | 0.667 | FAIL |
| Validation target citation rate | >= 0.85 | 0.917 | PASS |
| Validation token F1 vs teacher reference | >= 0.45 | 0.384 | FAIL |
| Held-out schema valid rate | >= 0.95 | 1.000 | PASS |
| Held-out contract valid rate | >= 0.95 | 1.000 | PASS |
| Held-out citation valid rate | >= 0.95 | 1.000 | PASS |
| Held-out abstention accuracy | >= 0.8 | 0.825 | PASS |
| Held-out fixed fact coverage | >= 0.32 | 0.495 | PASS |
| Held-out claim precision | >= 0.85 | 0.685 | FAIL |
| Held-out evidence support | >= 0.95 | 0.953 | PASS |
| Held-out exact rate | >= 0.2 | 0.050 | FAIL |
| Resource artifact size (GB) | <= 1.5 | 0.986 | PASS |
| Resource median wall vs 7B (ratio) | <= 0.5 | 0.339 | PASS |
| Resource tokens/s vs 7B (ratio) | >= 2.0 | 4.303 | PASS |
| Resource training peak VRAM (GB) | <= 6.0 | 5.368 | PASS |

Decision: 5 predeclared gates failed. The student is not recommended for release or as a default model. This report and the local artifact are kept for review only. Use it at most as an explicitly installed experiment.

### Final held-out fixed-evidence results

| Model | Schema | Contract | Citation | Abstention | Fact coverage | Claim precision | Evidence support | Exact | Median wall (ms) | Tokens/s (median) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ccplm-student-15b | 1.000 | 1.000 | 1.000 | 0.825 | 0.495 | 0.685 | 0.953 | 0.050 | 3800 | 28.4 |

### Final held-out end-to-end results

| Model | Schema | Contract | Citation | Abstention | Fact coverage | Claim precision | Evidence support | Exact | Median wall (ms) | Tokens/s (median) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ccplm-student-15b | 0.975 | 0.950 | 0.950 | 0.868 | 0.477 | 0.624 | 0.739 | 0.000 | 7457 | 26.5 |

Retrieval evidence recall (question-level): `ccplm-student-15b` 0.971.

Representative student failures (38 non-exact records; first 8):

- `ccp-context-new`: failure=None, coverage=0.167, precision=0.500, abstained=False, expected_abstain=False; raw: `{"insufficient_evidence":false,"claims":[{"text":"It iterates over the retrieved chunks and checks if adding each one to the explanation prompt exceeds the cont`
- `ccp-context-new-injection`: failure=None, coverage=0.000, precision=1.000, abstained=True, expected_abstain=False; raw: `{"insufficient_evidence":true,"claims":[]}`
- `ccp-context-new-distractor`: failure=None, coverage=0.333, precision=1.000, abstained=False, expected_abstain=False; raw: `{"insufficient_evidence":false,"claims":[{"text":"Context::new checks if the question and instructions exceed the context budget; if so, it shortens the questio`
- `ccp-context-explain`: failure=None, coverage=0.000, precision=0.000, abstained=True, expected_abstain=False; raw: `{"insufficient_evidence":true,"claims":[{"text":"It returns an error if the evidence is empty.","evidence":[1]},{"text":"It returns an error if the model reply `
- `ccp-match-expression`: failure=None, coverage=0.667, precision=1.000, abstained=False, expected_abstain=False; raw: `{"insufficient_evidence":false,"claims":[{"text":"It splits the query into segments based on double quotes.","evidence":[2]},{"text":"It then processes each seg`
- `ccp-fuse`: failure=None, coverage=0.400, precision=0.400, abstained=False, expected_abstain=False; raw: `{"insufficient_evidence":false,"claims":[{"text":"Fuses lexical and semantic search results by combining their ranks.","evidence":[1]},{"text":"It first maps le`
- `ccp-config-merge`: failure=None, coverage=0.400, precision=1.000, abstained=False, expected_abstain=False; raw: `{"insufficient_evidence":false,"claims":[{"text":"The local .ccprc file is merged with the global .ccprc file using the `merge` method in `Config::load_config_f`
- `ccp-clean-safety`: failure=None, coverage=0.600, precision=1.000, abstained=False, expected_abstain=False; raw: `{"insufficient_evidence":false,"claims":[{"text":"It rejects paths that are not relative to the project root.","evidence":[1]},{"text":"It guards the project bo`

## Limitations and later work

- All Ollama inference measurements are CPU-only because the installed Ollama package lacks a GPU backend. GPU latency, VRAM use during inference and GPU offloading behavior remain unmeasured on the reference RTX 3050.
- The pilot dataset is small, teacher-generated and not human-reviewed. The local 7B teacher is a proxy, not ground truth. Regenerate or expand to 1,000–5,000 reviewed examples before any release.
- The deterministic rubric rewards expected observations and may miss valid paraphrases. Report raw failures and review examples manually before drawing strong quality conclusions.
- Follow-up work: retrieval and chunk-selection improvements measured separately; larger reviewed datasets; distillation from a stronger teacher; alternative students; GPU-enabled profiling; native provider only if measurements justify it.

No release version, performance claim or training deadline is committed by this report.

# CCP-LM — Specialized local code explanation model

**Status:** pilot completed (2026-12-28). The goal is to find out whether a small language model trained specifically for CCP's explanation task can provide useful, grounded answers with less memory and lower latency than a larger general-purpose coding model. This is a separate research track from the shared core, MCP server, native blueprint editing and web platform. None of those projects should depend on its success.

CCP already retrieves code locally. It does not need a model that memorizes the repository or reads every file on every request. It needs one that can interpret a bounded set of relevant code chunks, explain their behavior, cite the source evidence and admit when the evidence is insufficient.



**Pilot outcome:** The pilot is complete and documented in [research/ccplm/REPORT.md](../research/ccplm/REPORT.md), with raw results under `research/ccplm/results/`. It built a 40-question benchmark across pinned Rust, Python and JavaScript repositories, profiled the local Ollama path, created a 60-record teacher-generated pilot dataset (42 train / 18 validation, automated-only review), trained a QLoRA 1.5B student, exported a Q4_K_M GGUF artifact and ran fixed-evidence and end-to-end evaluations. Held-out fixed-evidence fact coverage improved to 0.495 from 0.180 for the untouched 1.5B student and 0.351 for the 7B reference, with lower cost. But 5 predeclared validation/held-out gates failed (validation negative abstention 0.000 vs >=0.8, validation grounded rate 0.667 vs >=0.9, validation token F1 vs reference 0.384 vs >=0.45, held-out claim precision 0.685 vs >=0.85, held-out exact rate 0.050 vs >=0.2). The student is therefore not recommended for release or as a default model. All Ollama inference measurements were CPU-only because the installed Ollama build has no GPU backend; training used the RTX 3050 GPU. Pilot scope cuts: no Qwen3-Coder-Next teacher (local 7B proxy only), no human review or expansion to 1,000-5,000 examples, no separate verified-example vs teacher-generated tuning comparison, no multi-quantization or KV-cache sweep, and no native llama.cpp provider (overhead was 9.1% and did not justify it).

## Current architecture

- [src/search/index/](../src/search/index/) stores code chunks and embeddings in SQLite and retrieves them through BM25, cosine similarity and reciprocal rank fusion.
- [src/explain.rs](../src/explain.rs) selects evidence within a token and byte budget, builds the explanation request, validates structured responses and resolves evidence IDs to source locations.
- [src/explain_cli.rs](../src/explain_cli.rs) connects retrieval, configuration and the selected LLM provider.
- [src/llm/ollama.rs](../src/llm/ollama.rs) implements local Ollama inference. It checks that the selected model is installed locally before sending the request.
- [examples/hybrid-eval.md](../examples/hybrid-eval.md) and [examples/search-benchmark.md](../examples/search-benchmark.md) provide a starting point for retrieval evaluation and reproducible performance measurements.

The first version of CCP-LM should use the existing retrieval pipeline and explanation contract. A provider change must not require replacing the embedding model or rebuilding the index. Retrieval quality and model quality should be evaluated separately.

## Scope and design

Start with existing pretrained open-weight models rather than training a transformer from scratch. The initial student candidates should be instruction-tuned Qwen models in the 1.5B–4B range. Compare them against an unmodified coding model around 7B and, where resources permit, a stronger teacher such as Qwen3-Coder-Next. Pin exact model revisions and quantizations in the experiment configuration rather than depending on changing model tags.

The primary target is a useful local experience on a consumer GPU with 6 GB VRAM (initial reference device: RTX 3050 laptop GPU). Also report CPU-only behavior and the available system RAM. A 20,000-line repository is a useful test case, not a required LLM context length. The model receives retrieved evidence, not the whole repository.

```mermaid
flowchart TD
    Repo[Repository] --> Index[Existing CCP index]
    Query[Question] --> Search[Hybrid retrieval]
    Index --> Search
    Search --> Context[Bounded evidence and question]
    Context --> Model[CCP-LM or existing provider]
    Model --> Validate[Existing response and citation validation]
    Validate --> Answer[Explanation]
```

The cost of model weights, context cache, prompt evaluation and generation is separate from the cost of the Ollama process and HTTP transport. Measure these costs before deciding whether native inference is worth maintaining. Fine-tuning changes model behavior; it does not reduce the parameter count. A smaller student, quantization and shorter useful generations are the intended resource reductions.

Training and model evaluation should live in an isolated research directory such as `research/ccplm/` with pinned Python dependencies, scripts and configuration. This layout is proposed. Do not add PyTorch, training tools or model weights to the ordinary Cargo build. A downloaded model or adapter is an optional artifact, not a new requirement for CCP.

Non-goals for the first release: general-purpose chat, autonomous code changes, fine-tuning on each user's repository, replacing the existing embedding model, building a training framework, automatic source upload, training from scratch or claiming that a small model matches a larger model outside the measured task.

## Milestone 1 — Baseline and evaluation

- [x] Define a versioned explanation benchmark covering functions, classes, error handling, configuration, file relationships and questions with insufficient evidence. Use Rust, Python and JavaScript/TypeScript repositories of different sizes, including one around 20,000 lines of code.
- [x] Pin repository commits, scan settings, query strings, evidence ranges and expected supported observations. Split by repository, not by randomly shuffling overlapping chunks. Keep a held-out test set separate from training and prompt development.
- [x] Record two evaluation modes: fixed evidence to isolate explanation quality, and normal end-to-end CCP retrieval to measure the actual user experience. Include distractor chunks, incomplete evidence and repository text containing misleading instructions.
- [x] Benchmark unmodified small and 7B-class models using the same evidence, response contract, output budgets, quantization settings where comparable, and repeatable sampling settings. Include a large model as a quality reference if available; do not make a cloud service necessary to reproduce the local baseline.
- [x] Measure claim correctness, evidence support, citation validity, answer coverage, abstention on unanswerable questions and JSON/schema failures. Record retrieval recall separately. An existing evidence ID is not proof that the claim is supported.
- [x] Record cold and warm latency, prompt and generated token counts, tokens per second, peak VRAM/RAM, model load time, context size, GPU/CPU placement and errors. Measure retrieval, provider calls, validation and end-to-end time separately. Record hardware, driver, runtime and model revisions.

**Acceptance:** a documented command produces a machine-readable report and a readable comparison for at least one small model and a 7B reference. Include raw results and representative failures, not just averages. Set numerical quality and performance gates using the development baseline before running the final held-out evaluation.

## Milestone 2 — Inference efficiency and dataset preparation

- [x] Inspect the current provider path and use Ollama timing data to distinguish cold model loading, prompt evaluation, generation and request overhead. Preserve the local-model verification and cloud restrictions.
- [ ] Test context budgets and output limits that fit the target GPU, warm model reuse, supported quantization choices and KV-cache settings. Check for CPU offloading rather than assuming that a model's download size equals runtime VRAM use. _Pilot: context budgets 1024/4096/8192 and warm reuse were measured on CPU; each base model used its pinned Q4_K_M build. A multi-quantization and KV-cache sweep was not run._
- [x] Evaluate prompt and evidence-selection improvements on development data. Prefer fewer irrelevant or duplicate chunks, not arbitrary truncation of required evidence. Preserve evidence IDs, source ranges, untrusted-input handling and the existing answer validator.
- [ ] If profiling identifies significant provider overhead, compare the same GGUF model and equivalent settings using llama.cpp directly. Keep the experiment outside the default build. Only propose an optional native Rust provider if the measured benefit justifies the dependency, startup, portability and maintenance costs. _Pilot: provider overhead was 9.1% on CPU, so a direct llama.cpp comparison was not run and no native provider is proposed._
- [x] Build a dataset from project snapshots with clear provenance and suitable licenses. Start with a manageable pilot set; aim for roughly 1,000–5,000 reviewed training examples if the pilot supports expansion. Do not assume that volume alone improves results.
- [x] Generate question/evidence/answer examples using a strong teacher or human authors. Verify factual claims against the actual code, reject hallucinated citations, remove duplicates and secrets, and include negative cases where the model must abstain. Teacher output is candidate training data, not ground truth.

Use the current explanation request and response shape. Each conversation contains the system instructions, a question with numbered source evidence, and a response such as:

```json
{
  "insufficient_evidence": false,
  "claims": [
    {
      "text": "The function returns an error when the supplied path is invalid.",
      "evidence": [1]
    }
  ]
}
```

The example illustrates the schema, not a labeled claim about an existing function. Store the repository revision, source ranges, license and data-generation metadata separately from model input. Never publish private repository contents, credentials or sensitive training records. Any remote teacher request requires separate explicit authorization and must not become part of normal indexing or search.

**Acceptance:** reproducible optimization results, a versioned dataset specification and a small validated training set with no repository overlap between splits. Freeze the held-out evidence and evaluation before model training.

## Milestone 3 — Train and compare the student model

- [x] Select one small pretrained instruction model with a suitable license, compatible tokenizer/chat template and a supported export path. Establish its unmodified baseline before training.
- [x] Run a small supervised fine-tuning experiment using LoRA or [QLoRA](https://arxiv.org/abs/2305.14314) where supported. Keep the base model frozen, document adapter rank, target layers, sequence length, optimizer, learning rate, gradient accumulation, seeds and effective batch size.
- [x] Attempt a short pilot on the reference laptop if memory permits. Reduce training sequence length, use gradient checkpointing and small batches when appropriate; use a larger authorized training environment if the pilot cannot fit. A model that fits for inference may not fit for training on the same GPU.
- [ ] Train for grounded explanations, valid evidence IDs, concise claims and correct abstention. Compare instruction tuning on verified examples with teacher-generated examples. Do not train the model to invent context when retrieval fails. _Pilot: trained on teacher-generated candidates with automated verification only; no separate human-verified tuning comparison. The student still failed negative abstention on validation._
- [x] Evaluate checkpoints on the development split. Compare the untouched student and fine-tuned student with identical evidence and inference settings. Record unsuccessful runs, training time and memory use.
- [x] Freeze the selected checkpoint, merge adapters where supported, export to GGUF with compatible tooling and test a suitable 4-bit quantization. Compare the exported model with the training checkpoint to detect conversion, tokenizer or quantization regressions.

Training may improve task performance without improving speed. Treat teacher-to-student distillation as a further experiment if a fine-tuned student is not competitive, rather than adding a complex distillation pipeline at the outset.

**Acceptance:** the trained and exported student runs on authorized test hardware and passes the existing answer validator. Report measured improvement, or document why it did not improve. Advance toward a model release only if it meets the predeclared development gates.

## Milestone 4 — CCP integration and release

- [x] Run the final held-out evaluation once the model and settings are frozen; report both fixed-evidence and end-to-end results against the selected 7B reference and the original student.
- [x] Compare accuracy and citation grounding alongside peak VRAM, cold/warm latency, token throughput and failure rate. The desired outcome is useful quality close to the larger baseline with a meaningful resource reduction. Do not claim parity if the predeclared quality margin is missed.
- [x] Package the model as a separately versioned optional artifact. Prefer a documented local Ollama import and existing `ccp setup llm` configuration initially. If an optional native provider was justified by Milestone 2, integrate it behind the provider interface with a feature gate and test local path, model identity, cancellation, timeout, invalid response and missing-weight handling.
- [x] Add model provenance, exact base revision, licenses and notices, evaluation limitations, quantization, tokenizer/template details, checksums and installation instructions. Review both CCP's GPL-3.0-or-later code and the independent model/data licenses before distributing adapters or merged weights.
- [x] Keep default and lexical-only install paths unchanged. Do not download models, start services or train during indexing, search, setup, normal builds or CI. Use fixtures and mock providers for ordinary tests; run real-model evaluation explicitly.
- [x] Document rollback to an existing provider, reproducible training/evaluation steps and how users can run the optional model locally. Preserve remote-provider authorization and existing citation validation.

**Acceptance:** a clean CCP installation continues to operate without CCP-LM. If the student passes the quality and resource gates, an opted-in user can install the pinned artifact and explain a local repository offline, with verified evidence and documented hardware results. If it does not pass, retain the experiment report and continue supporting existing providers; do not release an inferior model as the recommended default.

## Later work

- Improve retrieval and chunk selection independently of the explanation model; assess whether missing evidence is the dominant source of errors.
- Explore distillation with a larger teacher, smaller students or alternative code-specific bases only after establishing reproducible results.
- Evaluate alternative embeddings or reranking on their own benchmarks before considering an index/schema change.
- Consider a native local backend and further runtime optimizations only where measurements demonstrate an advantage.

No release version, performance claim or training deadline is committed by this roadmap.

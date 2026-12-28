# CCP-LM research track

This directory holds the CCP-LM research experiment: a local benchmark,
profiling, a verified pilot dataset, a QLoRA student fine-tune, GGUF export and
the final evaluation. It is isolated from the ordinary Cargo build, the default
`ccp` installation and CI. Nothing here adds PyTorch, training tools or model
weights as a CCP requirement.

Read `REPORT.md` for the measured results and the release decision. The
roadmap is `../../roadmaps/CCPLM_ROADMAP.md`.

## Layout

- `benchmark/` — frozen held-out benchmark (`benchmark.json`, `evidence.json`)
  across pinned Rust, Python and JavaScript repositories.
- `config/` — pinned model provenance (`models.json`), dataset repositories
  (`dataset_repos.json`) and predeclared gates (`gates.json`).
- `dataset/` — dataset specification (`SPEC.md`), pilot JSONL files and
  `manifest.json`.
- `results/` — raw evaluation reports, profile data, training configuration,
  export record and logs.
- `artifacts/` — optional GGUF model metadata, Modelfile, provenance, notices
  and checksums. Model weights and GGUF files are not committed.
- `scripts/` — reproducible Python tooling. See `requirements-eval.txt` and
  `requirements-train.txt`.
- `repos/`, `indexes/`, `work/`, `.venv*/` — local caches (git-ignored).

## Reproduce

Use Python 3.12 and `uv` (or a normal venv).

```bash
cd research/ccplm
uv venv --python 3.12 .venv
VIRTUAL_ENV=.venv uv pip install -r requirements-eval.txt

# Pinned repositories (benchmark, training and validation).
.venv/bin/python scripts/fetch_repos.py

# Hybrid retrieval needs the pinned Jina model in the CCP cache and ONNX Runtime.
# See README.md at the repository root for the model download command.
CCPLM_CCP_BIN="$PWD/work/ccp" .venv/bin/python scripts/prepare_indexes.py

# Resolve benchmark evidence selectors to indexed chunks.
.venv/bin/python scripts/freeze_evidence.py
```

`scripts/prepare_indexes.py` runs `ccp index --embeddings` for each benchmark
repository and a lexical index for each dataset repository. The binary in
`work/ccp` is a normal release build copied there so unrelated builds cannot
change the experiment. `CCPLM_CCP_BIN` and `CCPLM_ONNX_RUNTIME` override the
defaults.

### Model aliases

Create Ollama aliases from the pinned GGUF files with `temperature 0`,
`seed 42` and `num_ctx 4096`. The files, URLs, revisions and SHA-256 hashes are
in `config/models.json`.

```bash
ollama create ccplm-base-15b -f work/modelfiles/ccplm-base-15b.Modelfile
ollama create ccplm-base-3b  -f work/modelfiles/ccplm-base-3b.Modelfile
ollama create ccplm-base-7b  -f work/modelfiles/ccplm-base-7b.Modelfile
```

### Baseline and profiling

```bash
.venv/bin/python scripts/evaluate.py --mode fixed \
  --models ccplm-base-15b,ccplm-base-3b,ccplm-base-7b \
  --output results/baseline-fixed.json

.venv/bin/python scripts/evaluate.py --mode e2e \
  --models ccplm-base-15b,ccplm-base-7b \
  --output results/baseline-e2e.json

.venv/bin/python scripts/profiling.py --budgets 1024,4096,8192 \
  --output results/profile.json
```

`evaluate.py --mode e2e` runs the real `ccp explain` command (Ollama provider,
hybrid retrieval) through a loopback proxy that records prompts and timings.
It never contacts a remote service.

### Dataset, training and export

```bash
.venv/bin/python scripts/build_dataset.py --teacher ccplm-base-7b \
  --positives-train 10 --positives-val 4 --negatives-per-repo 4

uv venv --python 3.12 .venv-train
VIRTUAL_ENV=.venv-train uv pip install -r requirements-train.txt

.venv/bin/python scripts/eval_validation.py --model ccplm-base-15b \
  --output results/validation-baseline.json

.venv-train/bin/python scripts/train_sft.py \
  --revision 2e1fd397ee46e1388853d2af2c993145b0f1098a \
  --output results/student

.venv/bin/python scripts/eval_validation.py --model ccplm-student-15b \
  --output results/validation-student.json

.venv-train/bin/python scripts/export_gguf.py --name ccplm-student-15b \
  --manifest results/export.json
```

The export script needs an external `llama.cpp` checkout (cloned into
`work/llama.cpp`) and a compiler. It builds only `llama-quantize` and writes
the merged model, GGUF files and logs under `work/`. The training script uses
4-bit QLoRA on the reference GPU when CUDA is available.

### Final evaluation and report

```bash
.venv/bin/python scripts/evaluate.py --mode fixed \
  --models ccplm-student-15b --output results/final-fixed.json
.venv/bin/python scripts/evaluate.py --mode e2e \
  --models ccplm-student-15b --output results/final-e2e.json
.venv/bin/python scripts/make_report.py
```

## Optional model installation and rollback

The fine-tuned model is an optional artifact. It is distributed separately as
a GGUF file, not bundled in `ccp`. The pilot artifact did not pass all
predeclared gates (see `REPORT.md`), so it is kept for review only and is not
recommended for release or as a default model. See `artifacts/README.md`, `artifacts/Modelfile.student`,
`artifacts/PROVENANCE.md`, `artifacts/NOTICE.md` and `artifacts/SHA256SUMS.txt`.

To install it locally, place the GGUF file in a local directory, point a
Modelfile at it, run `ollama create`, then configure `ccp setup llm` to use the
new local Ollama model. No `ccp` build change is needed and normal indexing,
search and setup behavior stays unchanged.

To roll back, select any existing provider/model again with `ccp setup llm` or
`ccp explain --llm-model <existing-model>`. To remove the optional model, run
`ollama rm <model-name>` and delete the GGUF file. CCP keeps no hard dependency
on the artifact.

## Privacy and safety

- No model is downloaded, no service is started and no training runs during
  indexing, search, setup, normal builds or CI.
- Remote provider calls still require explicit authorization. The evaluation
  and training scripts only use the local loopback Ollama endpoint.
- Training and benchmark repositories are public and pinned. Do not add
  private repository text, credentials or user data to the dataset.
- The pilot dataset is teacher-generated and automated-only; it needs human
  review before any public release.

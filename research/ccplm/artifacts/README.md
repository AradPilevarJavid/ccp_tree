# CCP-LM optional student artifact

This directory describes the optional fine-tuned student model. It is not
bundled with `ccp` and CCP works fully without it. `ccp` does not download it
during indexing, search, setup, builds or CI.

## What is in this directory

- `PROVENANCE.md` — base model revision, adapter/training settings, GGUF
  conversion, quantization, checksums and evaluation references.
- `NOTICE.md` — licenses of base models, data repositories and tools.
- `Modelfile.student` — Ollama import recipe with the pinned sampling
  parameters (`temperature 0`, `seed 42`, `num_ctx 4096`).
- `SHA256SUMS.txt` — checksum of the published GGUF file.
- `template.system.txt` — the exact CCP explanation system prompt the model
  was trained on (the quick reference copy from the pinned contract).

The GGUF weights are not committed to this repository. Use the release or
local path recorded in `PROVENANCE.md` and verify its SHA-256 checksum.

## Install locally (offline)

1. Put the GGUF file in a local directory, for example
   `~/models/ccplm-student-15b-Q4_K_M.gguf`.
2. Copy `Modelfile.student` and replace `FROM ./ccplm-student-15b-Q4_K_M.gguf`
   with the absolute path to the file.
3. Import it into local Ollama:

   ```bash
   ollama create ccplm-student-15b -f Modelfile.student
   ollama show ccplm-student-15b
   ```

4. Index a repository and ask an explanation with the optional local model:

   ```bash
   ccp index /path/to/repository
   ccp index /path/to/repository --embeddings --runtime /path/to/libonnxruntime.so
   ccp explain "How does authentication work?" \
     --root /path/to/repository --provider ollama \
     --llm-model ccplm-student-15b
   ```

   `ccp setup llm` can also save this model in `~/.ccprc`.

## Rollback and removal

Select any existing provider or model again with `ccp setup llm` or
`ccp explain --provider ... --llm-model ...`. CCP keeps no reference to the
student. To remove the artifact run `ollama rm ccplm-student-15b` and delete
the GGUF file.

## Evaluation and limitations

See `../REPORT.md` for measured held-out fixed-evidence and end-to-end results,
hardware notes, and the predeclared gate decision. The pilot student did not
pass all predeclared gates (5 failed), so it is not recommended for release or
as a default model; keep it as a review-only experiment. Do not claim parity
with a larger model outside the measured task. The pilot data is
teacher-generated and not human-reviewed. All Ollama measurements were
CPU-only because the installed Ollama build had no GPU backend.

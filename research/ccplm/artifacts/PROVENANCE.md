# CCP-LM student model provenance

## Artifact

- Name: `ccplm-student-15b`
- File: `ccplm-student-15b-Q4_K_M.gguf` (not committed to this repository)
- Size: 986,054,720 bytes (about 0.99 GB)
- SHA-256: `61cc0859bd9db9a03791add6beb3901f30d48f8240eecba4467272548b7f1e80`
- Format: GGUF, quantization `Q4_K_M`
- Ollama recipe: `Modelfile.student` (`temperature 0`, `seed 42`, `num_ctx 4096`)
- System prompt: `template.system.txt`, copied from `src/explain.rs` at
  pinned commit `d5e9d2a`.

## Base model

- `Qwen/Qwen2.5-Coder-1.5B-Instruct`
- Hugging Face revision: `2e1fd397ee46e1388853d2af2c993145b0f1098a`
- License: Apache-2.0 (see `NOTICE.md`)
- Tokenizer and chat template come from this revision.

## Fine-tuning

- Method: 4-bit NF4 QLoRA with double quantization and float16 compute; base
  model kept frozen; LoRA adapters trained only.
- Adapter: `results/student/adapter` (not embedded in this directory).
- LoRA rank 16, alpha 32, dropout 0.05, target modules `q_proj`, `k_proj`,
  `v_proj`, `o_proj`, `gate_proj`, `up_proj`, `down_proj`, task `CAUSAL_LM`.
- Training: 2 epochs, learning rate 2e-4, AdamW, cosine schedule with 10%
  warmup, gradient accumulation 8, max sequence length 1400, seed 42,
  gradient checkpointing, gradient clipping 1.0.
- Data: `dataset/train.jsonl` (40 usable rows of 42; 2 skipped for length) and
  validation `dataset/validation.jsonl` (15 usable rows of 18; 3 skipped).
  Dataset specification: `dataset/SPEC.md`. Manifest:
  `dataset/manifest.json`.
- Teacher: `ccplm-base-7b` (local `qwen2.5-coder:7b` proxy), used only to
  propose candidate questions/answers. Output is verified by the CCP answer
  validator, target citation, identifier grounding, secret scan and dedupe.
  It is not ground truth and has not received human review.
- Hardware: NVIDIA GeForce RTX 3050 6GB Laptop GPU, PyTorch 2.6.0+cu124, CUDA
  12.4. Peak training VRAM 5,368,191,488 bytes (reserved 5,890,899,968), wall
  time 302.4 s. Validation loss: epoch 1 = 0.2526, epoch 2 = 0.2390.

## Conversion and quantization

- Merge: PEFT `merge_and_unload` in float16, saved as SafeTensors.
- Converter: `llama.cpp` commit `fb64e154a6a6a0615c3520a5c24559a80794fd2d`,
  `convert_hf_to_gguf.py --outtype f16`.
- Quantizer: `llama-quantize` from the same commit, `Q4_K_M`.
- Export record: `results/export.json`.

## Evaluation and limitations

- Held-out benchmark: `benchmark/benchmark.json` (frozen evidence in
  `benchmark/evidence.json`) across pinned `ccp-bench`, `requests-bench` and
  `express-bench` repositories.
- Full results, predeclared gates and the release decision: `../REPORT.md`.
- All Ollama measurements in this run are CPU-only because the installed
  Ollama package has no GPU backend. Training used the GPU.
- The pilot data is small, automated-only and teacher-generated. Do not
  release the model or dataset without human review and a larger validated
  dataset.
- Decision: 5 predeclared validation/held-out gates failed (see `../REPORT.md`);
  the student is not recommended for release or as a default model. It is kept
  for review only.
- Check GPL-3.0-or-later (CCP) and Apache-2.0 (base model) compatibility before
  distributing the GGUF or merged weights. The artifact is a derivative of the
  base model. Text excerpts in the benchmark come from GPL, Apache-2.0 and MIT
  repositories; see `NOTICE.md`.

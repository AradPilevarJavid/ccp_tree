# CCP-LM notices and licenses

This artifact is optional research output. It is not part of the CCP default
installation. Review the licenses below before distributing adapters, merged
weights, GGUF files or training data.

## CCP

- `ccp_tree` / CCP code is licensed under GPL-3.0-or-later. The benchmark
  freezes small source excerpts from `ccp_tree` at commit `d5e9d2a` for
  evaluation only. The model does not redistribute CCP source code.
- The published adapter/GGUF artifact is a derivative of the base model below.
  Check GPL-3.0-or-later compatibility with the base model license and your
  intended distribution model.

## Base model and tokenizer

- `Qwen/Qwen2.5-Coder-1.5B-Instruct`, Hugging Face revision
  `2e1fd397ee46e1388853d2af2c993145b0f1098a`, license Apache-2.0.
- GGUF conversion source for the baselines:
  `Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF` at revision
  `f86cb2c1fa58255f8052cc32aeede1b7482d4361`,
  `Qwen/Qwen2.5-Coder-3B-Instruct-GGUF` at revision
  `f74adce6aa16316c625447af059dbebe4983757c`, and the Ollama
  `qwen2.5-coder:7b` library model (Apache-2.0).
- Tokenizer files come from the base model revision above.

## Benchmark repositories

| Repository | Commit / tag | License | Use |
| --- | --- | --- | --- |
| `AradPilevarJavid/ccp_tree` | `d5e9d2a` | GPL-3.0-or-later | frozen evidence excerpts for benchmark |
| `psf/requests` | `0e322af87745eff34caffe4df68456ebc20d9068` (v2.32.3) | Apache-2.0 | frozen evidence excerpts for benchmark |
| `expressjs/express` | `1faf228935aa0a13111f92c28ee795be64ce3f0f` (4.21.2) | MIT | frozen evidence excerpts for benchmark |

## Dataset repositories

| Repository | Commit | License | Split |
| --- | --- | --- | --- |
| `sharkdp/fd` | `d5e53849ce96ee1dd8a9a8daa50942bc820d7811` | MIT OR Apache-2.0 | train |
| `pallets/click` | `fb0a8e1a6283e5267478120a6cc0a01909fff3b0` | BSD-3-Clause | train |
| `axios/axios` | `c69b6de5716bafd818fb78c8f5684ec28fc46265` | MIT | train |
| `sharkdp/hexyl` | `6ecc29b9c8c84d08a7e860f7f69c22b113b480ea` | MIT OR Apache-2.0 | validation |
| `pallets/itsdangerous` | `672971d66a2ef9f85151e53283113f33d642dabd` | BSD-3-Clause | validation |
| `expressjs/body-parser` | `3767560e6de1fa7f981590545d4b1190890f5391` | MIT | validation |

Generated examples contain source excerpts from these repositories and are
subject to their licenses. The pilot dataset is teacher-generated and has
automated validation only; do not publish it without human review.

## Runtime dependencies used only for research

- ONNX Runtime 1.32.0 (MIT) for local embeddings.
- Jina Embeddings v2 Base Code (`jinaai/jina-embeddings-v2-base-code`,
  revision `516f4baf13dec4ddddda8631e019b5737c8bc250`); see the model card for
  its license and use terms. The model is not redistributed here.
- llama.cpp (MIT) for GGUF conversion and quantization; used from an external
  checkout, not vendored.
- Ollama, PyTorch, Transformers, PEFT, bitsandbytes, Accelerate, tiktoken and
  requests retain their own licenses.

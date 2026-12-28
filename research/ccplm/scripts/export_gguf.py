#!/usr/bin/env python3
"""Merge the LoRA adapter and export a quantized GGUF for Ollama.

Uses an external llama.cpp checkout and the training virtual environment.
Nothing in this script is part of the ordinary Cargo build or CCP runtime.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import common  # noqa: E402


def run(command: list[str], *, log: Path | None = None, cwd: Path | None = None, env: dict[str, str] | None = None) -> None:
    print("+", " ".join(command), flush=True)
    if log is not None:
        log.parent.mkdir(parents=True, exist_ok=True)
        with log.open("ab") as handle:
            subprocess.run(command, cwd=cwd, check=True, stdout=handle, stderr=subprocess.STDOUT, env=env)
    else:
        subprocess.run(command, cwd=cwd, check=True, env=env)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default="Qwen/Qwen2.5-Coder-1.5B-Instruct")
    parser.add_argument("--revision", default="2e1fd397ee46e1388853d2af2c993145b0f1098a")
    parser.add_argument("--base-dir", default=str(common.ROOT / "work" / "base-model"))
    parser.add_argument("--adapter", default=str(common.RESULTS_DIR / "student" / "adapter"))
    parser.add_argument("--merged-dir", default=str(common.ROOT / "work" / "student-merged"))
    parser.add_argument("--llama-dir", default=str(common.ROOT / "work" / "llama.cpp"))
    parser.add_argument("--gguf-dir", default=str(common.ROOT / "work" / "gguf"))
    parser.add_argument("--name", default="ccplm-student-15b")
    parser.add_argument("--quant", default="Q4_K_M")
    parser.add_argument("--skip-merge", action="store_true")
    parser.add_argument("--skip-quantize", action="store_true")
    parser.add_argument("--skip-ollama", action="store_true")
    parser.add_argument("--manifest", default=str(common.RESULTS_DIR / "export.json"))
    args = parser.parse_args()

    merged_dir = Path(args.merged_dir)
    gguf_dir = Path(args.gguf_dir)
    llama_dir = Path(args.llama_dir)
    gguf_dir.mkdir(parents=True, exist_ok=True)
    logs_dir = common.ROOT / "work" / "export-logs"
    steps: dict[str, Any] = {"started_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}

    if not args.skip_merge:
        import torch
        from peft import PeftModel
        from transformers import AutoModelForCausalLM, AutoTokenizer

        base_path = Path(args.base_dir)
        if not (base_path / "config.json").is_file():
            base_path = args.base
        tokenizer = AutoTokenizer.from_pretrained(base_path, use_fast=True)
        model = AutoModelForCausalLM.from_pretrained(
            base_path, torch_dtype=torch.float16, low_cpu_mem_usage=True
        )
        model = PeftModel.from_pretrained(model, args.adapter)
        merged = model.merge_and_unload()
        merged.save_pretrained(merged_dir, safe_serialization=True)
        tokenizer.save_pretrained(merged_dir)
        steps["merge"] = {
            "base": str(base_path),
            "adapter": args.adapter,
            "merged_dir": str(merged_dir),
            "files": sorted(path.name for path in merged_dir.iterdir()),
        }
        print("Merged adapter into", merged_dir, flush=True)

    if not llama_dir.is_dir():
        llama_dir.parent.mkdir(parents=True, exist_ok=True)
        run(["git", "clone", "--quiet", "--depth", "1", "https://github.com/ggml-org/llama.cpp.git", str(llama_dir)])
    version = subprocess.run(
        ["git", "-C", str(llama_dir), "rev-parse", "HEAD"], capture_output=True, text=True, check=True
    ).stdout.strip()
    steps["llama_cpp_commit"] = version

    converter = llama_dir / "convert_hf_to_gguf.py"
    f16_gguf = gguf_dir / "student-f16.gguf"
    if not f16_gguf.is_file():
        run(
            [sys.executable, str(converter), str(merged_dir), "--outfile", str(f16_gguf), "--outtype", "f16"],
            log=logs_dir / "convert.log",
        )
    steps["f16_gguf"] = str(f16_gguf)

    quant_bin = llama_dir / "build" / "bin" / "llama-quantize"
    if not quant_bin.is_file():
        run(
            ["cmake", "-S", str(llama_dir), "-B", str(llama_dir / "build"), "-DLLAMA_CURL=OFF", "-DGGML_CUDA=OFF", "-DGGML_NATIVE=OFF"],
            log=logs_dir / "cmake-configure.log",
        )
        run(
            ["cmake", "--build", str(llama_dir / "build"), "--target", "llama-quantize", "-j", "16"],
            log=logs_dir / "cmake-build.log",
        )
    steps["quantize_bin"] = str(quant_bin)

    quant_gguf = gguf_dir / f"ccplm-student-15b-{args.quant}.gguf"
    if not args.skip_quantize and not quant_gguf.is_file():
        run([str(quant_bin), str(f16_gguf), str(quant_gguf), args.quant], log=logs_dir / "quantize.log")
    steps["quantized_gguf"] = str(quant_gguf)

    if not args.skip_ollama:
        modelfile = common.ROOT / "work" / "modelfiles" / f"{args.name}.Modelfile"
        modelfile.parent.mkdir(parents=True, exist_ok=True)
        modelfile.write_text(
            f"FROM {quant_gguf.resolve()}\nPARAMETER temperature 0\nPARAMETER seed 42\nPARAMETER num_ctx 4096\n",
            encoding="utf-8",
        )
        run(["ollama", "create", args.name, "-f", str(modelfile)], log=logs_dir / "ollama-create.log")
        steps["ollama_model"] = args.name

    steps["finished_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    common.write_json(Path(args.manifest), steps)
    print(json.dumps(steps, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

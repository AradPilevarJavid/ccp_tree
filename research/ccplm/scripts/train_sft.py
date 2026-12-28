#!/usr/bin/env python3
"""Pilot QLoRA supervised fine-tuning for the CCP-LM student model.

The script keeps the base model frozen, trains LoRA adapters on the verified
pilot dataset using the exact CCP explanation prompt, and records loss, timing
and memory metrics. It does not touch the Cargo build or default CCP runtime.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import random
import sys
import time
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
import common  # noqa: E402


def build_rows(path: Path, tokenizer: Any, max_length: int) -> tuple[list[dict[str, Any]], int]:
    rows: list[dict[str, Any]] = []
    skipped = 0
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line.strip():
            continue
        record = json.loads(line)
        context = common.build_context(record["question"], record["evidence"], 4096)
        answer_text = json.dumps(record["answer"], ensure_ascii=False, separators=(",", ":"))
        messages_prompt = [
            {"role": "system", "content": context["system"]},
            {"role": "user", "content": context["user"]},
        ]
        messages_full = messages_prompt + [{"role": "assistant", "content": answer_text}]
        prompt_ids = tokenizer.apply_chat_template(
            messages_prompt, tokenize=True, add_generation_prompt=True
        )
        full_ids = tokenizer.apply_chat_template(
            messages_full, tokenize=True, add_generation_prompt=False
        )
        if full_ids[: len(prompt_ids)] != prompt_ids:
            skipped += 1
            continue
        labels = [-100] * len(prompt_ids) + list(full_ids[len(prompt_ids) :])
        if len(full_ids) > max_length:
            skipped += 1
            continue
        rows.append(
            {
                "input_ids": list(full_ids),
                "attention_mask": [1] * len(full_ids),
                "labels": labels,
                "id": record["id"],
            }
        )
    return rows, skipped


def collate(batch: list[dict[str, Any]], pad_id: int, device: Any) -> dict[str, Any]:
    import torch

    max_len = max(len(item["input_ids"]) for item in batch)
    input_ids, attention, labels = [], [], []
    for item in batch:
        pad = max_len - len(item["input_ids"])
        input_ids.append(item["input_ids"] + [pad_id] * pad)
        attention.append(item["attention_mask"] + [0] * pad)
        labels.append(item["labels"] + [-100] * pad)
    return {
        "input_ids": torch.tensor(input_ids, dtype=torch.long, device=device),
        "attention_mask": torch.tensor(attention, dtype=torch.long, device=device),
        "labels": torch.tensor(labels, dtype=torch.long, device=device),
    }


def evaluate_loss(model: Any, rows: list[dict[str, Any]], pad_id: int, device: Any) -> float:
    import torch

    model.eval()
    losses: list[float] = []
    with torch.no_grad():
        for index in range(0, len(rows), 1):
            batch = collate([rows[index]], pad_id, device)
            output = model(**batch)
            losses.append(float(output.loss.detach().float().cpu()))
    model.train()
    return sum(losses) / len(losses) if losses else float("nan")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default="Qwen/Qwen2.5-Coder-1.5B-Instruct")
    parser.add_argument("--revision", default="main")
    parser.add_argument("--train", default=str(common.DATASET_DIR / "train.jsonl"))
    parser.add_argument("--validation", default=str(common.DATASET_DIR / "validation.jsonl"))
    parser.add_argument("--output", default=str(common.RESULTS_DIR / "student"))
    parser.add_argument("--epochs", type=int, default=3)
    parser.add_argument("--rank", type=int, default=16)
    parser.add_argument("--alpha", type=int, default=32)
    parser.add_argument("--dropout", type=float, default=0.05)
    parser.add_argument("--lr", type=float, default=2e-4)
    parser.add_argument("--accum", type=int, default=4)
    parser.add_argument("--max-length", type=int, default=2048)
    parser.add_argument("--seed", type=int, default=42)
    parser.add_argument("--max-steps-per-epoch", type=int, default=0)
    args = parser.parse_args()

    os.environ.setdefault("TOKENIZERS_PARALLELISM", "false")
    import torch
    from peft import LoraConfig, get_peft_model, prepare_model_for_kbit_training
    from transformers import (
        AutoModelForCausalLM,
        AutoTokenizer,
        BitsAndBytesConfig,
        get_cosine_schedule_with_warmup,
    )

    random.seed(args.seed)
    torch.manual_seed(args.seed)
    if torch.cuda.is_available():
        torch.cuda.manual_seed_all(args.seed)
    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    output_dir = Path(args.output)
    output_dir.mkdir(parents=True, exist_ok=True)
    started_at = time.time()

    tokenizer = AutoTokenizer.from_pretrained(args.base, revision=args.revision, use_fast=True)
    if tokenizer.pad_token_id is None:
        tokenizer.pad_token = tokenizer.eos_token
    train_rows, train_skipped = build_rows(Path(args.train), tokenizer, args.max_length)
    val_rows, val_skipped = build_rows(Path(args.validation), tokenizer, args.max_length)
    lengths = [len(row["input_ids"]) for row in train_rows]
    if not train_rows or not val_rows:
        raise RuntimeError("No usable training or validation rows after length filtering")

    quantization = BitsAndBytesConfig(
        load_in_4bit=True,
        bnb_4bit_quant_type="nf4",
        bnb_4bit_use_double_quant=True,
        bnb_4bit_compute_dtype=torch.float16,
    )
    model = AutoModelForCausalLM.from_pretrained(
        args.base,
        revision=args.revision,
        quantization_config=quantization,
        torch_dtype=torch.float16,
        device_map={"": 0} if torch.cuda.is_available() else None,
    )
    model = prepare_model_for_kbit_training(model)
    lora = LoraConfig(
        r=args.rank,
        lora_alpha=args.alpha,
        lora_dropout=args.dropout,
        bias="none",
        task_type="CAUSAL_LM",
        target_modules=["q_proj", "k_proj", "v_proj", "o_proj", "gate_proj", "up_proj", "down_proj"],
    )
    model = get_peft_model(model, lora)
    model.print_trainable_parameters()
    model.train()

    trainable = [parameter for parameter in model.parameters() if parameter.requires_grad]
    optimizer = torch.optim.AdamW(trainable, lr=args.lr, weight_decay=0.0)
    micro_batches_per_epoch = math.ceil(len(train_rows) / args.accum)
    if args.max_steps_per_epoch:
        micro_batches_per_epoch = min(micro_batches_per_epoch, args.max_steps_per_epoch)
    total_steps = max(1, micro_batches_per_epoch * args.epochs)
    scheduler = get_cosine_schedule_with_warmup(
        optimizer, num_warmup_steps=max(1, total_steps // 10), num_training_steps=total_steps
    )

    history: list[dict[str, Any]] = []
    global_step = 0
    train_started = time.time()
    for epoch in range(args.epochs):
        order = list(range(len(train_rows)))
        random.Random(args.seed + epoch).shuffle(order)
        if args.max_steps_per_epoch:
            order = order[: args.max_steps_per_epoch * args.accum]
        optimizer.zero_grad(set_to_none=True)
        running = 0.0
        pending = 0
        for index, row_index in enumerate(order):
            batch = collate([train_rows[row_index]], tokenizer.pad_token_id, device)
            output = model(**batch)
            loss = output.loss / args.accum
            loss.backward()
            running += float(output.loss.detach().float().cpu())
            pending += 1
            if pending == args.accum or index == len(order) - 1:
                torch.nn.utils.clip_grad_norm_(trainable, 1.0)
                optimizer.step()
                scheduler.step()
                optimizer.zero_grad(set_to_none=True)
                global_step += 1
                history.append(
                    {
                        "epoch": epoch + 1,
                        "step": global_step,
                        "micro_loss": round(running / pending, 4),
                        "lr": scheduler.get_last_lr()[0],
                        "elapsed_sec": round(time.time() - train_started, 1),
                    }
                )
                print(
                    f"epoch {epoch + 1} step {global_step}/{total_steps} loss {running / pending:.4f}",
                    flush=True,
                )
                running = 0.0
                pending = 0
        val_loss = evaluate_loss(model, val_rows, tokenizer.pad_token_id, device)
        checkpoint = output_dir / f"checkpoint-epoch-{epoch + 1}"
        model.save_pretrained(checkpoint)
        history.append(
            {
                "epoch": epoch + 1,
                "val_loss": round(val_loss, 4),
                "checkpoint": checkpoint.name,
                "elapsed_sec": round(time.time() - train_started, 1),
            }
        )
        print(f"epoch {epoch + 1} validation loss {val_loss:.4f}", flush=True)

    model.save_pretrained(output_dir / "adapter")
    config = {
        "base": args.base,
        "base_revision": args.revision,
        "lora": {
            "r": args.rank,
            "alpha": args.alpha,
            "dropout": args.dropout,
            "target_modules": ["q_proj", "k_proj", "v_proj", "o_proj", "gate_proj", "up_proj", "down_proj"],
            "bias": "none",
            "task_type": "CAUSAL_LM",
        },
        "quantization": {
            "load_in_4bit": True,
            "bnb_4bit_quant_type": "nf4",
            "bnb_4bit_use_double_quant": True,
            "bnb_4bit_compute_dtype": "float16",
        },
        "hyperparameters": {
            "epochs": args.epochs,
            "learning_rate": args.lr,
            "gradient_accumulation": args.accum,
            "effective_batch_size": args.accum,
            "max_length": args.max_length,
            "seed": args.seed,
            "optimizer": "AdamW",
            "weight_decay": 0.0,
            "gradient_checkpointing": True,
            "scheduler": "cosine_with_warmup",
            "max_grad_norm": 1.0,
        },
        "data": {
            "train_rows": len(train_rows),
            "validation_rows": len(val_rows),
            "train_skipped": train_skipped,
            "validation_skipped": val_skipped,
            "train_token_length": {
                "min": min(lengths),
                "max": max(lengths),
                "mean": round(sum(lengths) / len(lengths), 1),
            },
        },
        "environment": {
            "python": sys.version.split()[0],
            "torch": torch.__version__,
            "cuda": torch.version.cuda,
            "gpu": torch.cuda.get_device_name(0) if torch.cuda.is_available() else None,
            "device": str(device),
        },
        "timing_sec": round(time.time() - started_at, 1),
        "train_sec": round(time.time() - train_started, 1),
        "peak_vram_bytes": torch.cuda.max_memory_allocated() if torch.cuda.is_available() else None,
        "peak_vram_reserved_bytes": torch.cuda.max_memory_reserved() if torch.cuda.is_available() else None,
        "history": history,
    }
    common.write_json(output_dir / "training_config.json", config)
    print(json.dumps({k: config[k] for k in ("data", "timing_sec", "peak_vram_bytes")}, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

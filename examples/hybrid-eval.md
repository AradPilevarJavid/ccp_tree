# Hybrid retrieval evaluation

The [v1 judgments](hybrid-eval-v1.json) contain nine questions with manually
reviewed relevant path and symbol pairs and a rationale for each judgment.
The corpus is `src/search/` and `src/config.rs` at
`ad82d4ffe06cd346ef41819a6e2b698dd02e8467`: 15 indexed files and 266 chunks.
The set mixes natural-language questions, exact identifiers, and short
keyword queries. It is a regression fixture for this repository.

## Reproduce

Build with the default features and use the pinned assets described in the
[README](../README.md#local-semantic-retrieval). Set `model_dir` and `runtime`
to the local model directory and shared library before running:

```bash
cargo build --offline --bin ccp --example hybrid_eval
bench=$(mktemp -d)
mkdir "$bench/source"
git archive ad82d4ffe06cd346ef41819a6e2b698dd02e8467 src/search src/config.rs \
  | tar -x -C "$bench/source"
export XDG_CONFIG_HOME="$bench/config"

# Use a fresh index directory for each indexing measurement.
target/debug/ccp index "$bench/source" --index-dir "$bench/lexical"
target/debug/ccp index "$bench/source" --index-dir "$bench/hybrid" \
  --embeddings --model-dir "$model_dir" --runtime "$runtime"
target/debug/examples/hybrid_eval --root "$bench/source" --index-dir "$bench/hybrid" \
  --model-dir "$model_dir" --runtime "$runtime"
```

Settings: default scanner and chunker, SQLite schema 2, embedding input format
1, batch size 16, quantized Jina Embeddings v2 Base Code
(`516f4baf13dec4ddddda8631e019b5737c8bc250`), mean pooling, 768 dimensions,
512-token input limit, two ONNX intra-op threads, exact cosine, and RRF
`k=60` with a depth of up to 100 per channel. The evaluator requests 100
results from each mode and applies no path filter.

Recall@5 divides distinct relevant symbols in the first five chunk results by
the number of judged relevant symbols. Precision@5 divides the same count by
five, including when fewer results are returned. MRR@100 averages the
reciprocal rank of the first relevant chunk, using zero when none is returned.
Each question has the same weight.

## Measured results

Arch Linux x86-64 (kernel 7.3.8), Intel Core i7-13620H, 15.3 GiB RAM,
CPU inference with ONNX Runtime 1.29.0, Rust 1.100.1, Cargo debug profile.
Warm query latency is wall time for retrieval and result collection with
an already loaded provider, one warm-up query per mode, and three passes
over the nine questions. It excludes process start and terminal printing.

| Mode | Recall@5 | Precision@5 | MRR@100 | Median | p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Lexical | 0.4444 | 0.0889 | 0.3889 | 1.174 ms | 1.394 ms |
| Semantic | 0.7222 | 0.1556 | 0.4924 | 18.597 ms | 20.695 ms |
| Hybrid | 0.8333 | 0.1778 | 0.6617 | 20.662 ms | 23.201 ms |

Wall time and peak RSS for individual processes, measured with a monotonic
clock and Linux child-process resource usage (`ru_maxrss`):

| Run | Wall time | Peak RSS |
| --- | ---: | ---: |
| Fresh lexical index | 0.103 s | 22,608 KiB |
| Fresh index with embeddings (266 generated) | 102.353 s | 990,288 KiB |
| Evaluator, all three modes | 1.801 s | 411,444 KiB |
| Single lexical CLI query | 0.004 s | 16,440 KiB |
| Single semantic CLI query | 0.708 s | 416,748 KiB |
| Single hybrid CLI query | 0.719 s | 418,016 KiB |

The single-query runs include process and model startup (OS file caches were
not cleared). To repeat them, search for `incompatible embedding model` on
the embedded index with `--path src/search/index/semantic.rs --limit 1`;
use each mode flag in turn, and omit it for hybrid.

Hybrid matched the semantic baseline on the five long questions, all of which
returned no lexical matches. It raised `embedding_input` from semantic rank
7 to rank 1, and `require_model` from lexical rank 2 and semantic rank 3 to
rank 1. The best relevant hit for the stored-vector comparison question
still came in at rank 18. No question's first relevant hit moved down
relative to its better baseline on this fixture; on other queries, agreement
between channels can promote a shared false positive. Exact cosine scans the
eligible vectors, and model startup and fresh embedding generation cost
substantially more than lexical retrieval here. These single-machine debug
measurements and nine judgments do not establish performance or relevance
across other repositories.

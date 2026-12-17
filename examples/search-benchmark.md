# Code search release measurements

Measured December 17, 2026 on Arch Linux x86-64 (kernel 7.3.8), Intel Core
i7-13620H (16 logical CPUs), 15.3 GiB RAM, and Rust 1.100.1. Used a release
build with Cargo defaults (`clipboard`, `semantic-fastembed`), bundled SQLite
schema 2, default scanner and chunker, and temporary indexes on tmpfs. No
other workstation activity was controlled. The locked dependency tree on
this host contained 212 distinct package versions with defaults and 128
without (both counts include ccp and build dependencies).

| Corpus | Indexed files | Source bytes | Chunks | Fresh index seconds | Index peak RSS (KiB) | Database bytes | Lexical CLI median (ms) | Query peak RSS (KiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Small: semantic example | 1 | 754 | 5 | 0.019 | 20,188 | 81,920 | 11.596 | 21,292 |
| Medium: ccp search evaluator corpus | 15 | 150,116 | 266 | 0.225 | 20,356 | 491,520 | 13.956 | 21,348 |
| Large: Tokio 1.53.1 crate | 555 | 4,462,069 | 8,992 | 4.416 | 19,248 | 15,114,240 | 34.989 | 20,488 |

The hybrid runs use the pinned quantized Jina Embeddings v2 Base Code model
(`516f4baf13dec4ddddda8631e019b5737c8bc250`), CPU ONNX Runtime 1.29.0, two
intra-op threads, 768 dimensions, 512-token inputs, batch size 16, and RRF
`k=60`. The embedding pass reuses the lexical index and generates all
vectors. Each query starts a new CLI process, so hybrid latency includes
loading the runtime and model. Five query runs per corpus and mode give the
median time and maximum per-process RSS; the OS file cache was not cleared.

| Corpus | Embedding sync seconds | Sync peak RSS (KiB) | Database with vectors (bytes) | Hybrid CLI median (ms) | Query peak RSS (KiB) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Small | 6.406 | 408,500 | 102,400 | 2,279.472 | 410,884 |
| Medium | 221.602 | 989,892 | 1,589,248 | 1,709.507 | 411,016 |

Large-corpus embedding generation and hybrid query latency were not measured.
Concurrent workstation load and process startup can dominate small differences;
the faster medium hybrid median does not imply that latency falls with corpus
size. These measurements do not establish performance limits. For model-warm
retrieval and relevance on the medium corpus, see [the hybrid evaluation](hybrid-eval.md).

## Reproduce on Linux

Use the [pinned local assets](../README.md#local-semantic-retrieval). Set
`model_dir` and `runtime` to their installed paths. Obtain the
`tokio-1.53.1.crate` archive from the Cargo registry (SHA-256
`202caea871b69668250d242070849eb495be178ed697a3e98aebce5bc81a0bed`)
and set `tokio_archive` to its path.

```bash
cargo build --release --locked
bench=$(mktemp -d)
mkdir "$bench/small" "$bench/medium"
git archive b8e4fdbad4b27c7e4ccb9a519d77fab35948e4cf examples/semantic-fixture \
  | tar -x -C "$bench/small" --strip-components=2
git archive ad82d4ffe06cd346ef41819a6e2b698dd02e8467 src/search src/config.rs \
  | tar -x -C "$bench/medium"
tar -xzf "$tokio_archive" -C "$bench"

python3 examples/search-benchmark.py "$bench/small" backoff \
  --model-dir "$model_dir" --runtime "$runtime"
python3 examples/search-benchmark.py "$bench/medium" "incompatible embedding model" \
  --model-dir "$model_dir" --runtime "$runtime"
python3 examples/search-benchmark.py "$bench/tokio-1.53.1" Timeout
```

The harness runs each CLI command with a fresh cache location and no global
configuration, records process wall time and peak RSS via Linux `wait4`,
and reads sizes from SQLite after the writer exits. All queries use limit 5
and no path filter.

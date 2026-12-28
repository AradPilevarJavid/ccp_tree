# CCP-LM dataset specification (v1)

This specification covers the optional supervised fine-tuning data for CCP-LM.
It is a research artifact. It is not part of the Cargo build, the default
installation or the runtime of `ccp`.

## Source repositories and splits

Repositories are chosen from permissively licensed public projects and pinned
to exact commits. Splits are made by repository, never by randomly splitting
chunks of the same repository. The held-out explanation benchmark repositories
(`ccp-bench`, `requests-bench`, `express-bench`) never appear in training or
validation data.

| Split | Repository | Commit | License | Language |
| --- | --- | --- | --- | --- |
| train | `sharkdp/fd` | `d5e53849ce96ee1dd8a9a8daa50942bc820d7811` | MIT OR Apache-2.0 | Rust |
| train | `pallets/click` | `fb0a8e1a6283e5267478120a6cc0a01909fff3b0` | BSD-3-Clause | Python |
| train | `axios/axios` | `c69b6de5716bafd818fb78c8f5684ec28fc46265` | MIT | JavaScript |
| validation | `sharkdp/hexyl` | `6ecc29b9c8c84d08a7e860f7f69c22b113b480ea` | MIT OR Apache-2.0 | Rust |
| validation | `pallets/itsdangerous` | `672971d66a2ef9f85151e53283113f33d642dabd` | BSD-3-Clause | Python |
| validation | `expressjs/body-parser` | `3767560e6de1fa7f981590545d4b1190890f5391` | MIT | JavaScript |

Validation data is used for prompt/evidence-selection development and for
predeclared development gates. The benchmark in `../benchmark/` is the
held-out test set and is frozen before training.

## Record format

Each line of `train.jsonl` and `validation.jsonl` is one JSON object:

- `id` - stable identifier, for example `fd-train-0001`.
- `split` - `train` or `validation`.
- `repo` - repository id, URL, commit and license.
- `language` - source language of the target symbol.
- `category` - `function`, `class`, `error_handling`, `configuration`,
  `file_relationship` or `insufficient_evidence`.
- `question` - user question in English.
- `evidence` - ordered list of code chunks shown to the model. Each chunk has
  `path`, `symbol`, `start_line`, `end_line`, and `source`. Chunk text is an
  exact UTF-8 slice from the pinned repository; line ranges are one-based and
  inclusive.
- `answer` - the CCP explanation contract:
  `{"insufficient_evidence": bool, "claims": [{"text": str, "evidence": [int]}]}`.
  Evidence IDs are one-based positions in `evidence`. For negative examples the
  target chunk is omitted and the answer is an abstention with no claims.
- `provenance` - generator model and revision, prompt version, generation time,
  validation checks passed, and review status.
- `license` - license of the source repository.

The model input is exactly the system prompt and JSON user message built by
`ccp explain` (`src/explain.rs`). Extra metadata is stored outside the model
input and is never shown to the student during training.

## Generation and verification

1. Select target chunks from function, method, class, struct and impl symbols
   with bounded size (400-2400 bytes). Small chunks are preferred to keep
   contexts short on the 6 GB reference GPU.
2. Add 1-2 distractor chunks from other symbols in the same repository, placed
   after the target chunk. Distractors make citation selection non-trivial.
3. A local teacher (`qwen2.5-coder:7b`, digest
   `dae161e27b0e...`) reads the same explanation contract and proposes one
   question and a grounded answer. Teacher output is candidate data, not
   ground truth.
4. Automated verification rejects a candidate when:
   - the answer fails the existing CCP validator (JSON/schema, empty claims,
     uncited claims or out-of-range evidence IDs);
   - positive examples have no claim citing the target chunk;
   - a claim contains a code-like identifier (snake_case, dotted or camelCase)
     that does not appear in its cited evidence sources;
   - secret-like text is detected, or the question or claim is duplicated;
   - the teacher output fails to parse as JSON.
5. Negative examples reuse a verified question while removing the target
   chunk from the evidence. The expected answer is
   `{"insufficient_evidence": true, "claims": []}`. This tests abstention on
   incomplete evidence without requiring another teacher call.
6. A small validation set is kept from disjoint repositories. Human review of
   generated examples is still required before any model or dataset release;
   this run records `review: "automated-only"`.

## Privacy and licensing

Only public repositories are used. No credentials, private repositories or
user repositories are included. Secret scanning runs on candidate claim text
and on evidence chunks before writing. Repository licenses and notices are
listed above and in `../artifacts/NOTICE.md`. Generated examples inherit the
source repository license; check the project and model licenses before
distributing weights or data.

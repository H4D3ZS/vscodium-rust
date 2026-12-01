# kortex-aim

Library `kortex_aim`, MIT. A workspace index ("catalog") you can query for the
source excerpts relevant to a prompt. Pure Rust, no unsafe FFI surface.

## What it does

- `chunk`: splits source files into overlapping line-based chunks.
- `embed`: `HashEmbedder` (lexical feature hashing, no network) and
  `embed_http::HttpEmbedder` (dense vectors from a local Lemonade, OpenAI-style
  or Ollama server).
- `catalog`: writes and memory-maps a catalog directory:
  `catalog.aim` (chunk table, path heap, centroid, IDF table, zstd payload),
  `catalog.tvim` (turbovec quantized vectors), `catalog.json` (embedder id and
  build settings), optional `catalog.ivf` (coarse partition index).
  Queries: dense search, scoped search, hybrid (dense + BM25 + definition match),
  and budgeted page-fault retrieval.
- `delta`, `watch`: in-memory overlay of edited files over the immutable
  catalog, fed by a debounced file watcher.
- `gate`: a heuristic that decides whether a prompt should trigger retrieval.
- `heat`, `ternary`, `ivf`: payload pinning, sign-code pre-filter, partition index.

## Binaries

- `aim-index build|query|stats`: build and inspect a catalog.
- `aim-mcp`: MCP server on stdio exposing `kortex_search` and
  `kortex_find_definition` over one catalog.

## Tests

`cargo test` runs unit tests and `tests/roundtrip.rs` (build, reopen, query,
corruption detection, delta overlay, watcher).

## Not included

Retrieval quality and speed on large corpora are not benchmarked in this crate.
Dense embeddings need an external server; without one only the hash embedder works.

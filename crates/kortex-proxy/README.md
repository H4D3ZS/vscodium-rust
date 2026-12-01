# kortex-proxy

Library `kortex_proxy`, MIT. Two local HTTP proxies for LLM traffic (axum, reqwest).

## `retrieval` (default port 1536)

Accepts Ollama (`/api/generate`, `/api/chat`), OpenAI (`/v1/chat/completions`)
and Anthropic (`/v1/messages`) requests. It takes the last user turn, searches a
`kortex-aim` catalog under a wall-clock budget, and prepends the chunks that clear
the gate as a system block. With no catalog, a gated-out query, or a timeout, the
request is forwarded unchanged. Other paths are relayed to the Ollama upstream.

- `server`: router and forwarding. Upstreams: `KORTEX_UPSTREAM_OLLAMA`,
  `KORTEX_UPSTREAM_OPENAI`, `KORTEX_UPSTREAM_ANTHROPIC`.
- `inject`: per-dialect payload rewriting.
- `context`: query extraction, gating, catalog search, file watcher.
- `host`: in-process `start` / `stop` / `status`; builds the catalog if missing.
  The caller resolves the upstream, so it can chain through another proxy.
- Binary `aim-proxy` serves the router standalone.

## `kvcache` (llama.cpp only)

Fronts a llama-server and persists KV slots to disk, keyed by a hash of the
tokenized prompt prefix.

- `store`: on-disk index, LRU eviction under a byte budget.
- `llamacpp`: tokenize and slot save/restore client.
- `proxy`, `intercept`, `save`, `forward`: request path (restore on a prefix hit,
  save after the response).
- `response_cache` (`KORTEX_TIER2=1`): exact-match response cache.
- `anchors` (`KORTEX_KV_ANCHORS=1`): extra save points at message boundaries.
- `anthropic`: Anthropic Messages to OpenAI translation and back.
- `rewrite`: `RequestRewriter` hook run on chat bodies before the prefix is hashed.
- `telemetry`, `trace`: counters and an optional compute-trace file.
- Without the slot API on the upstream, requests are forwarded untouched.

## Tests

`cargo test`: per-module unit tests plus `tests/passthrough.rs` (retrieval router
against recording upstreams). Cache hit rate and token savings are not benchmarked here.

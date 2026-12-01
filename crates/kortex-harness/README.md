# kortex-harness

MIT. Rewrites an OpenAI-style `/v1/chat/completions` request body in place so a
large agent tool set fits a small context window. No model calls, no network;
it only walks and edits the JSON.

## What it does

- `tool_digest`: replaces the long tail of `tools` schemas with one compact
  signature block; core tools (read, write, edit, bash, grep, ...) stay inline.
- `contract`: a fixed tool-calling contract, an optional GBNF grammar, and a
  synthetic `expand` tool that returns one full schema on request.
- `tool_output`: shrinks large tool results (JSON and plain text) and stashes
  the original for a `recall` tool.
- `response_steer`: prepends a terse-response directive and caps `max_tokens`
  by a coarse effort class.
- `stash`: process-global, bounded store of the full schemas that were
  compacted, keyed by model id. `turn_stash`: the same for original tool
  output / turn text, bounded to about 2 MB, keyed by an opaque id.

Entry point: `compress_openai_request(&mut body, &HarnessConfig) -> HarnessReport`.
The report counts what changed; the caller decides what to do with the counts.

## Configuration (env)

- `KORTEX_HARNESS` (default on): `0`/`false`/`off` disables everything.
- `KORTEX_HARNESS_GRAMMAR`: `1` adds the GBNF grammar to the request.
- `KORTEX_HARNESS_TOOL_OUTPUT`, `KORTEX_HARNESS_STEER`: per-pass switches; size
  knobs are read in `ToolOutputConfig::from_env` / `SteerConfig::from_env`.

Token counts are an approximation (characters / 4), not a tokenizer.

## Test

    CARGO_SHARED_DEPS=0 cargo test

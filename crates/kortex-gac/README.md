# kortex-gac

MIT. Plans which GGUF tensors go to GPU or CPU, and launches `llama-server`
with that plan.

## What it does

1. `profiler`: reads a GGUF (via `candle-core`), dequantises a sample of rows
   (default 256) from each 2D weight tensor and computes three numbers per
   tensor (mean cosine spread `d_bar`, participation-ratio dimension `d_eff`,
   spectral concentration `rho`). Writes `<model>.geometry.aim` (JSON).
2. `planner`: classifies tensors as tight / spread / borderline against a VRAM
   budget and a `theta`, and emits `--n-gpu-layers` plus `--override-tensor`
   rules (`TierPlan`).
3. `launcher`: spawns `llama-server`, keeps one server in a global slot, tails
   its log, polls `/health`, stops it.
4. `local_ggufs`: lists `.gguf` files in the usual HF / LM Studio / Lemonade
   cache directories.

`llama-server` is found by (in order): an explicit path, a bundled copy next
to the cwd or executable, then `core_kit::runtime_env::resolve_tool`
(`LLAMA_SERVER` env var, then the login shell's `PATH`).

## CLI

    kortex-gac-cli profile --model <gguf>
    kortex-gac-cli plan --profile <p.aim> [--vram-mb 8192] [--theta 0.85]
    kortex-gac-cli render --plan <plan.json>
    kortex-gac-cli launch --plan <plan.json> --model <gguf>

## Not claimed

The placement heuristic has not been benchmarked here against plain
`--n-gpu-layers`.

## Test

    CARGO_SHARED_DEPS=0 cargo test

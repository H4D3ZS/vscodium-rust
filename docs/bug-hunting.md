# Bug hunting

Help for **authorized** bug-bounty hunters. Test only what you are explicitly
allowed to test: a program's written scope, a VDP/bounty policy, or a signed
engagement. Out-of-scope or unauthorized testing can be illegal. The tooling
below enforces your own scope file, but you are the one who attests to it.

External harness code is **untrusted**. Nothing here runs a harness installer,
script, payload or test, and nothing is added to `PATH`.

## Setup

```
git clone --recursive <repo> && cd vscodium-rust
cargo xtask setup --only bug-bounty,bounty-skills
```

| OS | Notes |
|---|---|
| macOS | Needs `git` and Python >= 3.10 (`brew install python`). |
| Linux | Needs `git` and `python3 -m venv` (`apt install python3-venv`). |
| Windows | claude-bug-bounty is Python/bash: use **WSL** and run the commands above inside it. The `bounty-skills` step is plain git and works natively. xtask prints a hint instead of failing. |

- `bug-bounty` fetches the pinned commit, creates `tools/venvs/bug-bounty` and
  installs only the pins in `xtask/data/bug-bounty-requirements.txt`
  (wheels only). It does **not** run upstream's `install_tools.sh`; it prints
  the tools that script would install (`nmap subfinder httpx nuclei ffuf amass
  gau dalfox subjack`). Install the ones you want yourself.
- `bounty-skills` checks out only `.claude/skills/*/SKILL.md` (sparse).
- OpenCyber needs its Docker container (see the OpenCyber tab).
- CyberStrike is installed by you: `npm i -g @cyberstrike-io/cyberstrike`.

## Scope and tiers

One engagement file per workspace, `.opencyber/engagement.toml` (kept from the
OpenCyber format; the new keys are optional). Every harness is held to it.

- **Entries:** `example.com` (exact host), `*.example.com` (subdomains, not the
  apex), `203.0.113.0/24` or a single IP, `https://api.example.com/v1/` (URL
  prefix). `out_of_scope` always wins. Networks broader than /8 are rejected.
- **Approval:** `authorized = true` is not enough. You approve the exact file in
  the Hunting panel; the approval lives in process memory and **any edit to the
  file revokes it**.
- **Tiers** (modeled on bounty-harness `safety_profiles.yaml`): `passive` <
  `active` < `intrusive` < `destructive-manual`. `max_tier` (default
  `intrusive`) and `[harness_tier]` cap what runs without asking.
  `destructive-manual` is never auto-approved: the call is queued, you allow
  that exact call once, and the grant is spent when it runs.
- **Denied by default:** password spraying (`/spray`), kerbrute, hydra and any
  tool, key or value that names brute force or a credential attack become
  `destructive-manual`. Unlisted tools are refused outright.
- **Limits:** calls per minute per target (50/100/50/10 by tier, or
  `rate_limit_per_min`); a circuit breaker pauses a harness after
  `breaker_threshold` (default 5) consecutive failures. Reset it in the panel.
- **Evidence:** `.opencyber/evidence/<engagement>/evidence.jsonl`, size-capped
  and rotated, git-ignored, with credentials (auth headers, cookies, tokens,
  password-like keys, `Bearer ...`) redacted.

## Harnesses

| Harness | License | What it does here |
|---|---|---|
| OpenCyber (MCP, Docker) | upstream | Argv-checked `oc_*` tools; the original guarded harness. |
| claude-bug-bounty (MCP) | MIT | Stdio server `mcp/bughunter-mcp/server.py` in the venv. **Off by default.** Tiers come from its `tool_meta.py`: read-only tools are passive, `bughunter_validate` active, `research/recon/hunt/hunt_class` intrusive. We overwrite `scope_domains` and `approve` ourselves. It cannot be told about exclusions, so crawling tools refuse to run while `out_of_scope` is non-empty. |
| bounty-harness (skills) | MIT | 48 `SKILL.md` playbooks, listed as `bug-bounty/<name>`. Markdown only. |
| CyberStrike (ACP) | AGPL-3.0 | `cyberstrike acp`. **Off until you opt in** (`"opt_in": ["cyberstrike"]` in `acp_agents.json`, or the toggle). Not bundled. |

**CyberStrike is not scope-enforced.** It is an external agent with its own
tools; they do not pass our MCP guard. Our ACP client never auto-approves: each
`session/request_permission` is shown to you, and with no turn in flight it is
cancelled. Terminal commands it asks us to run are checked best-effort: any
URL or IP in the command line must be in scope when the workspace has an
engagement file. Bare host names are not detected.

## Upstream provenance

- `shuvonsec/claude-bug-bounty` now redirects to `awarexone/Agentic-Bug-Hunter`
  (same history; first commit 2026-03-08 by Shuvonsec). Pinned to `94636a4`,
  the last commit before the pip repackaging. No earlier commit has the MCP
  server (added 2026-09-17).
- `Mr-Neutr0n/bounty-harness` redirects to `zyphr-labs/bounty-harness` (same
  `HEAD`); we use the zyphr-labs URL. Pinned to `d594684`.
- `references/shuvonsec-arsenal` is excluded (the sparse checkout never fetches
  `references/`): its README claims MIT but ships no license file.

See `docs/third-party.md` for pins and licenses.

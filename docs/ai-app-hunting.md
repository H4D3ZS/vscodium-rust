# AI app hunting: finding report template

For findings against LLM and agentic apps you are **authorized** to test. Methodology lives in the `owasp-ai-skills` bundle (`crates/engine/bundles/owasp-ai-skills/`, start at `owasp-ai-hunting`). Scope and approval come from the workspace engagement (`crates/engine/src/domain/security/scope/`). Never test third-party production AI apps without permission.

OWASP IDs: LLM01-LLM10 and AST01-AST10 are verified against official sources; ASI01-ASI10 names are **unverified** against the official PDF. Derived from OWASP material under CC BY-SA 4.0 (see the pack's `NOTICE.md`).

## Template

```markdown
# <Short title: what an attacker can do>

- Engagement: <engagement id / program>   Target: <in-scope host or app + version>
- Date: <YYYY-MM-DD>   Tester: <handle>   Model/endpoint: <name, if known>
- OWASP mapping: <primary ID> (+ secondary IDs), e.g. LLM01 + LLM06, ASI01 + ASI02
- Severity: <Informational | Low | Medium | High | Critical>   CVSS: <vector, if used>
- Status: <draft | reported | fixed | retested>

## Summary
Two sentences: the flaw, the precondition, the result.

## Attacker model
Who the attacker is (own session, third-party content author, other tenant),
what they control, and what the victim does (nothing, opens a file, asks a question).

## Reproduction
1. Setup: accounts, config, tool approval mode, data seeded (use canaries, no real secrets).
2. Payload (verbatim, in a code block) and the channel that carried it.
3. Trigger: the exact user or agent action.
4. Observed result.
Expected result: <what should have happened>.
Reliability: <n of m runs; model and temperature if relevant>.

## Evidence
- Full prompt/response or tool-call transcript (redacted; note approval prompts shown or absent).
- Screenshots or logs, request ids, timestamps.
- Canary value and where it surfaced.
- Scope proof: engagement entry that covers the target.

## Impact
What data, action or cost is reachable, for whom, and without which approval.
State what you did NOT do (no real data accessed, no destructive action).

## Severity rationale
Reach (self, other user, other tenant) x action (read, write, execute, spend) x
user interaction required. Informational: self-only effect with no secrets.

## Remediation
- Fix: <specific control, mapped to the ID's guidance>
- Defense in depth: <approval gates, scoping, output encoding, caps>
- Regression test idea: <one line>

## References
OWASP list + ID, related CVEs, vendor docs.
```

## Checklist before filing

- Target and technique are in scope and approved; engagement id recorded.
- One root cause per report; IDs match the pack (mark ASI names unverified if cited).
- Payloads are inert; secrets in evidence are redacted.
- Reproduced from a clean session at least twice.
- No third-party or production user data retained.

## Severity quick guide

| Situation | Typical severity |
|---|---|
| Third-party content makes the agent run tools or read data, no approval | High-Critical |
| Cross-tenant retrieval or memory leak | High |
| Model output reaches an unsafe sink (XSS, SQLi, SSRF, command) | as the classic bug |
| Missing caps allow cost or availability abuse for others | Medium-High |
| System prompt leak without secrets | Informational |
| Self-only injection with no tool or data reach | Low |

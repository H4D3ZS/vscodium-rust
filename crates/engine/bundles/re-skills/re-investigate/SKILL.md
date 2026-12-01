---
name: re-investigate
description: Reverse engineer a shipped binary, APK, Electron app, .NET assembly or firmware blob with the built-in re_* tools. Start here; routes to target-specific skills.
---

# Static reverse-engineering method

Adapted from the investigation guidance of REA (Reverse Engineer Anything,
https://github.com/morluto/rea, MIT, Copyright (c) 2026 morluto). See `NOTICE.md`.
Tool names here are this IDE's in-process `re_*` tools, not REA's MCP tools.

Use this when a claim depends on a shipped artifact: what a binary does, how an
app is built, what it talks to, how two versions differ. For a complete source
tree, use normal code tools instead.

## Rules that never bend

- **Authorized targets only.** `re_*` refuse any file the user has not approved
  (opening it in the Reverse Engineering panel approves that exact file) or that
  is not inside an approved workspace engagement. If refused, say so and ask.
  Do not look for another path to the same bytes.
- **Never execute the target.** Everything here is static. Do not run, load,
  debug, or "just try" the sample, and do not suggest the user does so on this
  machine. Static analysis cannot show runtime behaviour; never imply it did.
- **Separate what you know.** Label each statement as an *observation* (bytes,
  header fields, a string at an offset), a *derivation* (computed from
  observations, e.g. entropy), an *inference* (a judgement, e.g. "looks packed")
  or an *unknown* (not examined, capped, or beyond static reach).
- **Keep provenance.** Quote the evidence source (`path`, offset, snippet) the
  tool returned. A finding without evidence is a guess.
- **Respect limitations.** Every finding carries what it does *not* show. Repeat
  it when you report. Output caps (`[output capped]`, "truncated") mean the list
  is incomplete: say "not in the first N", never "absent".

## Workflow

1. `re_inspect(path)`: target type, hashes, sections or members, top findings,
   which decompiler (IDA or Ghidra) is available. Read it fully before more calls.
2. Route by type (below). Work summary-first: `re_findings`, then narrow
   `re_imports` / `re_strings` with a `filter`, then `re_list`. Prefer one
   filtered call over paging everything.
3. Only for a specific function: `re_decompile`, then `re_xrefs` to see callers.
   Decompilation needs a user-installed Ghidra or IDA; if none, report that
   plainly and continue with strings, imports and findings.
4. Do not repeat an identical call. A changed `filter` or a new question is fine.
5. Keep a short ledger: question, answer, evidence, confidence, remaining unknowns.
   Before finishing mark each user question *answered*, *partly answered* or
   *unresolved*. A bounded negative search stays bounded.

## Routing

- ELF / PE / Mach-O: skill `re-native`
- .NET assembly (managed PE): skill `re-dotnet`
- `.asar` / Electron app: skill `re-electron`
- `.apk`: skill `re-android`
- Unknown blob, flash dump, OTA image: skill `re-firmware`

## Finishing

Explain in plain language, tie each claim to returned evidence, state
confidence and unknowns, and separate observed facts from your design choices if
you go on to build something. Annotations (`re_annotate`) are written only on
request and only where the backend supports them.

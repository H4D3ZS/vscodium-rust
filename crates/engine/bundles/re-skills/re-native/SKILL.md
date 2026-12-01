---
name: re-native
description: Investigate ELF, PE and Mach-O executables with re_* tools - headers, sections and entropy, imports, strings, hardening, packers, suspicious APIs, then targeted decompilation.
---

# Native binaries (ELF / PE / Mach-O)

Adapted from REA's native-binary guidance (MIT, morluto; see `NOTICE.md`).
Read skill `re-investigate` first for the evidence rules.

## Order of work

1. `re_inspect`: format, architecture, entry, libraries, hardening flags
   (ASLR/DEP/CFG for PE; PIE/NX stack/RELRO/BIND_NOW for ELF; code-signature and
   entitlement keys for Mach-O, present but **not verified**).
2. `re_findings`: packer section names, high-entropy sections (>7.2 bits/byte),
   W+X sections, API clusters (injection, anti-debug, keylogging, downloader,
   persistence, command execution), embedded URLs and key markers.
   Entropy and API names are leads, not behaviour: a compressed resource also
   has high entropy; an import shows capability, not reachability.
3. `re_imports filter=<theme>` (e.g. `socket`, `Crypt`, `ptrace`) to size a
   capability. No imports in a non-trivial PE suggests a packer or manual
   resolution; say that as an inference.
4. `re_strings filter=<theme>`: URLs, paths, registry keys, format strings,
   error messages. Offsets are file offsets; UTF-16 strings are marked `utf16`.
5. `re_list what=functions filter=<name>` to pick candidates, then
   `re_decompile function=<name or 0x..>`. Choose functions from evidence
   (an import's caller via `re_xrefs`, a string's referrer), not by guessing.
   Do not assume the entry function is called `main` or `entry`.

## Cautions

- A fat Mach-O is analyzed for its first slice only; say so.
- Stripped binaries have few function names; use addresses from `re_xrefs`.
- Authenticode / code-signature presence is not validity.
- Overlay data after the last PE section (`overlay_bytes`) is a common place for
  appended payloads; report its offset and size, and do not claim its contents.
- Anything that needs running the sample (unpacking at runtime, network
  behaviour, decrypted config) is an *unknown* for this toolset.

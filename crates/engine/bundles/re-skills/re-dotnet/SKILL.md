---
name: re-dotnet
description: Investigate .NET (CLI) assemblies with re_* tools - types, methods, P/Invoke, assembly references, dynamic loading, obfuscation hints.
---

# .NET assemblies

Adapted from REA's managed-code guidance (MIT, morluto; see `NOTICE.md`).
Read `re-investigate` first.

- `re_inspect` shows the CLR runtime string, assembly name and counts. The PE
  parts (sections, entropy, hardening) are analyzed like any native PE.
- `re_list what=entries` lists `type Namespace.Name`, `assembly-ref X` and
  `pinvoke lib!Function` rows. P/Invoke rows are the managed-to-native boundary:
  they are also merged into `re_imports`, so API clusters (injection, process
  creation) show up even though the code is managed.
- `re_list what=functions` gives `Type::Method` with the method-body RVA in
  `address` (0 means abstract or extern). There is no IL decompiler built in:
  `re_decompile` goes through Ghidra/IDA and may not understand IL; say so rather
  than present native pseudocode as C#.
- Signals worth reporting, each with its limitation: `Assembly.Load*` /
  `DefineDynamicAssembly` MemberRefs (dynamic code, not proof of use),
  non-printable or non-ASCII type names (renaming obfuscation only; other
  protections unassessed), a missing or tiny type list with a large overlay
  (possible packed payload).
- Resources, embedded assemblies and string heaps (`#US`) are not decoded;
  `re_strings` carves UTF-16 text from raw bytes, which covers most `#US` text.
- NativeAOT and single-file bundles are native PE/ELF, not CLI metadata: use
  `re-native`.

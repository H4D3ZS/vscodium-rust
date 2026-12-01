---
name: re-android
description: Investigate Android APKs with re_* tools - decoded manifest, permissions, exported components, dex classes and strings, native libraries, archive safety.
---

# Android APKs

Adapted from REA's Android guidance (MIT, morluto; see `NOTICE.md`).
Read `re-investigate` first.

1. `re_inspect`: package, version, min/target SDK, permission list, member and
   class counts, signing-block presence (**not verified**).
2. `re_findings`: dangerous permissions (SMS, accessibility, install-packages,
   overlay, call log, microphone, ...), `debuggable`, cleartext traffic,
   backup, and exported services/receivers/providers without a permission.
   A permission is declared, not granted or used; an exported component is
   reachable by other apps per manifest rules, but whether code validates callers
   is a question for decompilation.
3. `re_list what=entries filter=exported` lists components with `[exported]`;
   `filter=class ` lists dex classes (all dex files, capped); `filter=lib/`
   lists native libraries per ABI (analyze those separately as ELF).
4. `re_strings filter=http` / `filter=api` etc. read dex string tables (tagged
   with the dex file name). Hard-coded endpoints and keys are leads.
5. For code, `re_decompile` needs a user-installed decompiler and handles native
   code best; for Dalvik bytecode report that readable Java needs a dedicated
   tool and keep to class, string and manifest evidence.

## Cautions

- The zip is read in memory with entry-path, symlink, size and
  compression-ratio guards. A member that escapes the archive root is a finding
  (zip-slip pattern), not extracted.
- `resources.arsc`, signatures and obfuscated names are not decoded or verified.
- Runtime behaviour (network, dynamic code loading, anti-emulator) is unknown
  from static evidence. Never install or run the APK on the user's device or
  emulator as part of this workflow.

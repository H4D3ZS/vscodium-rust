---
name: re-firmware
description: Triage firmware blobs and unknown files with re_* tools - signature scan for embedded archives and filesystems, entropy regions, embedded keys.
---

# Firmware blobs

Adapted from REA's firmware guidance (MIT, morluto; see `NOTICE.md`).
Read `re-investigate` first.

The scan is binwalk-like, pure Rust, single pass, capped. It finds, it does not
unpack: nothing is decompressed, mounted or executed.

1. `re_inspect`: overall entropy, signature-hit count, high-entropy regions.
2. `re_list what=entries`: `offset: signature` rows in file order (gzip, xz,
   zstd, zip, squashfs, cramfs, UBI/UBIFS, ext, uImage, Android boot, DTB, ELF,
   PEM keys). Offsets are where the magic starts; filesystem magics that sit
   inside the structure are reported at the structure start.
3. `re_findings filter=signature` carries the raw bytes at each hit. Magic
   numbers produce false positives; short ones (gzip, bzip2, zip) are filtered
   by a few header sanity checks only. State this as medium confidence unless a
   second observation (a plausible size, a valid header field) supports it.
4. `re_findings filter=entropy`: regions above 7.5 bits/byte are compressed or
   encrypted; entropy cannot tell which. Large flat high-entropy regions with
   no signature often mean an encrypted or vendor-compressed partition.
5. A PEM private key hit is a high-severity leak candidate: report offset and
   type only; do not reproduce the key material in your answer.
6. `re_strings filter=<theme>`: versions, build paths, URLs, default credentials
   hints, bootloader banners.

## Next steps (ask the user first)

To go deeper the user must carve the region at the reported offset with a tool
of their choice (for example dd) into a new file and open it, which approves
it as a separate target. Never write extracted data over the original.
For ELF found inside, analyze the carved file with `re-native`.

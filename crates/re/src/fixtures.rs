//! Synthetic fixtures built byte by byte; no third-party binaries are committed.

use std::io::Write;

fn put(v: &mut Vec<u8>, at: usize, bytes: &[u8]) {
    if v.len() < at + bytes.len() {
        v.resize(at + bytes.len(), 0);
    }
    v[at..at + bytes.len()].copy_from_slice(bytes);
}

/// Minimal PE32+ with one RWX section `.text` (RVA 0x1000, file offset 0x200)
/// holding `section` bytes and the given (index, rva, size) data directories.
pub fn pe(section: &[u8], dirs: &[(usize, u32, u32)]) -> Vec<u8> {
    let mut f = vec![0u8; 0x200];
    put(&mut f, 0, b"MZ");
    put(&mut f, 0x3c, &0x40u32.to_le_bytes());
    put(&mut f, 0x40, b"PE\0\0");
    put(&mut f, 0x44, &0x8664u16.to_le_bytes()); // machine
    put(&mut f, 0x46, &1u16.to_le_bytes()); // sections
    put(&mut f, 0x54, &0xF0u16.to_le_bytes()); // optional header size
    put(&mut f, 0x56, &0x22u16.to_le_bytes()); // characteristics
    let o = 0x58;
    put(&mut f, o, &0x20bu16.to_le_bytes());
    put(&mut f, o + 16, &0x1000u32.to_le_bytes()); // entry
    put(&mut f, o + 24, &0x1_4000_0000u64.to_le_bytes()); // image base
    put(&mut f, o + 32, &0x1000u32.to_le_bytes()); // section alignment
    put(&mut f, o + 36, &0x200u32.to_le_bytes()); // file alignment
    put(&mut f, o + 56, &0x2000u32.to_le_bytes()); // size of image
    put(&mut f, o + 60, &0x200u32.to_le_bytes()); // size of headers
    put(&mut f, o + 68, &3u16.to_le_bytes()); // subsystem
    put(&mut f, o + 108, &16u32.to_le_bytes()); // data dirs
    for (i, rva, size) in dirs {
        put(&mut f, o + 112 + i * 8, &rva.to_le_bytes());
        put(&mut f, o + 116 + i * 8, &size.to_le_bytes());
    }
    let sh = o + 0xF0;
    put(&mut f, sh, b".text\0\0\0");
    put(&mut f, sh + 8, &(section.len() as u32).to_le_bytes());
    put(&mut f, sh + 12, &0x1000u32.to_le_bytes());
    put(&mut f, sh + 16, &(section.len() as u32).to_le_bytes());
    put(&mut f, sh + 20, &0x200u32.to_le_bytes());
    put(&mut f, sh + 36, &0xE000_0020u32.to_le_bytes()); // RWX code
    f.extend_from_slice(section);
    f
}

/// PE importing process-injection APIs from kernel32 and carrying two strings.
pub fn pe_injector() -> Vec<u8> {
    let mut s = vec![0u8; 0x400];
    put(
        &mut s,
        0,
        &[
            0x00, 0x11, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x00, 0x12, 0, 0, 0x40, 0x11, 0, 0,
        ],
    );
    let names: [(&str, u32); 3] = [
        ("VirtualAllocEx", 0x1220),
        ("WriteProcessMemory", 0x1240),
        ("CreateRemoteThread", 0x1260),
    ];
    for (i, (n, rva)) in names.iter().enumerate() {
        put(&mut s, 0x100 + i * 8, &u64::from(*rva).to_le_bytes());
        put(&mut s, 0x140 + i * 8, &u64::from(*rva).to_le_bytes());
        put(&mut s, (*rva as usize) - 0x1000 + 2, n.as_bytes());
    }
    put(&mut s, 0x200, b"kernel32.dll\0");
    put(
        &mut s,
        0x300,
        b"http://evil.example/payload\0Software\\Microsoft\\Windows\\CurrentVersion\\Run\0",
    );
    pe(&s, &[(1, 0x1000, 40)])
}

/// ELF64 LE with an executable stack, a `main` symbol and two telling strings.
pub fn elf() -> Vec<u8> {
    let mut f = vec![0u8; 0x2c0];
    put(&mut f, 0, b"\x7fELF\x02\x01\x01");
    put(&mut f, 16, &2u16.to_le_bytes()); // ET_EXEC
    put(&mut f, 18, &62u16.to_le_bytes()); // x86_64
    put(&mut f, 20, &1u32.to_le_bytes());
    put(&mut f, 24, &0x401000u64.to_le_bytes()); // entry
    put(&mut f, 32, &0x40u64.to_le_bytes()); // phoff
    put(&mut f, 40, &0x180u64.to_le_bytes()); // shoff
    put(&mut f, 52, &64u16.to_le_bytes());
    put(&mut f, 54, &56u16.to_le_bytes());
    put(&mut f, 56, &2u16.to_le_bytes()); // phnum
    put(&mut f, 58, &64u16.to_le_bytes());
    put(&mut f, 60, &5u16.to_le_bytes()); // shnum
    put(&mut f, 62, &4u16.to_le_bytes()); // shstrndx
                                          // PT_LOAD (R+X) and PT_GNU_STACK (RWX)
    put(&mut f, 0x40, &1u32.to_le_bytes());
    put(&mut f, 0x44, &5u32.to_le_bytes());
    put(&mut f, 0x50, &0x400000u64.to_le_bytes()); // p_vaddr
    put(&mut f, 0x60, &0x2c0u64.to_le_bytes()); // p_filesz
    put(&mut f, 0x68, &0x2c0u64.to_le_bytes()); // p_memsz
    put(&mut f, 0x78, &0x6474e551u32.to_le_bytes()); // PT_GNU_STACK
    put(&mut f, 0x7c, &7u32.to_le_bytes()); // RWX stack
    put(
        &mut f,
        0xb0,
        b"\x55\x48\x89\xe5\xc3 http://c2.example/beacon /bin/sh -c id\0",
    );
    // .symtab at 0x100: null + main (FUNC, GLOBAL, shndx 1)
    put(&mut f, 0x118, &1u32.to_le_bytes());
    put(&mut f, 0x11c, &[0x12, 0]);
    put(&mut f, 0x11e, &1u16.to_le_bytes());
    put(&mut f, 0x120, &0x401000u64.to_le_bytes());
    put(&mut f, 0x128, &16u64.to_le_bytes());
    put(&mut f, 0x130, b"\0main\0");
    let shstr = b"\0.text\0.symtab\0.strtab\0.shstrtab\0";
    put(&mut f, 0x140, shstr);
    let sh = |f: &mut Vec<u8>,
              i: usize,
              name: u32,
              ty: u32,
              flags: u64,
              off: u64,
              size: u64,
              link: u32,
              entsize: u64| {
        let b = 0x180 + i * 64;
        put(f, b, &name.to_le_bytes());
        put(f, b + 4, &ty.to_le_bytes());
        put(f, b + 8, &flags.to_le_bytes());
        put(f, b + 16, &(0x401000u64 + off).to_le_bytes());
        put(f, b + 24, &off.to_le_bytes());
        put(f, b + 32, &size.to_le_bytes());
        put(f, b + 40, &link.to_le_bytes());
        put(f, b + 56, &entsize.to_le_bytes());
    };
    sh(&mut f, 1, 1, 1, 6, 0xb0, 0x40, 0, 0);
    sh(&mut f, 2, 7, 2, 0, 0x100, 48, 3, 24);
    sh(&mut f, 3, 15, 3, 0, 0x130, 6, 0, 0);
    sh(&mut f, 4, 23, 3, 0, 0x140, shstr.len() as u64, 0, 0);
    f
}

/// Header-only 64-bit little-endian Mach-O executable (arm64, no load commands).
pub fn macho() -> Vec<u8> {
    let mut f = vec![0u8; 64];
    put(&mut f, 0, &0xfeed_facfu32.to_le_bytes());
    put(&mut f, 4, &0x0100_000cu32.to_le_bytes());
    put(&mut f, 12, &2u32.to_le_bytes()); // MH_EXECUTE
    f
}

fn heap(strings: &[&str]) -> (Vec<u8>, Vec<u16>) {
    let mut h = vec![0u8];
    let mut idx = Vec::new();
    for s in strings {
        idx.push(h.len() as u16);
        h.extend_from_slice(s.as_bytes());
        h.push(0);
    }
    (h, idx)
}

/// A .NET assembly: type `Evil.Ns.Dropper` with method `Run`, a P/Invoke of
/// `kernel32!VirtualAllocEx`, a `Load` MemberRef and an `mscorlib` reference.
pub fn dotnet() -> Vec<u8> {
    let (strs, i) = heap(&[
        "<Module>",
        "Evil.Ns",
        "Dropper",
        "Run",
        "mscorlib",
        "kernel32",
        "VirtualAllocEx",
        "Load",
        "Fixture",
    ]);
    let (m, ns, dropper, run, corlib, k32, vae, load, asm) =
        (i[0], i[1], i[2], i[3], i[4], i[5], i[6], i[7], i[8]);
    let mut t = vec![0u8; 24];
    t[4] = 2; // major
    let valid: u64 = (1 << 0)
        | (1 << 2)
        | (1 << 6)
        | (1 << 0xA)
        | (1 << 0x1A)
        | (1 << 0x1C)
        | (1 << 0x20)
        | (1 << 0x23);
    put(&mut t, 8, &valid.to_le_bytes());
    for rows in [1u32, 2, 2, 1, 1, 1, 1, 1] {
        t.extend_from_slice(&rows.to_le_bytes());
    }
    let w16 = |t: &mut Vec<u8>, v: u16| t.extend_from_slice(&v.to_le_bytes());
    let w32 = |t: &mut Vec<u8>, v: u32| t.extend_from_slice(&v.to_le_bytes());
    // Module
    for v in [0, m, 0, 0, 0] {
        w16(&mut t, v);
    }
    // TypeDef x2: flags, name, ns, extends, FieldList, MethodList
    for (name, nsp) in [(m, 0), (dropper, ns)] {
        w32(&mut t, 0);
        for v in [name, nsp, 0, 1, 1] {
            w16(&mut t, v);
        }
    }
    // MethodDef x2: rva, implflags, flags, name, sig, ParamList
    for (rva, name) in [(0x2050u32, run), (0, vae)] {
        w32(&mut t, rva);
        for v in [0, 0, name, 0, 1] {
            w16(&mut t, v);
        }
    }
    for v in [0, load, 0] {
        w16(&mut t, v); // MemberRef
    }
    w16(&mut t, k32); // ModuleRef
    for v in [0, (2 << 1) | 1, vae, 1] {
        w16(&mut t, v); // ImplMap
    }
    w32(&mut t, 0); // Assembly: hash alg, version x4, flags, pubkey, name, culture
    for v in [1, 0, 0, 0] {
        w16(&mut t, v);
    }
    w32(&mut t, 0);
    for v in [0, asm, 0] {
        w16(&mut t, v);
    }
    for v in [1, 0, 0, 0] {
        w16(&mut t, v); // AssemblyRef: version x4, flags, pubkey, name, culture, hash
    }
    w32(&mut t, 0);
    for v in [0, corlib, 0, 0] {
        w16(&mut t, v);
    }
    let mut md = Vec::new();
    md.extend_from_slice(&0x424A_5342u32.to_le_bytes());
    md.extend_from_slice(&[1, 0, 1, 0, 0, 0, 0, 0]);
    md.extend_from_slice(&12u32.to_le_bytes());
    md.extend_from_slice(b"v4.0.30319\0\0");
    md.extend_from_slice(&[0, 0, 2, 0]);
    let hdr_len = md.len() + 8 + 4 + 8 + 12;
    let strs_padded = (strs.len() + 3) & !3;
    for (off, size, name) in [
        (hdr_len, t.len(), &b"#~\0\0"[..]),
        (
            hdr_len + ((t.len() + 3) & !3),
            strs.len(),
            &b"#Strings\0\0\0\0"[..],
        ),
    ] {
        md.extend_from_slice(&(off as u32).to_le_bytes());
        md.extend_from_slice(&(size as u32).to_le_bytes());
        md.extend_from_slice(name);
    }
    assert_eq!(md.len(), hdr_len);
    md.extend_from_slice(&t);
    md.resize(hdr_len + ((t.len() + 3) & !3), 0);
    md.extend_from_slice(&strs);
    md.resize(md.len() + strs_padded - strs.len(), 0);
    let mut s = vec![0u8; 0x100];
    put(&mut s, 0, &72u32.to_le_bytes());
    put(&mut s, 4, &[2, 0, 5, 0]);
    put(&mut s, 8, &0x1100u32.to_le_bytes());
    put(&mut s, 12, &(md.len() as u32).to_le_bytes());
    s.extend_from_slice(&md);
    pe(&s, &[(14, 0x1000, 72)])
}

/// An APK: binary manifest (camera + SMS permissions, debuggable, an exported
/// service), a two-class dex and a native library.
pub fn apk() -> Vec<u8> {
    let manifest = crate::axml::tests::build(&[
        (
            0,
            "manifest",
            &[("package", "com.example.evil"), ("versionName", "1.0")],
        ),
        (
            1,
            "uses-sdk",
            &[("minSdkVersion", "21"), ("targetSdkVersion", "33")],
        ),
        (
            1,
            "uses-permission",
            &[("name", "android.permission.SEND_SMS")],
        ),
        (
            1,
            "uses-permission",
            &[("name", "android.permission.CAMERA")],
        ),
        (1, "application", &[("debuggable", "true")]),
        (
            2,
            "service",
            &[("name", "com.example.evil.Spy"), ("exported", "true")],
        ),
        (2, "activity", &[("name", "com.example.evil.Main")]),
        (3, "intent-filter", &[]),
    ]);
    let dex = crate::dex::tests::build(&["Lcom/example/evil/Spy;", "Lcom/example/evil/Main;"]);
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    for (n, b) in [
        ("AndroidManifest.xml", &manifest[..]),
        ("classes.dex", &dex[..]),
        ("lib/arm64-v8a/libx.so", b"\x7fELF"),
    ] {
        w.start_file(n, o).unwrap();
        w.write_all(b).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// A raw blob with a gzip header, a squashfs superblock magic and a PEM key.
pub fn firmware() -> Vec<u8> {
    let mut f = vec![0x5au8; 0x1000];
    put(&mut f, 0x100, &[0x1f, 0x8b, 0x08, 0, 0, 0, 0, 0, 0, 3]);
    put(&mut f, 0x400, b"hsqs");
    put(&mut f, 0x800, b"-----BEGIN RSA PRIVATE KEY-----\nMIIE");
    f
}

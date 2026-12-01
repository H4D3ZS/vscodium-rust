//! Mach-O specifics: segments/sections, dyld imports/exports, code signature
//! and entitlement keys (read from the embedded signature blob, never verified).

use crate::model::{caps, Function, Import, Report, TargetKind};
use crate::native::{cap_push, section};
use crate::util::slice;
use goblin::mach::{load_command::CommandVariant, Mach, MachO, SingleArch};

fn cpu(t: u32) -> String {
    match t {
        7 => "x86".into(),
        0x0100_0007 => "x86_64".into(),
        12 => "arm".into(),
        0x0100_000c => "arm64".into(),
        n => format!("cpu-{n:#x}"),
    }
}

fn cstr(b: &[u8]) -> String {
    String::from_utf8_lossy(b)
        .trim_end_matches('\0')
        .to_string()
}

pub fn analyze(path: &str, data: &[u8], mach: Mach) -> Result<Report, String> {
    match mach {
        Mach::Binary(m) => Ok(analyze_one(path, data, &m, 0)),
        Mach::Fat(fat) => {
            let arch = fat
                .iter_arches()
                .next()
                .ok_or("empty fat binary")?
                .map_err(|e| e.to_string())?;
            let off = u64::from(arch.offset);
            match fat.get(0).map_err(|e| e.to_string())? {
                SingleArch::MachO(m) => {
                    let mut r = analyze_one(path, data, &m, off);
                    r.set("fat_arches", fat.narches);
                    r.limitations
                        .push("fat binary: only the first architecture slice was analyzed".into());
                    Ok(r)
                }
                SingleArch::Archive(_) => {
                    Err("static archive inside fat binary is not supported".into())
                }
            }
        }
    }
}

fn analyze_one(path: &str, data: &[u8], m: &MachO, base: u64) -> Report {
    let mut r = Report::new(path, TargetKind::MachO, data.len() as u64);
    r.set("format", if m.is_64 { "Mach-O 64" } else { "Mach-O 32" });
    r.set("cpu", cpu(m.header.cputype));
    r.set(
        "filetype",
        goblin::mach::header::filetype_to_str(m.header.filetype),
    );
    r.set("entry_offset", format!("{:#x}", m.entry));
    r.set("libraries", m.libs.join(", "));
    r.set("pie", m.header.flags & 0x0020_0000 != 0);
    macho_sections(&mut r, data, m, base);
    macho_commands(&mut r, data, m, base);
    macho_symbols(&mut r, m);
    r
}

fn macho_sections(r: &mut Report, data: &[u8], m: &MachO, base: u64) {
    for seg in &m.segments {
        let Ok(sections) = seg.sections() else {
            continue;
        };
        for (s, _) in sections {
            if r.sections.len() >= caps::MAX_SECTIONS {
                r.truncated = true;
                return;
            }
            let name = format!("{},{}", cstr(&s.segname), cstr(&s.sectname));
            let flags = format!("{:#x}", seg.initprot);
            r.sections.push(section(
                &name,
                base + u64::from(s.offset),
                s.size,
                s.addr,
                flags,
                data,
            ));
        }
    }
}

fn macho_commands(r: &mut Report, data: &[u8], m: &MachO, base: u64) {
    for lc in &m.load_commands {
        match &lc.command {
            CommandVariant::CodeSignature(cs) => {
                let blob = slice(data, base + u64::from(cs.dataoff), u64::from(cs.datasize));
                r.set(
                    "code_signature",
                    format!("present ({} bytes), not verified", cs.datasize),
                );
                let keys = entitlement_keys(blob);
                if !keys.is_empty() {
                    r.set("entitlements", keys.join(", "));
                }
            }
            CommandVariant::EncryptionInfo64(e) => r.set("encrypted", e.cryptid != 0),
            CommandVariant::EncryptionInfo32(e) => r.set("encrypted", e.cryptid != 0),
            _ => {}
        }
    }
}

/// `<key>` names inside the embedded entitlements plist, capped.
fn entitlement_keys(blob: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(blob);
    let Some(start) = text.find("<?xml") else {
        return Vec::new();
    };
    let body = &text[start..];
    let body = &body[..body.find("</plist>").unwrap_or(body.len())];
    body.split("<key>")
        .skip(1)
        .filter_map(|p| p.split("</key>").next())
        .take(64)
        .map(str::to_string)
        .collect()
}

fn macho_symbols(r: &mut Report, m: &MachO) {
    for i in m.imports().unwrap_or_default() {
        let imp = Import {
            library: i.dylib.to_string(),
            name: i.name.to_string(),
        };
        cap_push(&mut r.imports, imp, caps::MAX_IMPORTS, &mut r.truncated);
    }
    for e in m.exports().unwrap_or_default() {
        let f = Function {
            name: e.name,
            address: e.offset,
            size: e.size as u64,
        };
        cap_push(&mut r.exports, f, caps::MAX_EXPORTS, &mut r.truncated);
    }
    for (name, nl) in m.symbols().flatten() {
        if nl.is_undefined() || nl.is_stab() || name.is_empty() {
            continue;
        }
        cap_push(
            &mut r.functions,
            Function {
                name: name.into(),
                address: nl.n_value,
                size: 0,
            },
            caps::MAX_FUNCTIONS,
            &mut r.truncated,
        );
    }
}

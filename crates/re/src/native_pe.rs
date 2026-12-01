//! PE specifics: headers, sections, import/export tables, Authenticode presence.

use crate::model::{caps, Function, Import, Report, TargetKind};
use crate::native::{cap_push, section};
use goblin::pe::PE;

fn machine(m: u16) -> String {
    match m {
        0x14c => "x86".into(),
        0x8664 => "x86_64".into(),
        0xaa64 => "arm64".into(),
        0x1c4 => "armnt".into(),
        n => format!("machine-{n:#x}"),
    }
}

fn section_flags(c: u32) -> String {
    let mut s = String::new();
    s.push(if c & 0x4000_0000 != 0 { 'R' } else { '-' });
    s.push(if c & 0x8000_0000 != 0 { 'W' } else { '-' });
    s.push(if c & 0x2000_0000 != 0 { 'X' } else { '-' });
    s
}

pub fn analyze(path: &str, data: &[u8], pe: &PE) -> Report {
    let mut r = Report::new(path, TargetKind::Pe, data.len() as u64);
    r.set("format", if pe.is_64 { "PE32+" } else { "PE32" });
    r.set("machine", machine(pe.header.coff_header.machine));
    r.set("dll", pe.is_lib);
    r.set("entry_rva", format!("{:#x}", pe.entry));
    r.set("image_base", format!("{:#x}", pe.image_base));
    r.set("timestamp", pe.header.coff_header.time_date_stamp);
    r.set("libraries", pe.libraries.join(", "));
    if let Some(opt) = pe.header.optional_header {
        let dc = opt.windows_fields.dll_characteristics;
        r.set("subsystem", opt.windows_fields.subsystem);
        r.set("aslr", dc & 0x40 != 0);
        r.set("dep_nx", dc & 0x100 != 0);
        r.set("cfg", dc & 0x4000 != 0);
        if let Some(cert) = opt.data_directories.get_certificate_table() {
            r.set(
                "authenticode",
                format!(
                    "present ({} bytes at file offset {:#x}), not verified",
                    cert.size, cert.virtual_address
                ),
            );
        }
    }
    pe_sections(&mut r, data, pe);
    pe_tables(&mut r, pe);
    r
}

fn pe_sections(r: &mut Report, data: &[u8], pe: &PE) {
    let mut raw_end = 0u64;
    for s in pe.sections.iter().take(caps::MAX_SECTIONS) {
        let name = s.real_name.clone().unwrap_or_else(|| {
            String::from_utf8_lossy(&s.name)
                .trim_end_matches('\0')
                .to_string()
        });
        let (off, size) = (
            u64::from(s.pointer_to_raw_data),
            u64::from(s.size_of_raw_data),
        );
        raw_end = raw_end.max(off + size);
        r.sections.push(section(
            &name,
            off,
            size,
            u64::from(s.virtual_address),
            section_flags(s.characteristics),
            data,
        ));
    }
    let signed = r.overview.contains_key("authenticode");
    let overlay = (data.len() as u64).saturating_sub(raw_end);
    if overlay > 0 && !signed {
        r.set("overlay_bytes", overlay);
        r.set("overlay_offset", format!("{raw_end:#x}"));
    }
}

fn pe_tables(r: &mut Report, pe: &PE) {
    for i in &pe.imports {
        let imp = Import {
            library: i.dll.to_string(),
            name: i.name.to_string(),
        };
        cap_push(&mut r.imports, imp, caps::MAX_IMPORTS, &mut r.truncated);
    }
    for e in &pe.exports {
        let name = e
            .name
            .map(str::to_string)
            .unwrap_or_else(|| format!("ord_{}", e.rva));
        let f = Function {
            name,
            address: e.rva as u64,
            size: e.size as u64,
        };
        cap_push(&mut r.exports, f, caps::MAX_EXPORTS, &mut r.truncated);
    }
    r.functions = r.exports.clone();
}

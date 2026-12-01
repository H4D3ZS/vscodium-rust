//! Native executables (PE / ELF / Mach-O) through `goblin`: headers, sections
//! with entropy, imports/exports, function symbols, strings, indicators.

use crate::analyzer::Analyzer;
use crate::model::{caps, Function, Import, Report, Section, TargetKind};
use crate::native_indicators::indicators;
use crate::util::{carve_strings, entropy, slice};
use goblin::Object;

pub struct Native;

const MACHO_MAGICS: [[u8; 4]; 6] = [
    [0xfe, 0xed, 0xfa, 0xce],
    [0xfe, 0xed, 0xfa, 0xcf],
    [0xce, 0xfa, 0xed, 0xfe],
    [0xcf, 0xfa, 0xed, 0xfe],
    [0xca, 0xfe, 0xba, 0xbe],
    [0xbe, 0xba, 0xfe, 0xca],
];

impl Analyzer for Native {
    fn name(&self) -> &'static str {
        "native"
    }
    fn kind(&self) -> TargetKind {
        TargetKind::Elf
    }
    fn detect(&self, data: &[u8]) -> bool {
        let head = data.get(..4).unwrap_or(&[]);
        data.starts_with(b"MZ") || head == b"\x7fELF" || MACHO_MAGICS.iter().any(|m| m == head)
    }
    fn analyze(&self, path: &str, data: &[u8]) -> Result<Report, String> {
        analyze_native(path, data)
    }
}

pub fn analyze_native(path: &str, data: &[u8]) -> Result<Report, String> {
    let mut r = parse_native(path, data)?;
    indicators(&mut r, data);
    Ok(r)
}

/// Parse headers, tables and strings without running the indicator rules.
pub fn parse_native(path: &str, data: &[u8]) -> Result<Report, String> {
    let obj = Object::parse(data).map_err(|e| format!("not a parsable native binary: {e}"))?;
    let mut r = match obj {
        Object::PE(pe) => crate::native_pe::analyze(path, data, &pe),
        Object::Elf(elf) => analyze_elf(path, data, &elf),
        Object::Mach(m) => crate::native_macho::analyze(path, data, m)?,
        _ => return Err("unsupported object type (archive or unknown)".into()),
    };
    r.truncated |= carve_strings(data, 0, &mut r.strings);
    Ok(r)
}

/// Section entropy over the raw bytes it occupies in the file.
pub fn section(
    name: &str,
    offset: u64,
    size: u64,
    vaddr: u64,
    flags: String,
    data: &[u8],
) -> Section {
    Section {
        name: name.into(),
        offset,
        size,
        vaddr,
        entropy: entropy(slice(data, offset, size)),
        flags,
    }
}

pub fn cap_push<T>(v: &mut Vec<T>, item: T, cap: usize, truncated: &mut bool) {
    if v.len() < cap {
        v.push(item);
    } else {
        *truncated = true;
    }
}

fn elf_machine(m: u16) -> String {
    match m {
        3 => "x86".into(),
        8 => "mips".into(),
        20 => "ppc".into(),
        40 => "arm".into(),
        62 => "x86_64".into(),
        183 => "aarch64".into(),
        243 => "riscv".into(),
        n => format!("machine-{n}"),
    }
}

fn elf_flags(f: u64) -> String {
    let mut s = String::new();
    s.push(if f & 0x2 != 0 { 'A' } else { '-' });
    s.push(if f & 0x1 != 0 { 'W' } else { '-' });
    s.push(if f & 0x4 != 0 { 'X' } else { '-' });
    s
}

fn analyze_elf(path: &str, data: &[u8], elf: &goblin::elf::Elf) -> Report {
    let mut r = Report::new(path, TargetKind::Elf, data.len() as u64);
    r.set("format", if elf.is_64 { "ELF64" } else { "ELF32" });
    r.set("machine", elf_machine(elf.header.e_machine));
    r.set("type", goblin::elf::header::et_to_str(elf.header.e_type));
    r.set("entry", format!("{:#x}", elf.entry));
    r.set("little_endian", elf.little_endian);
    if let Some(i) = elf.interpreter {
        r.set("interpreter", i);
    }
    if let Some(s) = elf.soname {
        r.set("soname", s);
    }
    r.set("libraries", elf.libraries.join(", "));
    elf_hardening(&mut r, elf);
    for sh in elf.section_headers.iter().take(caps::MAX_SECTIONS) {
        let name = elf.shdr_strtab.get_at(sh.sh_name).unwrap_or("?");
        let size = if sh.sh_type == 8 { 0 } else { sh.sh_size }; // NOBITS has no file bytes
        r.sections.push(section(
            name,
            sh.sh_offset,
            size,
            sh.sh_addr,
            elf_flags(sh.sh_flags),
            data,
        ));
    }
    elf_symbols(&mut r, elf);
    r.set("stripped", elf.syms.is_empty());
    r
}

fn elf_hardening(r: &mut Report, elf: &goblin::elf::Elf) {
    use goblin::elf::program_header::{PT_GNU_RELRO, PT_GNU_STACK};
    let stack = elf
        .program_headers
        .iter()
        .find(|p| p.p_type == PT_GNU_STACK);
    r.set("nx_stack", stack.is_some_and(|p| p.p_flags & 1 == 0));
    r.set(
        "relro",
        elf.program_headers.iter().any(|p| p.p_type == PT_GNU_RELRO),
    );
    let now = elf
        .dynamic
        .as_ref()
        .is_some_and(|d| d.info.flags & 0x8 != 0 || d.info.flags_1 & 0x1 != 0);
    r.set("bind_now", now);
    r.set(
        "pie",
        elf.header.e_type == goblin::elf::header::ET_DYN && elf.interpreter.is_some(),
    );
}

fn elf_symbols(r: &mut Report, elf: &goblin::elf::Elf) {
    for sym in elf.dynsyms.iter() {
        let Some(name) = elf.dynstrtab.get_at(sym.st_name).filter(|n| !n.is_empty()) else {
            continue;
        };
        if sym.st_shndx == 0 {
            cap_push(
                &mut r.imports,
                Import {
                    library: String::new(),
                    name: name.into(),
                },
                caps::MAX_IMPORTS,
                &mut r.truncated,
            );
        } else if sym.is_function() {
            let f = Function {
                name: name.into(),
                address: sym.st_value,
                size: sym.st_size,
            };
            cap_push(&mut r.exports, f, caps::MAX_EXPORTS, &mut r.truncated);
        }
    }
    for sym in elf
        .syms
        .iter()
        .filter(|s| s.is_function() && s.st_shndx != 0)
    {
        let Some(name) = elf.strtab.get_at(sym.st_name).filter(|n| !n.is_empty()) else {
            continue;
        };
        let f = Function {
            name: name.into(),
            address: sym.st_value,
            size: sym.st_size,
        };
        cap_push(&mut r.functions, f, caps::MAX_FUNCTIONS, &mut r.truncated);
    }
    if r.functions.is_empty() {
        r.functions = r.exports.clone();
    }
}

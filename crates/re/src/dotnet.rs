//! .NET assemblies: PE analysis plus CLI metadata (types, methods, P/Invokes,
//! assembly references) read with the minimal ECMA-335 reader.

use crate::analyzer::Analyzer;
use crate::dotnet_meta::Metadata;
use crate::model::{
    caps, Confidence, Evidence, Finding, Function, Import, Report, Severity, TargetKind,
};
use crate::native::{cap_push, parse_native};
use crate::native_indicators::indicators;
use crate::util::{slice, u32le};
use goblin::pe::PE;

pub struct DotNet;

fn clr_rva(pe: &PE) -> Option<(u32, u32)> {
    let dd = pe
        .header
        .optional_header?
        .data_directories
        .get_clr_runtime_header()
        .copied()?;
    Some((dd.virtual_address, dd.size))
}

fn rva_to_offset(pe: &PE, rva: u32) -> Option<usize> {
    pe.sections.iter().find_map(|s| {
        let span = s.virtual_size.max(s.size_of_raw_data);
        (rva >= s.virtual_address && rva < s.virtual_address.saturating_add(span))
            .then(|| (rva - s.virtual_address + s.pointer_to_raw_data) as usize)
    })
}

impl Analyzer for DotNet {
    fn name(&self) -> &'static str {
        "dotnet"
    }
    fn kind(&self) -> TargetKind {
        TargetKind::DotNet
    }
    fn detect(&self, data: &[u8]) -> bool {
        data.starts_with(b"MZ")
            && PE::parse(data)
                .ok()
                .is_some_and(|pe| clr_rva(&pe).is_some())
    }
    fn analyze(&self, path: &str, data: &[u8]) -> Result<Report, String> {
        let pe = PE::parse(data).map_err(|e| e.to_string())?;
        let mut r = parse_native(path, data)?;
        r.kind = TargetKind::DotNet;
        let (rva, _) = clr_rva(&pe).ok_or("no CLR header")?;
        let cor = rva_to_offset(&pe, rva).ok_or("CLR header outside sections")?;
        let md_rva = u32le(data, cor + 8).ok_or("truncated CLR header")?;
        let md_off = rva_to_offset(&pe, md_rva).ok_or("metadata outside sections")?;
        let md_size = u32le(data, cor + 12).unwrap_or(0) as u64;
        let md = Metadata::parse(slice(data, md_off as u64, md_size))?;
        r.set("clr_runtime", &md.version);
        r.set("metadata_offset", format!("{md_off:#x}"));
        describe(&mut r, &md, md_off as u64);
        indicators(&mut r, data);
        Ok(r)
    }
}

fn describe(r: &mut Report, md: &Metadata, md_off: u64) {
    r.set(
        "assembly",
        format!(
            "{} ({} types, {} methods)",
            md.name(0x20, 1, 7),
            md.rows(2).saturating_sub(1),
            md.rows(6)
        ),
    );
    for row in 1..=md.rows(0x23) {
        let name = md.name(0x23, row, 6);
        r.push_entry(format!("assembly-ref {name}"));
        cap_push(
            &mut r.imports,
            Import {
                library: "assembly".into(),
                name,
            },
            caps::MAX_IMPORTS,
            &mut r.truncated,
        );
    }
    types_and_methods(r, md);
    pinvokes(r, md);
    managed_findings(r, md, md_off);
}

fn types_and_methods(r: &mut Report, md: &Metadata) {
    let ntypes = md.rows(2);
    let nmeth = md.rows(6);
    for t in 1..=ntypes {
        let (ns, name) = (md.name(2, t, 2), md.name(2, t, 1));
        if name == "<Module>" {
            continue;
        }
        let full = if ns.is_empty() {
            name.clone()
        } else {
            format!("{ns}.{name}")
        };
        r.push_entry(format!("type {full}"));
        let first = md.cell(2, t, 5);
        let end = if t < ntypes {
            md.cell(2, t + 1, 5)
        } else {
            nmeth + 1
        };
        for m in first..end.min(nmeth + 1) {
            let f = Function {
                name: format!("{full}::{}", md.name(6, m, 3)),
                address: u64::from(md.cell(6, m, 0)),
                size: 0,
            };
            cap_push(&mut r.functions, f, caps::MAX_FUNCTIONS, &mut r.truncated);
        }
    }
    r.set(
        "method_rva_note",
        "function address is the method body RVA (0 = abstract/extern)",
    );
}

fn pinvokes(r: &mut Report, md: &Metadata) {
    for row in 1..=md.rows(0x1C) {
        let lib = md.name(0x1A, md.cell(0x1C, row, 3), 0);
        let name = md.name(0x1C, row, 2);
        cap_push(
            &mut r.imports,
            Import {
                library: lib.clone(),
                name: name.clone(),
            },
            caps::MAX_IMPORTS,
            &mut r.truncated,
        );
        r.push_entry(format!("pinvoke {lib}!{name}"));
    }
}

fn managed_findings(r: &mut Report, md: &Metadata, md_off: u64) {
    let dynamic: Vec<String> = (1..=md.rows(0x0A))
        .map(|i| md.name(0x0A, i, 1))
        .filter(|n| {
            [
                "DefineDynamicAssembly",
                "Load",
                "LoadFrom",
                "LoadFile",
                "DefineDynamicModule",
            ]
            .contains(&n.as_str())
        })
        .take(5)
        .collect();
    if !dynamic.is_empty() {
        let f = Finding::new("managed", "Dynamic assembly loading references", Severity::Medium, Confidence::Medium)
            .with_evidence(Evidence::text(&format!("metadata @{md_off:#x} MemberRef"), &dynamic.join(", ")))
            .limited("a MemberRef shows the API is referenced, not that it is called with attacker-controlled data");
        r.add(f);
    }
    let names: Vec<String> = (1..=md.rows(2)).map(|i| md.name(2, i, 1)).collect();
    let odd = names
        .iter()
        .filter(|n| {
            n.chars()
                .any(|c| !c.is_ascii_graphic() || (c as u32) > 0x7e)
        })
        .count();
    if names.len() > 8 && odd * 3 > names.len() {
        let f = Finding::new(
            "managed",
            "Obfuscated type names",
            Severity::Medium,
            Confidence::Medium,
        )
        .with_evidence(Evidence::text(
            "metadata TypeDef",
            &format!(
                "{odd} of {} type names are non-printable or non-ASCII",
                names.len()
            ),
        ))
        .limited("identifier renaming only; other protections are not assessed");
        r.add(f);
    }
}

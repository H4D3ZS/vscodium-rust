//! Pure row builders: one `Report` + a tab + a filter -> display rows (capped).
//! Kept free of gpui so they can be unit tested.

use super::session::Tab;
use re::{Report, Severity};

pub const MAX_ROWS: usize = 400;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Normal,
    Muted,
    Warn,
    Bad,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub text: String,
    pub tone: Tone,
    /// Function name to decompile when the row is clicked.
    pub click: Option<String>,
}

fn row(text: String) -> Row {
    Row {
        text,
        tone: Tone::Normal,
        click: None,
    }
}

fn hit(hay: &str, filter: &str) -> bool {
    filter.is_empty() || hay.to_lowercase().contains(&filter.to_lowercase())
}

pub fn rows(r: &Report, tab: Tab, filter: &str) -> Vec<Row> {
    let mut out: Vec<Row> = match tab {
        Tab::Overview => overview(r),
        Tab::Sections => r
            .sections
            .iter()
            .filter(|s| hit(&s.name, filter))
            .map(|s| {
                let mut x = row(format!(
                    "{:<28} off {:#010x}  size {:>10}  entropy {:.2}  {}",
                    s.name, s.offset, s.size, s.entropy, s.flags
                ));
                if s.entropy > 7.2 {
                    x.tone = Tone::Warn;
                }
                x
            })
            .collect(),
        Tab::Imports => imports(r, filter),
        Tab::Strings => r
            .strings
            .iter()
            .filter(|s| hit(&s.text, filter))
            .map(|s| row(format!("{:#010x}  {}", s.offset, s.text)))
            .collect(),
        Tab::Findings => findings(r, filter),
        Tab::Functions => r
            .functions
            .iter()
            .filter(|f| hit(&f.name, filter))
            .map(|f| Row {
                text: format!("{:#012x}  {}", f.address, f.name),
                tone: Tone::Normal,
                click: Some(f.name.clone()),
            })
            .collect(),
        Tab::Entries => r
            .entries
            .iter()
            .filter(|e| hit(e, filter))
            .map(|e| row(e.clone()))
            .collect(),
    };
    out.truncate(MAX_ROWS);
    out
}

fn overview(r: &Report) -> Vec<Row> {
    let mut v = vec![
        row(format!("{}   [{:?}]  {} bytes", r.path, r.kind, r.size)),
        row(format!("sha256 {}", r.sha256)),
    ];
    v.extend(
        r.overview
            .iter()
            .map(|(k, val)| row(format!("{k}: {}", core_kit::clip(val, 240)))),
    );
    if r.truncated {
        v.push(Row {
            text: "some lists were truncated by output caps".into(),
            tone: Tone::Warn,
            click: None,
        });
    }
    v.extend(r.limitations.iter().map(|l| Row {
        text: format!("limitation: {l}"),
        tone: Tone::Muted,
        click: None,
    }));
    v
}

fn imports(r: &Report, filter: &str) -> Vec<Row> {
    let imps = r
        .imports
        .iter()
        .filter(|i| hit(&format!("{}{}", i.library, i.name), filter))
        .map(|i| {
            row(if i.library.is_empty() {
                i.name.clone()
            } else {
                format!("{}!{}", i.library, i.name)
            })
        });
    let exps = r
        .exports
        .iter()
        .filter(|e| hit(&e.name, filter))
        .map(|e| Row {
            text: format!("export {:#x}  {}", e.address, e.name),
            tone: Tone::Muted,
            click: Some(e.name.clone()),
        });
    imps.chain(exps).collect()
}

fn findings(r: &Report, filter: &str) -> Vec<Row> {
    let mut fs: Vec<_> = r
        .findings
        .iter()
        .filter(|f| hit(&format!("{}{}", f.title, f.category), filter))
        .collect();
    fs.sort_by_key(|f| std::cmp::Reverse(f.severity));
    let mut out = Vec::new();
    for f in fs {
        let tone = match f.severity {
            Severity::High => Tone::Bad,
            Severity::Medium => Tone::Warn,
            _ => Tone::Normal,
        };
        out.push(Row {
            text: re::render::finding_line(f),
            tone,
            click: None,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use re::model::{Function, Import, Section};
    use re::{Finding, Report, TargetKind};

    fn report() -> Report {
        let mut r = Report::new("/x/a.bin", TargetKind::Elf, 10);
        r.sections.push(Section {
            name: ".text".into(),
            entropy: 7.9,
            ..Default::default()
        });
        r.imports.push(Import {
            library: "libc".into(),
            name: "system".into(),
        });
        r.functions.push(Function {
            name: "main".into(),
            address: 0x1000,
            size: 4,
        });
        r.functions.push(Function {
            name: "helper".into(),
            address: 0x2000,
            size: 4,
        });
        r.add(Finding::new(
            "api",
            "Process / command execution",
            Severity::Medium,
            re::Confidence::Medium,
        ));
        r
    }

    #[test]
    fn rows_filter_and_functions_are_clickable() {
        let r = report();
        assert_eq!(rows(&r, Tab::Functions, "hel").len(), 1);
        assert_eq!(
            rows(&r, Tab::Functions, "")[0].click.as_deref(),
            Some("main")
        );
        assert_eq!(rows(&r, Tab::Sections, "")[0].tone, Tone::Warn);
        assert!(rows(&r, Tab::Imports, "SYSTEM")[0]
            .text
            .contains("libc!system"));
        assert_eq!(rows(&r, Tab::Findings, "")[0].tone, Tone::Warn);
        assert!(rows(&r, Tab::Overview, "").len() >= 2);
        assert!(rows(&r, Tab::Strings, "").is_empty());
    }

    #[test]
    fn rows_are_capped() {
        let mut r = report();
        for i in 0..2000 {
            r.entries.push(format!("e{i}"));
        }
        assert_eq!(rows(&r, Tab::Entries, "").len(), MAX_ROWS);
    }
}

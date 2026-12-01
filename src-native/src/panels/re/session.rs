//! One analyzed file: the background report job and the view's selections.

use super::job::{Job, Poller};
use re::Report;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Overview,
    Sections,
    Imports,
    Strings,
    Findings,
    Functions,
    Entries,
}

impl Tab {
    pub const ALL: [Tab; 7] = [
        Tab::Overview,
        Tab::Sections,
        Tab::Imports,
        Tab::Strings,
        Tab::Findings,
        Tab::Functions,
        Tab::Entries,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Sections => "Sections",
            Tab::Imports => "Imports",
            Tab::Strings => "Strings",
            Tab::Findings => "Findings",
            Tab::Functions => "Functions",
            Tab::Entries => "Entries",
        }
    }
}

pub type ReportResult = Result<Arc<Report>, String>;
pub type TextResult = Result<String, String>;

pub struct Decompilation {
    pub function: String,
    pub asm: bool,
    pub job: Job<TextResult>,
}

pub struct ReSession {
    pub path: PathBuf,
    pub report: Job<ReportResult>,
    pub tab: Tab,
    pub selected: Option<String>,
    pub decompilation: Option<Decompilation>,
    pub poller: Poller,
}

impl ReSession {
    pub fn new(path: PathBuf) -> Self {
        let p = path.clone();
        Self {
            path,
            report: Job::spawn(move || re::analyze_cached(&p)),
            tab: Tab::Overview,
            selected: None,
            decompilation: None,
            poller: Poller::default(),
        }
    }

    /// Decompile (or disassemble) `function` with the first available backend.
    pub fn decompile(&mut self, function: &str, asm: bool) {
        let (p, f) = (self.path.clone(), function.to_string());
        let job = Job::spawn(move || {
            let backend = re::decompiler::select(&engine::domain::tools::re_tools::locations())?;
            if asm {
                backend.disassemble(&p, &f)
            } else {
                backend.decompile(&p, &f)
            }
        });
        self.selected = Some(function.to_string());
        self.decompilation = Some(Decompilation {
            function: function.to_string(),
            asm,
            job,
        });
    }
}

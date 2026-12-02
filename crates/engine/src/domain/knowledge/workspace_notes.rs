//! Read-only workspace links with source lines for an explicitly referenced note.

use ignore::WalkBuilder;
use markdown::{mdast::Node, to_mdast, ParseOptions};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

mod rust_modules;
pub(crate) mod source_review;

const MAX_ENTRIES: usize = 12_000;
const MAX_FILES: usize = 2_000;
const MAX_FILE_BYTES: u64 = 256 * 1024;
const MAX_PARSED_BYTES: usize = 8 * 1024 * 1024;
const MAX_RELATIONSHIPS: usize = 12;
const MAX_NOTES: usize = 3;

#[derive(Debug, PartialEq, Eq)]
struct Reference<'a> {
    target: &'a str,
    line: usize,
    wiki: bool,
}

#[derive(Default)]
struct Files {
    paths: BTreeSet<PathBuf>,
    notes_by_name: HashMap<String, Option<PathBuf>>,
    truncated: bool,
}

impl Files {
    fn scan(root: &Path) -> Self {
        let mut files = Self::default();
        let walker = WalkBuilder::new(root)
            .follow_links(false)
            .require_git(false)
            .filter_entry(|entry| {
                entry.depth() == 0
                    || !crate::domain::safe_io::SKIP_DIRS
                        .iter()
                        .any(|name| entry.file_name() == *name)
            })
            .build();
        for (index, entry) in walker.enumerate() {
            if index == MAX_ENTRIES || files.paths.len() == MAX_FILES {
                files.truncated = true;
                break;
            }
            let Ok(entry) = entry else { continue };
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let path = entry
                .path()
                .strip_prefix(root)
                .expect("workspace walk stays under root");
            if !matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("md" | "markdown" | "rs" | "ts" | "tsx" | "js" | "jsx" | "py")
            ) {
                continue;
            }
            if is_note(path) {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    files
                        .notes_by_name
                        .entry(stem.to_owned())
                        .and_modify(|entry| *entry = None)
                        .or_insert_with(|| Some(path.to_owned()));
                }
            }
            files.paths.insert(path.to_owned());
        }
        files
    }

    fn resolve(&self, source: &Path, link: &Reference<'_>) -> Option<PathBuf> {
        let target = link.target.split('#').next()?.trim();
        let target = if link.wiki {
            std::borrow::Cow::Borrowed(target)
        } else {
            urlencoding::decode(target).ok()?
        };
        if target.is_empty() || target.contains([':', '\\']) {
            return None;
        }
        let target_path = Path::new(target.as_ref());
        let parent = source.parent().unwrap_or_else(|| Path::new(""));
        let candidates = if link.wiki && !target.starts_with('.') {
            [Path::new(""), parent]
        } else {
            [parent, Path::new("")]
        };
        for base in candidates {
            let Some(path) = relative_path(base, target_path) else {
                continue;
            };
            if self.paths.contains(&path) {
                return Some(path);
            }
            if path.extension().is_none() {
                let note = path.with_extension("md");
                if self.paths.contains(&note) {
                    return Some(note);
                }
                let note = path.with_extension("markdown");
                if self.paths.contains(&note) {
                    return Some(note);
                }
            }
        }
        if link.wiki && !self.truncated && target_path.components().count() == 1 {
            let name = if is_note(target_path) {
                target_path.file_stem()?.to_str()?
            } else {
                target.as_ref()
            };
            return self.notes_by_name.get(name).cloned().flatten();
        }
        None
    }
}

fn is_note(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|ext| ext.to_str()),
        Some("md" | "markdown")
    )
}

fn relative_path(base: &Path, target: &Path) -> Option<PathBuf> {
    let mut relative = base.to_owned();
    for part in target.components() {
        match part {
            Component::Normal(segment) => relative.push(segment),
            Component::CurDir => {}
            Component::ParentDir if relative.pop() => {}
            _ => return None,
        }
    }
    Some(relative)
}

fn visit_references(source: &str, mut visit: impl FnMut(Reference<'_>) -> bool) {
    let Ok(tree) = to_mdast(source, &ParseOptions::default()) else {
        return;
    };
    let mut nodes = vec![&tree];
    while let Some(node) = nodes.pop() {
        let Some(pos) = node.position() else { continue };
        match node {
            Node::Link(link) => {
                if !visit(Reference {
                    target: &link.url,
                    line: pos.start.line,
                    wiki: false,
                }) {
                    return;
                }
            }
            Node::Text(_) => {
                // Use the source slice so Markdown unescaping cannot turn an
                // escaped opening bracket into a link.
                if let Some(text) = source.get(pos.start.offset..pos.end.offset) {
                    if !wikilinks(text, pos.start.line).all(&mut visit) {
                        return;
                    }
                }
            }
            _ => {
                if let Some(children) = node.children() {
                    nodes.extend(children.iter().rev());
                }
            }
        }
    }
}

fn wikilinks(mut text: &str, mut line: usize) -> impl Iterator<Item = Reference<'_>> {
    std::iter::from_fn(move || {
        while let Some((prefix, following)) = text.split_once("[[") {
            line += prefix.bytes().filter(|b| *b == b'\n').count();
            let (target, rest) = following.split_once("]]")?;
            text = rest;
            if !prefix.ends_with('\\') && !target.contains(['[', '\n']) {
                return Some(Reference {
                    target: target.split('|').next().unwrap_or_default(),
                    line,
                    wiki: true,
                });
            }
            line += target.bytes().filter(|b| *b == b'\n').count();
        }
        None
    })
}

fn read_file(root: &Path, path: &Path) -> Option<String> {
    let full = root.join(path).canonicalize().ok()?;
    if !full.starts_with(root) || !full.is_file() {
        return None;
    }
    let file = std::fs::File::open(full).ok()?;
    if file.metadata().ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let mut source = String::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut source)
        .ok()?;
    (source.len() as u64 <= MAX_FILE_BYTES).then_some(source)
}

/// Evidence for wikilinks in the latest question. With no such link the
/// workspace is never walked.
pub(crate) fn evidence_for_question(root: &Path, question: &str) -> Option<String> {
    let question = &question[..question.floor_char_boundary(16_384)];
    let mut wanted = Vec::new();
    visit_references(question, |link| {
        if link.wiki && !wanted.iter().any(|target| target == link.target) {
            wanted.push(link.target.to_owned());
        }
        wanted.len() < MAX_NOTES
    });
    if wanted.is_empty() {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let files = Files::scan(&root);
    let mut selected = BTreeSet::new();
    let mut evidence = String::new();
    for target in wanted {
        let link = Reference {
            target: &target,
            line: 0,
            wiki: true,
        };
        match files.resolve(Path::new(""), &link) {
            Some(path) => {
                selected.insert(path);
            }
            None => {
                let label = &target[..target.floor_char_boundary(160)];
                let _ = writeln!(evidence, "Unresolved workspace link: [[{label}]]");
            }
        }
    }
    for path in &selected {
        if let Some(source) = read_file(&root, path) {
            let _ = writeln!(evidence, "\n{} — source excerpt:", path.display());
            for (line, text) in source.lines().take(20).enumerate() {
                let _ = writeln!(
                    evidence,
                    "L{}: {}",
                    line + 1,
                    &text[..text.floor_char_boundary(96)]
                );
            }
            if path.extension().is_some_and(|ext| ext == "rs") {
                for (line, target) in
                    rust_modules::resolve_declarations(path, &source, &files.paths)
                {
                    let _ = writeln!(
                        evidence,
                        "- {}:L{line} declares a module resolved to {}",
                        path.display(),
                        target.display(),
                    );
                }
            }
        } else {
            let _ = writeln!(
                evidence,
                "{} — no source excerpt available.",
                path.display()
            );
        }
    }
    if !selected.is_empty() {
        append_link_evidence(&root, &files, &selected, &mut evidence);
    }
    if evidence.len() > 6_000 {
        evidence.truncate(evidence.floor_char_boundary(6_000));
        evidence.push_str("\nSource evidence was clipped.");
    }
    Some(evidence)
}

fn append_link_evidence(
    root: &Path,
    files: &Files,
    selected: &BTreeSet<PathBuf>,
    out: &mut String,
) {
    let mut bytes = 0;
    let mut edges = BTreeSet::new();
    let mut truncated = files.truncated;
    for source in files.paths.iter().filter(|path| is_note(path)) {
        let Some(text) = read_file(root, source) else {
            continue;
        };
        bytes += text.len();
        if bytes > MAX_PARSED_BYTES {
            truncated = true;
            break;
        }
        visit_references(&text, |link| {
            if let Some(target) = files.resolve(source, &link) {
                if selected.contains(source) || selected.contains(&target) {
                    edges.insert((source, link.line, target));
                }
            }
            edges.len() < MAX_RELATIONSHIPS
        });
        if edges.len() >= MAX_RELATIONSHIPS {
            truncated = true;
            break;
        }
    }
    if !edges.is_empty() {
        out.push_str("\nWorkspace links found in source:\n");
        for (source, line, target) in edges.into_iter().take(MAX_RELATIONSHIPS) {
            let _ = writeln!(
                out,
                "- {}:L{line} links to {}",
                source.display(),
                target.display()
            );
        }
    }
    if truncated {
        out.push_str("\nWorkspace link results are partial.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, path: &str, source: &str) {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, source).unwrap();
    }

    #[test]
    fn reports_wikilinks_and_markdown_backlinks_with_line_numbers() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(
            root,
            "docs/Design note.md",
            "# Design\nUses [[src/lib.rs|implementation]].\n",
        );
        write(
            root,
            "README.md",
            "\n[Design](docs/Design%20note.md#design)\n",
        );
        write(root, "src/lib.rs", "pub fn example() {}");
        let evidence =
            evidence_for_question(root, "Explain [[Design note#Design|the design]]").unwrap();
        assert!(evidence.contains("L1: # Design"), "{evidence}");
        assert!(
            evidence.contains("README.md:L2 links to docs"),
            "{evidence}"
        );
        assert!(
            evidence.contains("Design note.md:L2 links to src"),
            "{evidence}"
        );
    }

    #[test]
    fn does_not_invent_edges_from_ambiguous_names_or_code_examples() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "a/Index.md", "First");
        write(root, "b/Index.md", "Second");
        assert!(evidence_for_question(root, "What does \x60[[Index]]\x60 mean?").is_none());
        let evidence = evidence_for_question(root, "[[Index]] [[../Outside.md]]").unwrap();
        assert!(evidence.contains("Unresolved workspace link: [[Index]]"));
        assert!(evidence.contains("Unresolved workspace link: [[../Outside.md]]"));
        assert!(!evidence.contains("source excerpt"));
    }

    #[test]
    fn resolves_external_rust_modules_from_ast_nodes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(
            root,
            "src/lib.rs",
            "// mod example;\npub mod models;\n#[path = \"custom.rs\"]\nmod alternate;",
        );
        write(root, "src/models/mod.rs", "pub struct Book;");
        write(root, "src/example.rs", "");
        write(root, "src/alternate.rs", "");
        let evidence = evidence_for_question(root, "Explain [[src/lib.rs]]").unwrap();
        assert!(
            evidence.contains("lib.rs:L2 declares a module resolved to src"),
            "{evidence}"
        );
        assert!(evidence.contains("mod.rs"), "{evidence}");
        assert!(!evidence.contains("resolved to src/example.rs"));
        assert!(!evidence.contains("resolved to src/alternate.rs"));
    }

    #[cfg(unix)]
    #[test]
    fn does_not_load_notes_through_symlinks_outside_the_workspace() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        write(other.path(), "Other.md", "EXTERNAL_NOTE_CONTENT");
        std::os::unix::fs::symlink(other.path(), root.path().join("outside")).unwrap();
        let evidence = evidence_for_question(root.path(), "[[outside/Other.md]]").unwrap();
        assert!(evidence.contains("Unresolved workspace link"));
        assert!(!evidence.contains("EXTERNAL_NOTE_CONTENT"));
    }
}

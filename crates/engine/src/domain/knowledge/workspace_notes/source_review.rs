use anyhow::{anyhow, bail, Context, Result};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const MAX_SOURCES: usize = 3;
const MAX_LINES: usize = 120;
const EXCERPT_BYTES: usize = 4_000;

pub(crate) fn collect(root: &Path, question: &str) -> Result<String> {
    let mut targets = Vec::<String>::new();
    super::visit_references(question, |link| {
        if link.wiki {
            let target = link.target.trim();
            if !targets.iter().any(|existing| existing == target) {
                targets.push(target.to_owned());
            }
        }
        targets.len() <= MAX_SOURCES
    });
    if targets.is_empty() || targets.len() > MAX_SOURCES {
        bail!("Select one to three source files using [[src/file.rs]] or [[src/file.rs#L20-L80]].");
    }
    let root = root
        .canonicalize()
        .context("Could not resolve the review workspace")?;
    let mut evidence = String::new();
    for target in targets {
        let (name, range) = target.split_once('#').unwrap_or((target.as_str(), ""));
        let path = exact_source_path(&root, name)?;
        let text = super::read_file(&root, &path)
            .ok_or_else(|| anyhow!("Could not read the bounded UTF-8 source file {name}."))?;
        let (first, last) = line_range(range)?;
        let mut excerpt = String::new();
        let mut end = None;
        for (offset, line) in text
            .lines()
            .enumerate()
            .skip(first - 1)
            .take(last - first + 1)
        {
            let line = core_kit::redact::redact_text(line);
            let number = offset + 1;
            let labeled_line = format!("{name}#L{number}: {line}\n");
            if excerpt.len().saturating_add(labeled_line.len()) > EXCERPT_BYTES {
                break;
            }
            excerpt.push_str(&labeled_line);
            end = Some(number);
        }
        let end =
            end.ok_or_else(|| anyhow!("No source lines fit the selected excerpt for {name}."))?;
        let _ = writeln!(evidence, "\n{name} (lines {first}–{end} only)\n{excerpt}");
    }
    Ok(evidence)
}

fn exact_source_path(root: &Path, name: &str) -> Result<PathBuf> {
    use crate::domain::exfil::secret_paths::is_secret_path;

    let path = super::relative_path(Path::new(""), Path::new(name))
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| anyhow!("Use a workspace-relative source path: {name}"))?;
    let resolved = root
        .join(&path)
        .canonicalize()
        .with_context(|| format!("Could not resolve source file {name}"))?;
    let relative = resolved
        .strip_prefix(root)
        .map_err(|_| anyhow!("Source file is outside the workspace."))?;
    for path in [&path, relative] {
        if is_secret_path(path)
            || path
                .components()
                .any(|part| part.as_os_str().to_string_lossy().starts_with('.'))
        {
            bail!("Source Review excludes hidden and credential paths.");
        }
        if !matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some(
                "rs" | "py"
                    | "ts"
                    | "tsx"
                    | "js"
                    | "jsx"
                    | "go"
                    | "java"
                    | "kt"
                    | "c"
                    | "h"
                    | "cc"
                    | "cpp"
                    | "cs"
                    | "rb"
                    | "php"
                    | "swift"
                    | "md"
                    | "sql"
            )
        ) {
            bail!("Source Review requires an exact source filename with a supported extension.");
        }
    }
    Ok(resolved)
}

fn line_range(value: &str) -> Result<(usize, usize)> {
    if value.is_empty() {
        return Ok((1, MAX_LINES));
    }
    let parse = |line: &str| {
        line.strip_prefix('L')?
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
    };
    let (start, end) = value.split_once('-').unwrap_or((value, value));
    match (parse(start), parse(end)) {
        (Some(first), Some(last)) if last >= first => {
            Ok((first, last.min(first.saturating_add(MAX_LINES - 1))))
        }
        _ => bail!("Use a line number or inclusive range like #L20 or #L20-L80."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_explicit_range_and_redacts_credentials() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("app.py"),
            "# outside scope\nx = 2\n# api_key=review-fixture-secret\n",
        )
        .unwrap();
        let evidence = collect(dir.path(), "Review [[app.py#L2]]").unwrap();
        assert!(evidence.contains("app.py#L2: x = 2"));
        assert!(!evidence.contains("outside scope"));
        let redacted = collect(dir.path(), "Review [[app.py#L3]]").unwrap();
        assert!(!redacted.contains("review-fixture-secret"));
        assert!(collect(dir.path(), "Review app.py").is_err());
        assert!(collect(dir.path(), "Review [[app.py#L0]]").is_err());
        std::fs::write(dir.path().join(".private.py"), "hidden").unwrap();
        assert!(collect(dir.path(), "[[.private.py]]").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn denies_symlinks_into_another_workspace() {
        let workspace = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let file = outside.path().join("external.py");
        std::fs::write(&file, "secret").unwrap();
        std::os::unix::fs::symlink(file, workspace.path().join("external.py")).unwrap();
        assert!(collect(workspace.path(), "[[external.py]]").is_err());
    }
}

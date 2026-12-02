use super::{GitCommitNode, GitFileChange};

pub fn parse_porcelain_status(stdout: &str) -> Vec<GitFileChange> {
    let mut items = Vec::new();
    for line in stdout.lines() {
        if line.len() >= 3 {
            let code = &line[..2];
            let file_path = line[3..].trim().to_string();
            let is_staged = !code.starts_with(' ') && !code.starts_with('?');
            items.push(GitFileChange {
                path: file_path,
                status: code.trim().to_string(),
                is_staged,
            });
        }
    }
    items
}

pub fn parse_git_log_lines(stdout: &str) -> Vec<GitCommitNode> {
    let mut nodes = Vec::new();
    for line in stdout.lines() {
        if line.contains('|') {
            let parts: Vec<&str> = line.split('|').collect();
            if parts.len() >= 4 {
                let graph_and_hash = parts[0].trim();
                let (graph_part, hash_part) = if let Some(last_space) = graph_and_hash.rfind(' ') {
                    (
                        &graph_and_hash[..last_space],
                        &graph_and_hash[last_space + 1..],
                    )
                } else {
                    ("*", graph_and_hash)
                };

                let author = parts[1].trim().to_string();
                let time = parts[2].trim().to_string();
                let message = parts[3].trim().to_string();
                let decoration = if parts.len() >= 5 && !parts[4].trim().is_empty() {
                    Some(
                        parts[4]
                            .trim()
                            .trim_start_matches('(')
                            .trim_end_matches(')')
                            .to_string(),
                    )
                } else {
                    None
                };

                nodes.push(GitCommitNode {
                    graph: graph_part.to_string(),
                    hash: hash_part.to_string(),
                    author,
                    time,
                    message,
                    decoration,
                });
            }
        }
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn parsers_read_status_and_history_from_a_real_repository() {
        let repo = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let output = Command::new("git")
                .current_dir(repo.path())
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", repo.path().join("no-global-config"))
                .args(args)
                .output()
                .unwrap();
            assert!(output.status.success(), "{:?}", output.stderr);
            String::from_utf8(output.stdout).unwrap()
        };
        git(&["init", "-q", "--template="]);
        std::fs::write(repo.path().join("main.rs"), "fn main() {}\n").unwrap();
        git(&["add", "main.rs"]);
        let status = parse_porcelain_status(&git(&["status", "--porcelain"]));
        assert_eq!(status.len(), 1);
        assert_eq!((&*status[0].path, &*status[0].status), ("main.rs", "A"));
        assert!(status[0].is_staged);

        git(&[
            "-c",
            "user.name=Release Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit",
            "-qm",
            "Start workbench",
        ]);
        let commits = parse_git_log_lines(&git(&[
            "log",
            "--graph",
            "--pretty=format:%h|%an|%ar|%s|%d",
        ]));
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].author, "Release Test");
        assert_eq!(commits[0].message, "Start workbench");
    }
}

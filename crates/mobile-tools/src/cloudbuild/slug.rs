//! Parse an `owner/repo` slug from a git remote URL.
//!
//! Cloud builds target a GitHub repo; we derive it from the workspace's `origin`
//! remote. Handles the HTTPS and SSH (scp-like) forms, with or without `.git`.

/// A GitHub repository identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoSlug {
    pub owner: String,
    pub repo: String,
}

impl RepoSlug {
    pub fn as_path(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }
}

/// Parse a GitHub remote URL into an `owner/repo` slug. Returns `None` for
/// non-GitHub or unrecognized URLs.
///
/// Accepts:
/// - `https://github.com/owner/repo(.git)`
/// - `git@github.com:owner/repo(.git)`
/// - `ssh://git@github.com/owner/repo(.git)`
pub fn parse_remote_url(url: &str) -> Option<RepoSlug> {
    let url = url.trim();
    // Strip scheme / user prefixes down to "github.com<sep>owner/repo".
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .or_else(|| url.strip_prefix("ssh://"))
        .unwrap_or(url);
    // Drop any "git@" userinfo.
    let rest = rest.split('@').next_back().unwrap_or(rest);

    // The host is separated from the path by '/' (https/ssh) or ':' (scp form).
    let after_host = rest
        .strip_prefix("github.com/")
        .or_else(|| rest.strip_prefix("github.com:"))?;

    let path = after_host.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);

    let mut parts = path.splitn(2, '/');
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim();
    if owner.is_empty() || repo.is_empty() || repo.contains('/') {
        return None;
    }
    Some(RepoSlug {
        owner: owner.to_string(),
        repo: repo.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slug(o: &str, r: &str) -> Option<RepoSlug> {
        Some(RepoSlug {
            owner: o.to_string(),
            repo: r.to_string(),
        })
    }

    #[test]
    fn parses_https_with_and_without_git_suffix() {
        assert_eq!(
            parse_remote_url("https://github.com/H4D3ZS/vscodium-rust.git"),
            slug("H4D3ZS", "vscodium-rust")
        );
        assert_eq!(
            parse_remote_url("https://github.com/H4D3ZS/vscodium-rust"),
            slug("H4D3ZS", "vscodium-rust")
        );
    }

    #[test]
    fn parses_ssh_scp_and_url_forms() {
        assert_eq!(
            parse_remote_url("git@github.com:owner/repo.git"),
            slug("owner", "repo")
        );
        assert_eq!(
            parse_remote_url("ssh://git@github.com/owner/repo.git"),
            slug("owner", "repo")
        );
    }

    #[test]
    fn rejects_non_github_and_garbage() {
        assert!(parse_remote_url("https://gitlab.com/owner/repo.git").is_none());
        assert!(parse_remote_url("https://github.com/only-owner").is_none());
        assert!(parse_remote_url("not a url").is_none());
    }
}

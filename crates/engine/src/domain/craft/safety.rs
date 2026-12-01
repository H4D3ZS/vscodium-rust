//! Safety rails. craft-anything's clean-room mode only means "don't read the original's code";
//! it is not an OS sandbox. So: targets are public http(s) pages, builds are confined to one
//! output folder inside the workspace, and the agent is rooted there and asks through the
//! ordinary ACP permission prompts.

use super::types::Target;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};

/// Shown in the panel before a study starts and returned by `craft_study`.
pub const NOTICE: &str =
    "You are responsible for having the right to study and rebuild this target. \
Clean-room avoids copying code, but designs, branding, text and images can still be protected.";

/// Folder name under the workspace that holds every build.
pub const OUT_ROOT: &str = "craft-out";

/// Accepts public `http(s)` URLs only (no credentials, no loopback or private addresses).
pub fn validate_target(url: &str) -> Result<Target, String> {
    let url = url.trim();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or("only http:// and https:// pages can be studied")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err("the address needs a host and no embedded credentials".into());
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.rsplit_once(':').map_or(authority, |(h, _)| h),
    };
    if is_private_host(host) {
        return Err(format!(
            "{host} is a local or private address; only public sites can be studied"
        ));
    }
    Ok(Target::Website(url.to_string()))
}

fn is_private_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => private_v4(ip),
        Ok(IpAddr::V6(ip)) => private_v6(ip),
        Err(_) => !host.contains('.'),
    }
}

fn private_v4(ip: Ipv4Addr) -> bool {
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
}

fn private_v6(ip: Ipv6Addr) -> bool {
    let first = ip.segments()[0];
    ip.is_loopback()
        || ip.is_unspecified()
        || (first & 0xfe00) == 0xfc00
        || (first & 0xffc0) == 0xfe80
}

/// `<workspace>/craft-out/<slug>`, where the slug is made of the target's host and path.
pub fn output_dir(workspace: &Path, target: &Target) -> Result<PathBuf, String> {
    let slug: String = target
        .label()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(48)
        .collect();
    if slug.is_empty() {
        return Err("the target gives no usable folder name".into());
    }
    let dir = workspace.join(OUT_ROOT).join(slug);
    ensure_inside(workspace, &dir)?;
    Ok(dir)
}

/// Fails unless `path` is lexically inside `root` (no `..`, no other root).
pub fn ensure_inside(root: &Path, path: &Path) -> Result<(), String> {
    let rel = path
        .strip_prefix(root)
        .map_err(|_| format!("{} is outside the workspace", path.display()))?;
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return Err(format!(
            "{} is not a plain path inside the workspace",
            path.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_http_targets() {
        assert!(validate_target("https://example.com/a").is_ok());
        for bad in [
            "file:///etc/passwd",
            "ftp://x.com",
            "http://localhost:3000",
            "http://127.0.0.1/",
            "http://10.0.0.5/",
            "http://192.168.1.1",
            "http://[::1]/",
            "https://user:pw@example.com",
            "http://intranet/",
            "http://[fd00::1]/",
        ] {
            assert!(validate_target(bad).is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn output_stays_inside_workspace() {
        let ws = Path::new("/w");
        let t = Target::Website("https://Example.com/../x".into());
        let dir = output_dir(ws, &t).unwrap();
        assert!(dir.starts_with("/w/craft-out/"));
        assert!(ensure_inside(ws, Path::new("/w/../etc")).is_err());
        assert!(ensure_inside(ws, Path::new("/other/x")).is_err());
    }
}

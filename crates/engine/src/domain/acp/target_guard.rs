//! Best-effort engagement check for terminal commands an ACP agent asks us
//! to run. If the workspace has an engagement file, any URL or IP address in
//! the command line must be in scope. Bare host names are not detected (a
//! file name and a host name look alike), so this is a net, not a guarantee.

use crate::domain::security::scope::engagement;
use std::net::IpAddr;
use std::path::Path;

fn is_loopback(text: &str) -> bool {
    text == "localhost" || text.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn ip_or_cidr(piece: &str) -> bool {
    let (addr, prefix) = piece.split_once('/').unwrap_or((piece, "0"));
    addr.parse::<IpAddr>().is_ok() && prefix.parse::<u8>().is_ok()
}

/// URLs, IP addresses and CIDR ranges named by a command line.
pub fn targets_in(command: &str, args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for word in std::iter::once(command).chain(args.iter().map(String::as_str)) {
        for piece in word.split(['=', ',', ' ', '"', '\'']) {
            let host = piece
                .split("://")
                .nth(1)
                .and_then(|r| r.split(['/', ':', '?']).next());
            let is_target = piece.contains("://") || ip_or_cidr(piece);
            if is_target && !host.is_some_and(is_loopback) && !is_loopback(piece) {
                out.push(piece.to_string());
            }
        }
    }
    out
}

/// `Ok` when there is no engagement file or every target is in scope.
pub fn check(workspace: &Path, command: &str, args: &[String]) -> Result<(), String> {
    let targets = targets_in(command, args);
    if targets.is_empty() || !engagement::file_path(workspace).exists() {
        return Ok(());
    }
    let loaded = engagement::load(workspace).map_err(|e| format!("terminal blocked: {e}"))?;
    for target in targets {
        loaded
            .scope
            .check(&target)
            .map_err(|e| format!("terminal blocked by the engagement scope: {e}"))?;
    }
    Ok(())
}

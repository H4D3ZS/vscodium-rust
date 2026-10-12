//! Remote-SSH connection fields: target string, readiness, port parsing.
//!
//! Moved out of `panels/remote.rs`, which keeps the transport calls and the
//! rendering. See the parent module for why.

#[derive(Clone, Default)]
pub struct RemoteState {
    pub host: String,
    pub user: String,
    pub port: String,
    pub remote_path: String,
    /// Last line of feedback from a probe/mount/sync.
    pub status: String,
    pub busy: bool,
    /// Set once a mirror exists.
    pub mounted: Option<MountedRemote>,
    /// Command to run on the remote host, and its last output.
    pub command: String,
    pub output: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountedRemote {
    pub label: String,
    pub local_mirror: String,
    pub remote_path: String,
}

impl RemoteState {
    /// `user@host:port` — what the status line and the mounted badge show.
    pub fn target(&self) -> String {
        let port = self.port.trim();
        if port.is_empty() || port == "22" {
            format!("{}@{}", self.user.trim(), self.host.trim())
        } else {
            format!("{}@{}:{}", self.user.trim(), self.host.trim(), port)
        }
    }

    /// Host and user are the minimum; the path defaults to the remote home.
    pub fn is_ready(&self) -> bool {
        !self.host.trim().is_empty() && !self.user.trim().is_empty()
    }

    pub fn parsed_port(&self) -> Option<u16> {
        let p = self.port.trim();
        if p.is_empty() {
            return None;
        }
        p.parse().ok()
    }

    pub fn path_or_home(&self) -> String {
        let p = self.remote_path.trim();
        if p.is_empty() { "~".to_string() } else { p.to_string() }
    }
}

/// Run engine work off the UI thread; results land back in the shared slot.

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(host: &str, user: &str, port: &str, path: &str) -> RemoteState {
        RemoteState {
            host: host.into(),
            user: user.into(),
            port: port.into(),
            remote_path: path.into(),
            ..Default::default()
        }
    }

    #[test]
    fn target_hides_the_default_port() {
        assert_eq!(fields("h", "u", "", "").target(), "u@h");
        assert_eq!(fields("h", "u", "22", "").target(), "u@h");
        assert_eq!(fields("h", "u", "2222", "").target(), "u@h:2222");
        // Stray whitespace must not reach the ssh argv.
        assert_eq!(fields(" h ", " u ", " 2222 ", "").target(), "u@h:2222");
    }

    #[test]
    fn readiness_needs_a_host_and_a_user_but_not_a_path() {
        assert!(!fields("", "u", "", "").is_ready());
        assert!(!fields("h", "  ", "", "").is_ready());
        assert!(fields("h", "u", "", "").is_ready());
        // No path means the remote home, which the engine expands.
        assert_eq!(fields("h", "u", "", "").path_or_home(), "~");
        assert_eq!(fields("h", "u", "", " /srv/app ").path_or_home(), "/srv/app");
    }

    #[test]
    fn a_bad_port_is_dropped_rather_than_guessed() {
        assert_eq!(fields("h", "u", "2222", "").parsed_port(), Some(2222));
        assert_eq!(fields("h", "u", "", "").parsed_port(), None);
        // Garbage falls back to the engine default instead of panicking.
        assert_eq!(fields("h", "u", "abc", "").parsed_port(), None);
        assert_eq!(fields("h", "u", "99999", "").parsed_port(), None);
    }
}

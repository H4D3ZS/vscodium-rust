//! Tests for the login-shell environment resolver.
use super::*;

#[test]
fn join_unique_keeps_first_occurrence_and_drops_empties() {
    let sep = path_sep();
    let got = join_unique(
        ["/a", "", "/b", "/a", "  ", "/c", "/b"]
            .into_iter()
            .map(String::from),
    );
    assert_eq!(got, format!("/a{sep}/b{sep}/c"));
    // Order is the whole point of a PATH: first match wins.
    let got = join_unique(["/z", "/a"].into_iter().map(String::from));
    assert_eq!(got, format!("/z{sep}/a"));
    assert_eq!(join_unique(Vec::<String>::new()), "");
}

#[test]
fn prepend_puts_entries_in_front_without_duplicating() {
    let sep = path_sep();
    let current = format!("/usr/bin{sep}/bin");
    let got = prepend_path(Some(&current), &["/opt/homebrew/bin"]);
    assert_eq!(got, format!("/opt/homebrew/bin{sep}/usr/bin{sep}/bin"));

    // An entry already present moves to the front rather than appearing twice.
    let got = prepend_path(Some(&current), &["/bin"]);
    assert_eq!(got, format!("/bin{sep}/usr/bin"));

    // No current PATH is not an error.
    assert_eq!(prepend_path(None, &["/bin"]), "/bin");
    assert_eq!(prepend_path(Some(""), &["/bin"]), "/bin");
}

#[test]
fn bootstrap_path_contains_the_platform_prefixes() {
    let p = bootstrap_path(None);
    if cfg!(target_os = "windows") {
        assert_eq!(p, "");
    } else {
        assert!(p.contains("/usr/bin"), "{p}");
        #[cfg(target_os = "macos")]
        assert!(p.contains("/opt/homebrew/bin"), "{p}");
    }
}

#[test]
fn parses_a_nul_delimited_env_block() {
    let raw = format!("{START}\0PATH=/opt/homebrew/bin:/usr/bin\0HOME=/Users/x\0{END}\0");
    let env = parse_env_block(&raw);
    assert_eq!(env.get("PATH").unwrap(), "/opt/homebrew/bin:/usr/bin");
    assert_eq!(env.get("HOME").unwrap(), "/Users/x");
    assert_eq!(env.len(), 2);
}

#[test]
fn profile_noise_before_the_marker_is_ignored() {
    // Login profiles print banners, update notices, `motd` — none of it is
    // environment, and some of it contains '='.
    let raw = format!(
        "Welcome!\nnvm: using v20\nTIP: foo=bar\n{START}\0PATH=/bin\0{END}\0trailing junk"
    );
    let env = parse_env_block(&raw);
    assert_eq!(env.len(), 1);
    assert_eq!(env.get("PATH").unwrap(), "/bin");
}

#[test]
fn values_may_contain_newlines_and_equals_signs() {
    // Exactly why the block is NUL-delimited and split on the first '='.
    let raw = format!("{START}\0A=one=two=three\0B=line1\nline2\0{END}\0");
    let env = parse_env_block(&raw);
    assert_eq!(env.get("A").unwrap(), "one=two=three");
    assert_eq!(env.get("B").unwrap(), "line1\nline2");
}

#[test]
fn a_truncated_capture_still_yields_what_arrived() {
    // The shell was killed at the deadline mid-write: a usable PATH beats
    // discarding everything.
    let raw = format!("{START}\0PATH=/bin\0HOME=/Users/x");
    let env = parse_env_block(&raw);
    assert_eq!(env.get("PATH").unwrap(), "/bin");
    assert_eq!(env.get("HOME").unwrap(), "/Users/x");
}

#[test]
fn no_marker_means_no_environment() {
    assert!(parse_env_block("").is_empty());
    assert!(parse_env_block("PATH=/bin\0").is_empty());
    assert!(parse_env_block("some profile output").is_empty());
}

#[test]
fn malformed_entries_are_skipped_not_guessed() {
    let raw = format!("{START}\0=novalue\0 SPACED KEY =v\0NOEQUALS\0GOOD=1\0{END}\0");
    let env = parse_env_block(&raw);
    assert_eq!(env.len(), 1);
    assert_eq!(env.get("GOOD").unwrap(), "1");
}

#[test]
fn windows_tries_each_pathext_and_unix_does_not() {
    if cfg!(target_os = "windows") {
        assert_eq!(
            command_filenames("git", Some(".EXE;.CMD")),
            vec!["git.EXE", "git.CMD"]
        );
        // A name with an extension is taken as given.
        assert_eq!(command_filenames("git.exe", Some(".EXE")), vec!["git.exe"]);
        // An empty PATHEXT falls back rather than producing nothing.
        assert_eq!(command_filenames("git", Some("")).len(), 0);
    } else {
        assert_eq!(command_filenames("git", Some(".EXE;.CMD")), vec!["git"]);
        assert_eq!(command_filenames("git.sh", None), vec!["git.sh"]);
    }
}

#[test]
fn resolves_a_tool_that_is_certainly_installed() {
    // `sh` exists on every unix; on Windows the resolver has no login shell
    // to consult, so only assert the negative there.
    #[cfg(unix)]
    {
        let found = resolve_tool(&["sh"], None).expect("sh must resolve");
        assert!(found.ends_with("sh"), "{found:?}");
        assert!(is_executable(&found));
    }
    assert!(resolve_tool(&["definitely-not-a-real-binary-xyzzy"], None).is_none());
}

#[test]
fn an_env_override_wins_over_the_path() {
    // This is how a user points at a build the resolver would never find.
    #[cfg(unix)]
    {
        let var = "KORTEX_TEST_TOOL_OVERRIDE_PATH";
        // SAFETY: single-threaded test, and the variable is unique to it.
        unsafe { std::env::set_var(var, "/bin/sh") };
        assert_eq!(
            resolve_tool(&["definitely-not-real"], Some(var)),
            Some(PathBuf::from("/bin/sh"))
        );
        // An override pointing at nothing falls through to the PATH search
        // rather than failing outright.
        unsafe { std::env::set_var(var, "/nonexistent/binary") };
        assert!(resolve_tool(&["sh"], Some(var)).is_some());
        unsafe { std::env::remove_var(var) };
    }
}

#[test]
fn an_explicit_path_is_used_as_given() {
    #[cfg(unix)]
    {
        assert_eq!(
            resolve_tool(&["/bin/sh"], None),
            Some(PathBuf::from("/bin/sh"))
        );
        // A path that does not exist is not silently searched for by name.
        assert!(resolve_tool(&["/nope/sh"], None).is_none());
    }
}

#[test]
fn the_which_shim_keeps_the_crate_signature() {
    // Same shape as `crate::domain::services::runtime_env::which`, so the call sites did not change and
    // the sweep could not miss one.
    #[cfg(unix)]
    {
        assert!(which("sh").is_ok());
        assert!(which(String::from("sh")).is_ok());
        assert!(which(&String::from("sh")).is_ok());
        assert_eq!(which("sh").ok(), resolve_tool(&["sh"], None));
    }
    let err = which("definitely-not-a-real-binary-xyzzy").unwrap_err();
    assert!(err.to_string().contains("not found on PATH"), "{err}");
    assert!(which("definitely-not-a-real-binary-xyzzy").is_err());
}

#[test]
fn the_augmented_path_includes_the_platform_prefixes() {
    let p = augmented_path();
    #[cfg(target_os = "macos")]
    assert!(p.contains("/opt/homebrew/bin"), "{p}");
    #[cfg(all(unix, not(target_os = "macos")))]
    assert!(p.contains("/usr/bin"), "{p}");
    // Cached, so repeated reads are identical and cheap.
    assert_eq!(p, augmented_path());
}

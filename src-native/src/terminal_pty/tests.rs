#[cfg(unix)]
#[test]
fn shell_bytes_reach_the_grid_with_pty_size_and_wide_cells() {
    let temp = tempfile::tempdir().unwrap();
    let shell = super::NativePtySession::spawn_harness(
        temp.path(),
        std::path::Path::new("/bin/sh"),
        &[
            "-c",
            r#"stty -echo; read -r line; stty size; printf '\033[42m%s\033[0m 月🙂\n' "$line""#,
        ],
        "test shell",
    )
    .unwrap();
    shell.resize(9, 60);
    shell.send_line("pty-marker").unwrap();
    let started = std::time::Instant::now();
    loop {
        let state = shell.grid.lock().unwrap();
        let lines = state.screen_text();
        if let Some(row) = lines.iter().position(|line| line == "pty-marker 月🙂") {
            assert!(lines.iter().any(|line| line == "9 60"), "{lines:?}");
            let first = state.cell(row, 0).unwrap();
            assert_eq!(first.bg, engine::domain::terminal::vt::Color::Indexed(2));
            assert!(state.cell(row, 11).unwrap().is_wide());
            assert!(state.cell(row, 12).unwrap().is_wide_continuation());
            assert!(state.cell(row, 13).unwrap().is_wide());
            break;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{lines:?}"
        );
        drop(state);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn bash_flood_keeps_searchable_history_and_accepts_more_input() {
    use engine::domain::terminal::vt::{search::SearchPattern, MAX_SCROLLBACK};
    use std::time::{Duration, Instant};

    let root = tempfile::tempdir().unwrap();
    let shell = super::NativePtySession::spawn_harness(
        root.path(),
        std::path::Path::new("/bin/bash"),
        &[
            "--noprofile",
            "--norc",
            "-c",
            r#"stty -echo
for ((i = 1; i <= 10080; i++)); do printf 'row-%05d\n' "$i"; done
printf 'ready\n'
read -r line
printf 'received: %s\n' "$line""#,
        ],
        "test bash",
    )
    .unwrap();

    let deadline = Instant::now() + Duration::from_secs(10);
    while !shell.poll_tail(2).iter().any(|line| line == "ready") {
        assert!(
            Instant::now() < deadline,
            "PTY did not drain the Bash output"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    {
        let grid = shell.grid.lock().unwrap();
        assert_eq!(grid.scrollback_len(), MAX_SCROLLBACK);
        assert!(SearchPattern::new("row-00001")
            .find_next(&grid, None)
            .is_none());
        let found = SearchPattern::new("row-00500")
            .find_next(&grid, None)
            .unwrap();
        assert!(found.row < found.history_rows);
        assert_eq!((found.start_column, found.end_column), (0, 9));
    }

    shell.send_line("月🙂").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !shell
        .poll_tail(2)
        .iter()
        .any(|line| line == "received: 月🙂")
    {
        assert!(
            Instant::now() < deadline,
            "Bash did not receive input after the flood"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn zsh_opens_one_prompt_and_keeps_it_after_the_first_resize() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join(".zshrc"), "PROMPT='ide-prompt> '\n").unwrap();
    std::fs::create_dir(root.path().join(".zsh_sessions")).unwrap();
    std::fs::write(
        root.path().join(".zsh_sessions/inherited-terminal.session"),
        "print unexpected-restored-session\n",
    )
    .unwrap();

    let mut command = super::CommandBuilder::new("/bin/zsh");
    command.cwd(root.path());
    command.arg("-i");
    command.env("ZDOTDIR", root.path());
    command.env("TERM_PROGRAM", "Apple_Terminal");
    command.env("TERM_SESSION_ID", "inherited-terminal");
    command.env_remove("SHELL_SESSIONS_DISABLE");
    super::set_terminal_environment(&mut command);
    let shell = super::NativePtySession::spawn_command(root.path(), command, "test zsh").unwrap();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let lines = shell.poll_tail(100);
        if lines.iter().any(|line| line == "ide-prompt>") {
            assert_eq!(lines, ["ide-prompt>"]);
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{lines:?}");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    shell.resize(5, 60);
    // Give ZLE time to repaint in response to SIGWINCH.
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(shell.poll_tail(100), ["ide-prompt>"]);
}

#[cfg(unix)]
#[test]
fn dropping_a_session_kills_and_reaps_the_shell() {
    let session =
        super::NativePtySession::spawn_with_shell(&std::env::temp_dir(), "/bin/sh", "test")
            .unwrap();
    let process = session.process.as_ref().unwrap();
    let pid = process.lock().unwrap().child.process_id().unwrap() as i32;
    // A foreground job that ignores hangup, as a dev server might.
    session.send_line("trap '' HUP; sleep 60").unwrap();
    let pause = || std::thread::sleep(std::time::Duration::from_millis(50));
    let job = (0..100)
        .find_map(|_| {
            pause();
            process
                .lock()
                .unwrap()
                .master
                .process_group_leader()
                .filter(|group| *group != pid)
        })
        .expect("the job never reached the foreground");
    drop(session);
    // An unreaped zombie would still accept signal 0.
    let gone = |target: i32| {
        (0..100).any(|_| {
            pause();
            unsafe { libc::kill(target, 0) != 0 }
        })
    };
    assert!(gone(pid), "shell {pid} survived");
    assert!(gone(-job), "foreground job group {job} survived");
}

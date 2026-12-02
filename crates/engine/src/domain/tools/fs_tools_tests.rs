use super::is_long_running_command;

#[test]
fn detects_scanners_in_various_shapes() {
    assert!(is_long_running_command("nmap -p- 10.0.0.5"));
    assert!(is_long_running_command("sudo nmap -sS target"));
    assert!(is_long_running_command(
        "/usr/bin/ffuf -u https://x/FUZZ -w list"
    ));
    assert!(is_long_running_command(
        "proxychains4 sqlmap -u 'https://x?id=1'"
    ));
    assert!(is_long_running_command(
        "HTTPS_PROXY=x gobuster dir -u https://x"
    ));
    assert!(is_long_running_command("cat urls.txt | httpx"));
    assert!(is_long_running_command("nmap.exe -A host"));
}

#[test]
fn leaves_ordinary_commands_foreground() {
    for c in [
        "ls -la",
        "cat file.txt",
        "cargo check",
        "git status",
        "echo nmap", // 'nmap' is an argument, not the binary
        "python calc.py",
        "grep foo bar.txt",
    ] {
        assert!(
            !is_long_running_command(c),
            "{c} should NOT auto-background"
        );
    }
}

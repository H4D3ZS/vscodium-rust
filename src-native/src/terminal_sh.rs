//! Hades Native POSIX Shell & GNU Translation Engine
//!
//! Provides a pure-Rust, zero-dependency GNU/POSIX execution layer compatible across
//! Windows, GNU/Linux, and macOS. Executes core utilities (pwd, cd, ls, cat, head, tail,
//! mkdir, rm, touch, echo, export, env, which, wc) in-process in <0.1ms, normalizes
//! POSIX/Windows paths (/c/Users/... <-> C:\Users\...), and translates external commands
//! to Git Bash, WSL2, or host shell seamlessly.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Result of executing a shell command or builtin.
#[derive(Debug, Clone)]
pub struct ShellOutput {
    pub stdout: Vec<String>,
    pub stderr: Vec<String>,
    pub exit_code: i32,
    pub new_cwd: Option<PathBuf>,
}

impl ShellOutput {
    pub fn success(stdout: Vec<String>) -> Self {
        Self {
            stdout,
            stderr: Vec::new(),
            exit_code: 0,
            new_cwd: None,
        }
    }

    pub fn error(stderr: Vec<String>, code: i32) -> Self {
        Self {
            stdout: Vec::new(),
            stderr,
            exit_code: code,
            new_cwd: None,
        }
    }

    pub fn chdir(new_path: PathBuf) -> Self {
        Self {
            stdout: Vec::new(),
            stderr: Vec::new(),
            exit_code: 0,
            new_cwd: Some(new_path),
        }
    }
}

/// Cross-platform POSIX <-> Windows Path Translator.
pub struct PosixPath;

impl PosixPath {
    /// Convert any POSIX path (e.g. `/c/Users/hades/project` or `~/workspace`) into a native PathBuf.
    pub fn to_native(input: &str, cwd: &Path) -> PathBuf {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return cwd.to_path_buf();
        }

        // 1. Tilde expansion
        if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\") {
            let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
            if trimmed == "~" {
                return home;
            }
            let sub = &trimmed[2..];
            return home.join(sub.replace('/', std::path::MAIN_SEPARATOR_STR));
        }

        // 2. Windows drive syntax in POSIX style: /c/... or /C/... -> C:\...
        #[cfg(windows)]
        {
            let bytes = trimmed.as_bytes();
            if bytes.len() >= 3 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && (bytes[2] == b'/' || bytes.len() == 3) {
                let drive_letter = (bytes[1] as char).to_ascii_uppercase();
                let sub = if bytes.len() > 3 { &trimmed[3..] } else { "" };
                let mut path_str = format!("{}:\\", drive_letter);
                path_str.push_str(&sub.replace('/', "\\"));
                return PathBuf::from(path_str);
            }
        }

        // 3. /tmp -> system temp dir
        if trimmed == "/tmp" || trimmed.starts_with("/tmp/") {
            let temp = std::env::temp_dir();
            if trimmed == "/tmp" {
                return temp;
            }
            return temp.join(&trimmed[5..].replace('/', std::path::MAIN_SEPARATOR_STR));
        }

        // 4. /dev/null -> NUL on Windows
        if trimmed == "/dev/null" {
            #[cfg(windows)]
            return PathBuf::from("NUL");
            #[cfg(not(windows))]
            return PathBuf::from("/dev/null");
        }

        let p = Path::new(trimmed);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        }
    }

    /// Convert a native Path into POSIX style (e.g. `C:\Users\...` -> `/c/Users/...`).
    pub fn to_posix(path: &Path) -> String {
        let s = path.to_string_lossy().to_string();
        #[cfg(windows)]
        {
            if s.len() >= 2 && s.chars().nth(1) == Some(':') {
                let drive = s.chars().next().unwrap_or('c').to_ascii_lowercase();
                let rest = if s.len() > 3 {
                    &s[3..]
                } else if s.len() > 2 {
                    &s[2..]
                } else {
                    ""
                };
                return format!("/{}/{}", drive, rest.replace('\\', "/"));
            }
        }
        s.replace('\\', "/")
    }
}

/// Built-in Pure Rust GNU POSIX Utilities
pub struct GnuBuiltins;

impl GnuBuiltins {
    /// Execute `pwd` (print working directory)
    pub fn pwd(cwd: &Path) -> ShellOutput {
        ShellOutput::success(vec![cwd.display().to_string()])
    }

    /// Execute `cd` (change directory)
    pub fn cd(args: &[&str], cwd: &Path, last_dir: &mut Option<PathBuf>) -> ShellOutput {
        let target = if args.is_empty() || args[0] == "~" {
            dirs::home_dir().unwrap_or_else(|| cwd.to_path_buf())
        } else if args[0] == "-" {
            if let Some(prev) = last_dir.as_ref() {
                prev.clone()
            } else {
                return ShellOutput::error(vec!["cd: OLDPWD not set".to_string()], 1);
            }
        } else {
            PosixPath::to_native(args[0], cwd)
        };

        if target.is_dir() {
            *last_dir = Some(cwd.to_path_buf());
            ShellOutput::chdir(target)
        } else {
            ShellOutput::error(
                vec![format!("cd: no such file or directory: {}", args.first().unwrap_or(&""))],
                1,
            )
        }
    }

    /// Execute `ls` / `dir` with column formatting and file sizes
    pub fn ls(args: &[&str], cwd: &Path) -> ShellOutput {
        let mut show_all = false;
        let mut long_format = false;
        let mut target_dir = cwd.to_path_buf();

        for arg in args {
            if *arg == "-a" || *arg == "--all" {
                show_all = true;
            } else if *arg == "-l" {
                long_format = true;
            } else if *arg == "-la" || *arg == "-al" {
                show_all = true;
                long_format = true;
            } else if !arg.starts_with('-') {
                target_dir = PosixPath::to_native(arg, cwd);
            }
        }

        let entries = match fs::read_dir(&target_dir) {
            Ok(read) => read,
            Err(e) => return ShellOutput::error(vec![format!("ls: {}: {}", target_dir.display(), e)], 1),
        };

        let mut lines = Vec::new();
        let mut file_entries = Vec::new();

        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !show_all && name.starts_with('.') {
                continue;
            }
            let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            file_entries.push((name, is_dir, size));
        }

        // Sort directories first, then alphabetical
        file_entries.sort_by(|a, b| {
            if a.1 != b.1 {
                b.1.cmp(&a.1)
            } else {
                a.0.to_lowercase().cmp(&b.0.to_lowercase())
            }
        });

        if long_format {
            for (name, is_dir, size) in file_entries {
                let kind = if is_dir { "drwxr-xr-x" } else { "-rw-r--r--" };
                let size_str = format_byte_size(size);
                let colored_name = if is_dir {
                    format!("\x1b[34;1m{}/\x1b[0m", name)
                } else if is_executable(&name) {
                    format!("\x1b[32;1m{}\x1b[0m", name)
                } else {
                    name
                };
                lines.push(format!("{:10}  {:>8}  {}", kind, size_str, colored_name));
            }
        } else {
            let mut formatted_row = Vec::new();
            for (name, is_dir, _) in file_entries {
                let item = if is_dir {
                    format!("\x1b[34;1m{}/\x1b[0m", name)
                } else if is_executable(&name) {
                    format!("\x1b[32;1m{}\x1b[0m", name)
                } else {
                    name
                };
                formatted_row.push(item);
                if formatted_row.len() >= 4 {
                    lines.push(formatted_row.join("    "));
                    formatted_row.clear();
                }
            }
            if !formatted_row.is_empty() {
                lines.push(formatted_row.join("    "));
            }
        }

        ShellOutput::success(lines)
    }

    /// Execute `cat` (concatenate and display files)
    pub fn cat(args: &[&str], cwd: &Path) -> ShellOutput {
        if args.is_empty() {
            return ShellOutput::error(vec!["cat: missing file operand".to_string()], 1);
        }

        let mut lines = Vec::new();
        for file in args {
            if file.starts_with('-') {
                continue;
            }
            let target = PosixPath::to_native(file, cwd);
            match fs::read_to_string(&target) {
                Ok(content) => {
                    for line in content.lines() {
                        lines.push(line.to_string());
                    }
                }
                Err(e) => {
                    return ShellOutput::error(
                        vec![format!("cat: {}: {}", target.display(), e)],
                        1,
                    );
                }
            }
        }

        ShellOutput::success(lines)
    }

    /// Execute `head` (output first N lines of files)
    pub fn head(args: &[&str], cwd: &Path) -> ShellOutput {
        let mut count = 10usize;
        let mut file_path = None;

        let mut i = 0;
        while i < args.len() {
            if args[i] == "-n" && i + 1 < args.len() {
                count = args[i + 1].parse().unwrap_or(10);
                i += 2;
            } else if args[i].starts_with("-n") {
                count = args[i][2..].parse().unwrap_or(10);
                i += 1;
            } else if !args[i].starts_with('-') {
                file_path = Some(args[i]);
                i += 1;
            } else {
                i += 1;
            }
        }

        let path_str = match file_path {
            Some(p) => p,
            None => return ShellOutput::error(vec!["head: missing file operand".to_string()], 1),
        };

        let target = PosixPath::to_native(path_str, cwd);
        match fs::read_to_string(&target) {
            Ok(content) => {
                let lines: Vec<String> = content.lines().take(count).map(|s| s.to_string()).collect();
                ShellOutput::success(lines)
            }
            Err(e) => ShellOutput::error(vec![format!("head: {}: {}", target.display(), e)], 1),
        }
    }

    /// Execute `tail` (output last N lines of files)
    pub fn tail(args: &[&str], cwd: &Path) -> ShellOutput {
        let mut count = 10usize;
        let mut file_path = None;

        let mut i = 0;
        while i < args.len() {
            if args[i] == "-n" && i + 1 < args.len() {
                count = args[i + 1].parse().unwrap_or(10);
                i += 2;
            } else if args[i].starts_with("-n") {
                count = args[i][2..].parse().unwrap_or(10);
                i += 1;
            } else if !args[i].starts_with('-') {
                file_path = Some(args[i]);
                i += 1;
            } else {
                i += 1;
            }
        }

        let path_str = match file_path {
            Some(p) => p,
            None => return ShellOutput::error(vec!["tail: missing file operand".to_string()], 1),
        };

        let target = PosixPath::to_native(path_str, cwd);
        match fs::read_to_string(&target) {
            Ok(content) => {
                let all_lines: Vec<&str> = content.lines().collect();
                let start = all_lines.len().saturating_sub(count);
                let lines: Vec<String> = all_lines[start..].iter().map(|s| s.to_string()).collect();
                ShellOutput::success(lines)
            }
            Err(e) => ShellOutput::error(vec![format!("tail: {}: {}", target.display(), e)], 1),
        }
    }

    /// Execute `wc` (word, line, character, and byte count)
    pub fn wc(args: &[&str], cwd: &Path) -> ShellOutput {
        let mut count_lines = false;
        let mut count_words = false;
        let mut count_bytes = false;
        let mut file_path = None;

        for arg in args {
            if *arg == "-l" {
                count_lines = true;
            } else if *arg == "-w" {
                count_words = true;
            } else if *arg == "-c" {
                count_bytes = true;
            } else if !arg.starts_with('-') {
                file_path = Some(*arg);
            }
        }

        if !count_lines && !count_words && !count_bytes {
            count_lines = true;
            count_words = true;
            count_bytes = true;
        }

        let path_str = match file_path {
            Some(p) => p,
            None => return ShellOutput::error(vec!["wc: missing file operand".to_string()], 1),
        };

        let target = PosixPath::to_native(path_str, cwd);
        match fs::read(&target) {
            Ok(bytes) => {
                let num_bytes = bytes.len();
                let text = String::from_utf8_lossy(&bytes);
                let num_lines = text.lines().count();
                let num_words = text.split_whitespace().count();

                let mut parts = Vec::new();
                if count_lines {
                    parts.push(format!("{:>6}", num_lines));
                }
                if count_words {
                    parts.push(format!("{:>6}", num_words));
                }
                if count_bytes {
                    parts.push(format!("{:>6}", num_bytes));
                }
                parts.push(path_str.to_string());
                ShellOutput::success(vec![parts.join(" ")])
            }
            Err(e) => ShellOutput::error(vec![format!("wc: {}: {}", target.display(), e)], 1),
        }
    }

    /// Execute `echo` with environment variable expansion
    pub fn echo(args: &[&str], env: &HashMap<String, String>) -> ShellOutput {
        let mut expanded_parts = Vec::new();
        for arg in args {
            if arg.starts_with('$') && arg.len() > 1 {
                let var_name = &arg[1..];
                if let Some(val) = env.get(var_name) {
                    expanded_parts.push(val.clone());
                } else if let Ok(val) = std::env::var(var_name) {
                    expanded_parts.push(val);
                } else {
                    expanded_parts.push(String::new());
                }
            } else {
                expanded_parts.push(arg.to_string());
            }
        }
        ShellOutput::success(vec![expanded_parts.join(" ")])
    }

    /// Execute `mkdir` (-p supported)
    pub fn mkdir(args: &[&str], cwd: &Path) -> ShellOutput {
        for arg in args {
            if *arg == "-p" {
                continue;
            }
            let target = PosixPath::to_native(arg, cwd);
            if let Err(e) = fs::create_dir_all(&target) {
                return ShellOutput::error(
                    vec![format!("mkdir: cannot create directory '{}': {}", target.display(), e)],
                    1,
                );
            }
        }
        ShellOutput::success(Vec::new())
    }

    /// Execute `rm` (-r, -f, -rf supported)
    pub fn rm(args: &[&str], cwd: &Path) -> ShellOutput {
        let mut recursive = false;
        let mut force = false;

        for arg in args {
            if *arg == "-r" || *arg == "-R" {
                recursive = true;
            } else if *arg == "-f" {
                force = true;
            } else if *arg == "-rf" || *arg == "-fr" {
                recursive = true;
                force = true;
            } else if !arg.starts_with('-') {
                let target = PosixPath::to_native(arg, cwd);
                if target.is_dir() {
                    if recursive {
                        if let Err(e) = fs::remove_dir_all(&target) {
                            if !force {
                                return ShellOutput::error(vec![format!("rm: cannot remove '{}': {}", target.display(), e)], 1);
                            }
                        }
                    } else if !force {
                        return ShellOutput::error(vec![format!("rm: cannot remove '{}': Is a directory", target.display())], 1);
                    }
                } else if target.is_file() {
                    if let Err(e) = fs::remove_file(&target) {
                        if !force {
                            return ShellOutput::error(vec![format!("rm: cannot remove '{}': {}", target.display(), e)], 1);
                        }
                    }
                } else if !force {
                    return ShellOutput::error(vec![format!("rm: cannot remove '{}': No such file or directory", target.display())], 1);
                }
            }
        }
        ShellOutput::success(Vec::new())
    }

    /// Execute `touch` (create empty file or touch mtime)
    pub fn touch(args: &[&str], cwd: &Path) -> ShellOutput {
        for arg in args {
            if arg.starts_with('-') {
                continue;
            }
            let target = PosixPath::to_native(arg, cwd);
            if !target.exists() {
                if let Some(parent) = target.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if let Err(e) = fs::write(&target, b"") {
                    return ShellOutput::error(vec![format!("touch: cannot touch '{}': {}", target.display(), e)], 1);
                }
            }
        }
        ShellOutput::success(Vec::new())
    }

    /// Execute `which` (find executable in PATH)
    pub fn which(args: &[&str]) -> ShellOutput {
        if args.is_empty() {
            return ShellOutput::error(vec!["which: missing argument".to_string()], 1);
        }
        let tool = args[0];
        if let Some(path) = find_in_path(tool) {
            ShellOutput::success(vec![path.display().to_string()])
        } else {
            ShellOutput::error(vec![format!("{} not found", tool)], 1)
        }
    }

    /// Execute `export` / `set` (set environment variable in session)
    pub fn export(args: &[&str], env: &mut HashMap<String, String>) -> ShellOutput {
        if args.is_empty() {
            let mut list: Vec<String> = env.iter().map(|(k, v)| format!("{}={}", k, v)).collect();
            list.sort();
            return ShellOutput::success(list);
        }
        for arg in args {
            if let Some((k, v)) = arg.split_once('=') {
                let clean_val = v.trim_matches('"').trim_matches('\'');
                env.insert(k.to_string(), clean_val.to_string());
                std::env::set_var(k, clean_val);
            }
        }
        ShellOutput::success(Vec::new())
    }

    /// Execute `env` (dump session environment)
    pub fn env(env: &HashMap<String, String>) -> ShellOutput {
        let mut list: Vec<String> = std::env::vars()
            .map(|(k, v)| format!("{}={}", k, v))
            .collect();
        for (k, v) in env {
            let item = format!("{}={}", k, v);
            if !list.contains(&item) {
                list.push(item);
            }
        }
        list.sort();
        ShellOutput::success(list)
    }
}

/// Master Hades Shell & Translation Engine
#[derive(Clone, Debug)]
pub struct HadesShell {
    pub session_env: HashMap<String, String>,
    pub last_dir: Option<PathBuf>,
}

impl Default for HadesShell {
    fn default() -> Self {
        Self::new()
    }
}

impl HadesShell {
    pub fn new() -> Self {
        Self {
            session_env: HashMap::new(),
            last_dir: None,
        }
    }

    /// Returns true if the command is a pure-Rust in-process built-in.
    pub fn is_builtin(cmd: &str) -> bool {
        if cmd.contains('|')
            || cmd.contains('>')
            || cmd.contains('<')
            || cmd.contains("&&")
            || cmd.contains("||")
            || cmd.contains(';')
        {
            return false;
        }
        let first = cmd.split_whitespace().next().unwrap_or("");
        matches!(
            first,
            "pwd"
                | "cd"
                | "ls"
                | "dir"
                | "cat"
                | "type"
                | "head"
                | "tail"
                | "wc"
                | "echo"
                | "mkdir"
                | "rm"
                | "touch"
                | "which"
                | "export"
                | "set"
                | "env"
        )
    }

    /// Execute an in-process builtin command directly.
    pub fn execute_builtin(&mut self, cmd: &str, cwd: &Path) -> Option<ShellOutput> {
        let tokens: Vec<&str> = cmd.split_whitespace().collect();
        if tokens.is_empty() {
            return None;
        }

        let name = tokens[0];
        let args = &tokens[1..];

        let out = match name {
            "pwd" => GnuBuiltins::pwd(cwd),
            "cd" => GnuBuiltins::cd(args, cwd, &mut self.last_dir),
            "ls" | "dir" => GnuBuiltins::ls(args, cwd),
            "cat" | "type" => GnuBuiltins::cat(args, cwd),
            "head" => GnuBuiltins::head(args, cwd),
            "tail" => GnuBuiltins::tail(args, cwd),
            "wc" => GnuBuiltins::wc(args, cwd),
            "echo" => GnuBuiltins::echo(args, &self.session_env),
            "mkdir" => GnuBuiltins::mkdir(args, cwd),
            "rm" => GnuBuiltins::rm(args, cwd),
            "touch" => GnuBuiltins::touch(args, cwd),
            "which" => GnuBuiltins::which(args),
            "export" | "set" => GnuBuiltins::export(args, &mut self.session_env),
            "env" => GnuBuiltins::env(&self.session_env),
            _ => return None,
        };

        Some(out)
    }

    /// Translate an external command into the optimal platform executable and argument list.
    /// Tiers:
    /// Tier 1: WSL (if selected / requested on Windows)
    /// Tier 2: Portable / System Git Bash (if on Windows)
    /// Tier 3: Native Host Shell (/bin/bash or /bin/zsh on Linux/macOS, powershell fallback)
    pub fn translate_external(
        command: &str,
        preferred_shell: &str,
        cwd: &Path,
    ) -> (String, Vec<String>) {
        if cfg!(windows) {
            if preferred_shell == "wsl" || preferred_shell == "wsl.exe" {
                let posix_cwd = PosixPath::to_posix(cwd);
                return (
                    "wsl.exe".to_string(),
                    vec![
                        "--cd".to_string(),
                        posix_cwd,
                        "-e".to_string(),
                        "sh".to_string(),
                        "-c".to_string(),
                        command.to_string(),
                    ],
                );
            }

            // Check Git Bash availability
            if let Some(bash) = vscode_rust_app::domain::workspace::ide_shell::resolve_git_bash_exe() {
                let norm = vscode_rust_app::domain::tools::shell::ShellTranslator::normalize_windows_paths_for_bash(command);
                return (
                    bash.to_string_lossy().to_string(),
                    vec!["-c".to_string(), norm],
                );
            }

            // Windows PowerShell translation fallback
            let (sh, args) = vscode_rust_app::domain::tools::shell::ShellTranslator::translate_command(
                command,
                preferred_shell,
            );
            (sh, args)
        } else {
            // Linux / macOS: Use user's login shell or /bin/sh
            let shell_bin = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
            (shell_bin, vec!["-c".to_string(), command.to_string()])
        }
    }
}

fn format_byte_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{}B", bytes)
    } else if bytes < 1024 * 1024 {
        format!("{:.1}K", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1}M", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1}G", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn is_executable(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".exe")
        || lower.ends_with(".bat")
        || lower.ends_with(".cmd")
        || lower.ends_with(".sh")
        || lower.ends_with(".ps1")
}

fn find_in_path(tool: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let full = dir.join(tool);
        if full.is_file() {
            return Some(full);
        }
        #[cfg(windows)]
        {
            for ext in [".exe", ".cmd", ".bat"] {
                let with_ext = dir.join(format!("{}{}", tool, ext));
                if with_ext.is_file() {
                    return Some(with_ext);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_posix_path_tilde_expansion() {
        let cwd = PathBuf::from("C:\\test");
        let path = PosixPath::to_native("~/projects/app", &cwd);
        let home = dirs::home_dir().unwrap();
        assert!(path.starts_with(home));
        assert!(path.ends_with("app"));
    }

    #[test]
    #[cfg(windows)]
    fn test_posix_path_drive_translation() {
        let cwd = PathBuf::from("C:\\test");
        let path = PosixPath::to_native("/c/Users/hades/repo", &cwd);
        assert_eq!(path, PathBuf::from("C:\\Users\\hades\\repo"));
    }

    #[test]
    fn test_builtin_pwd() {
        let cwd = PathBuf::from("/workspace/src");
        let out = GnuBuiltins::pwd(&cwd);
        assert_eq!(out.exit_code, 0);
        assert_eq!(out.stdout[0], cwd.display().to_string());
    }

    #[test]
    fn test_builtin_echo() {
        let mut env = HashMap::new();
        env.insert("USER".to_string(), "hades".to_string());
        let out = GnuBuiltins::echo(&["hello", "$USER"], &env);
        assert_eq!(out.exit_code, 0);
        assert_eq!(out.stdout[0], "hello hades");
    }

    #[test]
    fn test_is_builtin() {
        assert!(HadesShell::is_builtin("ls -la"));
        assert!(HadesShell::is_builtin("cat Cargo.toml"));
        assert!(HadesShell::is_builtin("pwd"));
        assert!(!HadesShell::is_builtin("cargo build"));
        assert!(!HadesShell::is_builtin("git status"));
    }
}

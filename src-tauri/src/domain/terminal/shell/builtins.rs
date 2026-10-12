//! Builtins.
//!
//! These cannot be external programs: `cd` in a child process changes nothing,
//! `export` would set a variable that dies with the child, and `exit` has to
//! end *this* shell. That is the whole definition of a builtin — not a speed
//! optimisation.
//!
//! `test` is here too, which matters more than it looks: `[ -f x ]` is in every
//! script, and on Windows there is no `/usr/bin/test` to fall back to. Having it
//! built in is a large part of what makes the same script run on all three
//! platforms.

use std::io::Write;
use std::path::{Path, PathBuf};

use super::exec::{Flow, Shell, Sinks};

/// Does this name refer to a builtin?
pub fn is_builtin(name: &str) -> bool {
    matches!(
        name,
        "cd" | "pwd"
            | "echo"
            | "printf"
            | "export"
            | "unset"
            | "set"
            | "shift"
            | "true"
            | "false"
            | ":"
            | "test"
            | "["
            | "exit"
            | "return"
            | "break"
            | "continue"
            | "eval"
            | "source"
            | "."
            | "type"
            | "command"
            | "read"
            | "unalias"
            | "hash"
            | "local"
            | "[["
    )
}

impl Shell {
    /// Run `argv` if it names a builtin. `None` means it does not.
    pub(super) fn run_builtin(
        &mut self,
        argv: &[String],
        sinks: &mut Sinks<'_>,
        stdin: Option<&[u8]>,
    ) -> Option<Flow> {
        let name = argv[0].as_str();
        let args = &argv[1..];
        if !is_builtin(name) {
            return None;
        }

        let flow = match name {
            "true" | ":" => {
                self.set_status(0);
                Flow::Normal
            }
            "false" => {
                self.set_status(1);
                Flow::Normal
            }
            "cd" => self.builtin_cd(args, sinks),
            "pwd" => {
                let _ = writeln!(sinks.out, "{}", self.cwd().display());
                self.set_status(0);
                Flow::Normal
            }
            "echo" => self.builtin_echo(args, sinks),
            "printf" => self.builtin_printf(args, sinks),
            "export" => self.builtin_export(args, sinks),
            "unset" => {
                for a in args {
                    self.unset_var(a);
                }
                self.set_status(0);
                Flow::Normal
            }
            "set" => self.builtin_set(args, sinks),
            "shift" => self.builtin_shift(args, sinks),
            "test" | "[" => self.builtin_test(name, args, sinks),
            "[[" => self.builtin_dbracket(args, sinks),
            "local" => self.builtin_local(args, sinks),
            "exit" => {
                let code = args
                    .first()
                    .and_then(|a| a.parse::<i32>().ok())
                    .unwrap_or(self.status());
                Flow::Exit(code)
            }
            "return" => {
                let code = args
                    .first()
                    .and_then(|a| a.parse::<i32>().ok())
                    .unwrap_or(self.status());
                Flow::Return(code)
            }
            "break" => Flow::Break(level(args)),
            "continue" => Flow::Continue(level(args)),
            "eval" => {
                let joined = args.join(" ");
                let code = self.run(&joined, sinks);
                self.set_status(code);
                Flow::Normal
            }
            "source" | "." => self.builtin_source(args, sinks),
            "type" | "command" => self.builtin_type(name, args, sinks),
            "read" => self.builtin_read(args, sinks, stdin),
            // Accepted and ignored: scripts call them, and failing would stop
            // an otherwise working script for no reason.
            "unalias" | "hash" => {
                self.set_status(0);
                Flow::Normal
            }
            _ => return None,
        };
        Some(flow)
    }

    fn builtin_cd(&mut self, args: &[String], sinks: &mut Sinks<'_>) -> Flow {
        let target: PathBuf = match args.first().map(String::as_str) {
            // Bare `cd` goes home.
            None | Some("") => match self.get("HOME") {
                Some(h) => PathBuf::from(h),
                None => {
                    let _ = writeln!(sinks.err, "cd: HOME not set");
                    self.set_status(1);
                    return Flow::Normal;
                }
            },
            // `cd -` returns to the previous directory.
            Some("-") => match self.get("OLDPWD") {
                Some(p) => {
                    // And prints it, as every shell does.
                    let _ = writeln!(sinks.out, "{p}");
                    PathBuf::from(p)
                }
                None => {
                    let _ = writeln!(sinks.err, "cd: OLDPWD not set");
                    self.set_status(1);
                    return Flow::Normal;
                }
            },
            Some(p) => {
                let path = Path::new(p);
                if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    self.cwd().join(path)
                }
            }
        };

        // Resolve `..` and symlinks, so `pwd` afterwards is a real path.
        let resolved = match std::fs::canonicalize(&target) {
            Ok(p) => p,
            Err(e) => {
                let _ = writeln!(sinks.err, "cd: {}: {e}", target.display());
                self.set_status(1);
                return Flow::Normal;
            }
        };
        if !resolved.is_dir() {
            let _ = writeln!(sinks.err, "cd: {}: not a directory", resolved.display());
            self.set_status(1);
            return Flow::Normal;
        }

        let old = self.cwd().to_string_lossy().into_owned();
        self.set_cwd(resolved.clone());
        self.set("OLDPWD", &old);
        self.set("PWD", &resolved.to_string_lossy());
        self.set_status(0);
        Flow::Normal
    }

    fn builtin_echo(&mut self, args: &[String], sinks: &mut Sinks<'_>) -> Flow {
        // `-n` suppresses the newline, `-e` interprets escapes. Both are so
        // widely used that omitting them breaks ordinary scripts.
        let mut newline = true;
        let mut escapes = false;
        let mut rest = args;
        while let Some(first) = rest.first() {
            match first.as_str() {
                "-n" => {
                    newline = false;
                    rest = &rest[1..];
                }
                "-e" => {
                    escapes = true;
                    rest = &rest[1..];
                }
                "-E" => {
                    escapes = false;
                    rest = &rest[1..];
                }
                _ => break,
            }
        }
        let text = rest.join(" ");
        let text = if escapes { interpret_escapes(&text) } else { text };
        let _ = write!(sinks.out, "{text}");
        if newline {
            let _ = writeln!(sinks.out);
        }
        self.set_status(0);
        Flow::Normal
    }

    fn builtin_printf(&mut self, args: &[String], sinks: &mut Sinks<'_>) -> Flow {
        let Some(format) = args.first() else {
            let _ = writeln!(sinks.err, "printf: missing format");
            self.set_status(1);
            return Flow::Normal;
        };
        let out = format_printf(format, &args[1..]);
        let _ = write!(sinks.out, "{out}");
        self.set_status(0);
        Flow::Normal
    }

    fn builtin_export(&mut self, args: &[String], sinks: &mut Sinks<'_>) -> Flow {
        if args.is_empty() {
            for (k, v) in self.exported_vars() {
                let _ = writeln!(sinks.out, "export {k}={v}");
            }
            self.set_status(0);
            return Flow::Normal;
        }
        for a in args {
            match a.split_once('=') {
                Some((name, value)) => {
                    self.set(name, value);
                    self.mark_exported(name);
                }
                // `export NAME` exports an already-set variable.
                None => self.mark_exported(a),
            }
        }
        self.set_status(0);
        Flow::Normal
    }

    fn builtin_set(&mut self, args: &[String], sinks: &mut Sinks<'_>) -> Flow {
        if args.is_empty() {
            for (k, v) in self.all_vars() {
                let _ = writeln!(sinks.out, "{k}={v}");
            }
            self.set_status(0);
            return Flow::Normal;
        }
        let mut opts = self.options;
        let mut positional: Option<Vec<String>> = None;
        for a in args {
            match a.as_str() {
                "-e" => opts.errexit = true,
                "+e" => opts.errexit = false,
                "-u" => opts.nounset = true,
                "+u" => opts.nounset = false,
                "-x" => opts.xtrace = true,
                "+x" => opts.xtrace = false,
                "--" => positional = Some(Vec::new()),
                // `set -o name` / `set +o name`. Silently accepting an unknown
                // option is worse than refusing it: the script believes a
                // safety flag is on when it is not.
                "-o" | "+o" => {
                    let on = a == "-o";
                    match args.get(args.iter().position(|x| x == a).unwrap_or(0) + 1) {
                        Some(name) if name == "pipefail" => opts.pipefail = on,
                        Some(name) if name == "errexit" => opts.errexit = on,
                        Some(name) if name == "nounset" => opts.nounset = on,
                        Some(name) if name == "xtrace" => opts.xtrace = on,
                        Some(name) => {
                            let _ = writeln!(sinks.err, "set: {name}: unsupported option");
                            self.options = opts;
                            self.set_status(1);
                            return Flow::Normal;
                        }
                        None => {}
                    }
                }
                // The option name itself, already consumed above.
                "pipefail" | "errexit" | "nounset" | "xtrace" => {}
                other => {
                    // Combined flags like `-eu`.
                    if let Some(flags) = other.strip_prefix('-') {
                        if !flags.is_empty() && flags.chars().all(|c| "eux".contains(c)) {
                            for c in flags.chars() {
                                match c {
                                    'e' => opts.errexit = true,
                                    'u' => opts.nounset = true,
                                    'x' => opts.xtrace = true,
                                    _ => {}
                                }
                            }
                            continue;
                        }
                    }
                    positional.get_or_insert_with(Vec::new).push(other.to_string());
                }
            }
        }
        self.options = opts;
        if let Some(p) = positional {
            self.replace_args(p);
        }
        self.set_status(0);
        Flow::Normal
    }

    fn builtin_shift(&mut self, args: &[String], sinks: &mut Sinks<'_>) -> Flow {
        let n: usize = args
            .first()
            .and_then(|a| a.parse().ok())
            .unwrap_or(1);
        if !self.shift_args(n) {
            let _ = writeln!(sinks.err, "shift: cannot shift past the last parameter");
            self.set_status(1);
        } else {
            self.set_status(0);
        }
        Flow::Normal
    }

    fn builtin_source(&mut self, args: &[String], sinks: &mut Sinks<'_>) -> Flow {
        let Some(path) = args.first() else {
            let _ = writeln!(sinks.err, "source: missing file");
            self.set_status(1);
            return Flow::Normal;
        };
        let full = if Path::new(path).is_absolute() {
            PathBuf::from(path)
        } else {
            self.cwd().join(path)
        };
        match std::fs::read_to_string(&full) {
            Ok(text) => {
                // Runs in this shell, which is the point of `source`.
                let code = self.run(&text, sinks);
                self.set_status(code);
            }
            Err(e) => {
                let _ = writeln!(sinks.err, "source: {path}: {e}");
                self.set_status(1);
            }
        }
        Flow::Normal
    }

    fn builtin_type(&mut self, name: &str, args: &[String], sinks: &mut Sinks<'_>) -> Flow {
        let Some(target) = args.first() else {
            self.set_status(if name == "type" { 1 } else { 0 });
            return Flow::Normal;
        };
        // `command -v x` and `type x` both answer "what would run".
        let target = if target == "-v" {
            match args.get(1) {
                Some(t) => t,
                None => {
                    self.set_status(1);
                    return Flow::Normal;
                }
            }
        } else {
            target
        };

        if self.has_function(target) {
            let _ = writeln!(sinks.out, "{target} is a function");
            self.set_status(0);
        } else if is_builtin(target) {
            let _ = writeln!(sinks.out, "{target} is a shell builtin");
            self.set_status(0);
        } else {
            match crate::domain::services::runtime_env::resolve_tool(&[target.as_str()], None) {
                Some(p) => {
                    let _ = writeln!(sinks.out, "{}", p.display());
                    self.set_status(0);
                }
                None => {
                    let _ = writeln!(sinks.err, "{target}: not found");
                    self.set_status(1);
                }
            }
        }
        Flow::Normal
    }

    fn builtin_read(
        &mut self,
        args: &[String],
        sinks: &mut Sinks<'_>,
        stdin: Option<&[u8]>,
    ) -> Flow {
        let names: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
        let Some(bytes) = stdin else {
            // No input available — end of file, which is a non-zero status and
            // how `while read` terminates.
            let _ = sinks.out.flush();
            self.set_status(1);
            return Flow::Normal;
        };
        let text = String::from_utf8_lossy(bytes);
        let line = text.lines().next().unwrap_or("");
        if line.is_empty() && text.is_empty() {
            self.set_status(1);
            return Flow::Normal;
        }

        if names.is_empty() {
            self.set("REPLY", line);
        } else {
            let fields: Vec<&str> = line.split_whitespace().collect();
            for (i, name) in names.iter().enumerate() {
                // The last variable gets everything that is left, as POSIX says.
                let value = if i + 1 == names.len() && fields.len() > names.len() {
                    fields[i..].join(" ")
                } else {
                    fields.get(i).copied().unwrap_or("").to_string()
                };
                self.set(name, &value);
            }
        }
        self.set_status(0);
        Flow::Normal
    }

    /// `local name=value` — a variable that dies with the function.
    fn builtin_local(&mut self, args: &[String], sinks: &mut Sinks<'_>) -> Flow {
        if args.is_empty() {
            self.set_status(0);
            return Flow::Normal;
        }
        for a in args {
            let (name, value) = match a.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (a.as_str(), None),
            };
            if !self.declare_local(name) {
                let _ = writeln!(sinks.err, "local: can only be used in a function");
                self.set_status(1);
                return Flow::Normal;
            }
            match value {
                Some(v) => self.set(name, v),
                // `local x` with no value starts it unset, not inherited.
                None => self.unset_var(name),
            }
        }
        self.set_status(0);
        Flow::Normal
    }

    /// `[[ ... ]]` — bash's test keyword.
    ///
    /// Worth having beyond `[`: the right-hand side of `==` is a *pattern*, so
    /// `[[ $f == *.rs ]]` is the idiom scripts actually use, and `&&` / `||`
    /// work inside the brackets instead of chaining whole commands.
    fn builtin_dbracket(&mut self, args: &[String], sinks: &mut Sinks<'_>) -> Flow {
        let mut args = args.to_vec();
        match args.pop() {
            Some(last) if last == "]]" => {}
            _ => {
                let _ = writeln!(sinks.err, "[[: missing `]]`");
                self.set_status(2);
                return Flow::Normal;
            }
        }
        let result = self.eval_dbracket(&args);
        self.set_status(i32::from(!result));
        Flow::Normal
    }

    fn eval_dbracket(&self, args: &[String]) -> bool {
        // `||` binds loosest, then `&&`, so split on those first.
        if let Some(i) = args.iter().position(|a| a == "||") {
            return self.eval_dbracket(&args[..i]) || self.eval_dbracket(&args[i + 1..]);
        }
        if let Some(i) = args.iter().position(|a| a == "&&") {
            return self.eval_dbracket(&args[..i]) && self.eval_dbracket(&args[i + 1..]);
        }
        if args.first().map(String::as_str) == Some("!") {
            return !self.eval_dbracket(&args[1..]);
        }
        // Parenthesised grouping.
        if args.first().map(String::as_str) == Some("(")
            && args.last().map(String::as_str) == Some(")")
        {
            return self.eval_dbracket(&args[1..args.len() - 1]);
        }

        // The one real difference from `[`: the right side of == / != is a
        // glob pattern, not a literal.
        if args.len() == 3 {
            let (a, op, b) = (args[0].as_str(), args[1].as_str(), args[2].as_str());
            match op {
                "==" | "=" => return super::pattern::matches(b, a, false),
                "!=" => return !super::pattern::matches(b, a, false),
                _ => {}
            }
        }
        // Everything else behaves as `test` does.
        self.eval_test(args)
    }

    /// `test` / `[` — the file and string predicates scripts rely on.
    fn builtin_test(&mut self, name: &str, args: &[String], sinks: &mut Sinks<'_>) -> Flow {
        let mut args = args.to_vec();
        if name == "[" {
            match args.pop() {
                Some(last) if last == "]" => {}
                _ => {
                    let _ = writeln!(sinks.err, "[: missing `]`");
                    self.set_status(2);
                    return Flow::Normal;
                }
            }
        }
        let result = self.eval_test(&args);
        // 0 is true in a shell.
        self.set_status(i32::from(!result));
        Flow::Normal
    }

    pub(super) fn eval_test(&self, args: &[String]) -> bool {
        let path = |p: &str| -> PathBuf {
            let pb = Path::new(p);
            if pb.is_absolute() {
                pb.to_path_buf()
            } else {
                self.cwd().join(pb)
            }
        };

        match args.len() {
            // `test` with nothing is false.
            0 => false,
            // One argument: true when non-empty.
            1 => !args[0].is_empty(),
            2 => {
                let (op, a) = (args[0].as_str(), args[1].as_str());
                match op {
                    "-n" => !a.is_empty(),
                    "-z" => a.is_empty(),
                    "-e" => path(a).exists(),
                    "-f" => path(a).is_file(),
                    "-d" => path(a).is_dir(),
                    "-s" => std::fs::metadata(path(a)).map(|m| m.len() > 0).unwrap_or(false),
                    "-r" => path(a).exists(),
                    "-w" => path(a).exists(),
                    "-x" => is_executable(&path(a)),
                    "-L" | "-h" => std::fs::symlink_metadata(path(a))
                        .map(|m| m.file_type().is_symlink())
                        .unwrap_or(false),
                    "!" => !self.eval_test(&args[1..]),
                    _ => false,
                }
            }
            3 => {
                let (a, op, b) = (args[0].as_str(), args[1].as_str(), args[2].as_str());
                match op {
                    "=" | "==" => a == b,
                    "!=" => a != b,
                    // Numeric comparisons: a non-numeric operand is false
                    // rather than a panic.
                    "-eq" | "-ne" | "-lt" | "-le" | "-gt" | "-ge" => {
                        match (a.trim().parse::<i64>(), b.trim().parse::<i64>()) {
                            (Ok(x), Ok(y)) => match op {
                                "-eq" => x == y,
                                "-ne" => x != y,
                                "-lt" => x < y,
                                "-le" => x <= y,
                                "-gt" => x > y,
                                _ => x >= y,
                            },
                            _ => false,
                        }
                    }
                    // String ordering.
                    "<" => a < b,
                    ">" => a > b,
                    _ => {
                        if a == "!" {
                            !self.eval_test(&args[1..])
                        } else {
                            false
                        }
                    }
                }
            }
            _ => {
                // `-a` / `-o` and a leading `!`.
                if args[0] == "!" {
                    return !self.eval_test(&args[1..]);
                }
                if let Some(i) = args.iter().position(|a| a == "-o") {
                    return self.eval_test(&args[..i]) || self.eval_test(&args[i + 1..]);
                }
                if let Some(i) = args.iter().position(|a| a == "-a") {
                    return self.eval_test(&args[..i]) && self.eval_test(&args[i + 1..]);
                }
                false
            }
        }
    }
}

fn level(args: &[String]) -> u32 {
    args.first()
        .and_then(|a| a.parse::<u32>().ok())
        .unwrap_or(1)
        .max(1)
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

/// `echo -e` escapes.
fn interpret_escapes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('a') => out.push('\u{7}'),
            Some('b') => out.push('\u{8}'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                // An unknown escape keeps its backslash, like bash.
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// `printf` with the conversions that actually appear: `%s`, `%d`, `%%`.
///
/// Deliberately small, and it reuses the format for leftover arguments the way
/// POSIX specifies — `printf '%s\n' a b c` prints three lines.
fn format_printf(format: &str, args: &[String]) -> String {
    let mut out = String::new();
    let mut arg_i = 0usize;
    loop {
        let consumed_before = arg_i;
        let mut chars = format.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                },
                '%' => match chars.next() {
                    Some('%') => out.push('%'),
                    Some('s') => {
                        out.push_str(args.get(arg_i).map(String::as_str).unwrap_or(""));
                        arg_i += 1;
                    }
                    Some('d') | Some('i') => {
                        let v = args
                            .get(arg_i)
                            .and_then(|a| a.trim().parse::<i64>().ok())
                            .unwrap_or(0);
                        out.push_str(&v.to_string());
                        arg_i += 1;
                    }
                    Some(other) => {
                        out.push('%');
                        out.push(other);
                    }
                    None => out.push('%'),
                },
                other => out.push(other),
            }
        }
        // Reuse the format while arguments remain, but only if the format
        // consumes at least one — otherwise this would never end.
        if arg_i >= args.len() || arg_i == consumed_before {
            break;
        }
    }
    out
}

//! Words into arguments: expansion, field splitting, globbing.
//!
//! This is where a shell is usually wrong. The rules that matter and that are
//! each pinned by a test below:
//!
//! - An **unquoted** expansion is split on `IFS`; a quoted one is not. So
//!   `rm $file` breaks on a filename with a space and `rm "$file"` does not.
//! - An unquoted expansion of an **empty or unset** variable disappears
//!   entirely — `cmd $empty` passes zero arguments, `cmd "$empty"` passes one
//!   empty argument. Getting this wrong changes `argc`.
//! - `"$@"` expands to **one argument per parameter**, which is the only way to
//!   forward arguments without re-splitting them. `"$*"` joins them with the
//!   first character of `IFS`.
//! - A glob that matches **nothing** stays as written, so the command sees
//!   `*.rs` and can produce its own error rather than the pattern vanishing.
//! - Only text that was written **unquoted** can glob: `ls "*.rs"` looks for a
//!   file literally called `*.rs`.
//!
//! The environment is injected, so everything except pathname globbing is
//! tested without touching a filesystem or a real shell.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::arith;
use super::brace;
use super::lexer::{ParamModifier, Part, Word};
use super::pattern;

/// What expansion needs from the shell around it.
pub trait ShellEnv {
    fn get_var(&self, name: &str) -> Option<String>;
    fn set_var(&mut self, name: &str, value: &str);
    /// `$1`, `$2`, … — 1-based.
    fn positional(&self, index: usize) -> Option<String>;
    /// Every positional parameter, for `$@` and `$*`.
    fn positionals(&self) -> Vec<String>;
    /// `$?`
    fn last_status(&self) -> i32;
    /// `$$`
    fn shell_pid(&self) -> u32;
    /// `$0`
    fn shell_name(&self) -> String;
    /// Home directory for `~` or `~user`.
    fn home_dir(&self, user: Option<&str>) -> Option<PathBuf>;
    /// Where relative globs resolve from.
    fn cwd(&self) -> PathBuf;
    /// An array's elements, if `name` is one.
    fn get_array(&self, name: &str) -> Option<Vec<String>> {
        let _ = name;
        None
    }
    /// Run a command substitution and return its stdout.
    fn capture(&mut self, src: &str) -> Result<String, String>;
    /// Run `src` and return a path its output can be read from — `<(cmd)`.
    ///
    /// A temp file, not `/dev/fd`: that path does not exist on Windows, and a
    /// script should not behave differently there.
    fn substitute_process(&mut self, src: &str, reading: bool) -> Result<String, String>;
}

/// `IFS`, or the POSIX default when unset.
fn ifs(env: &dyn ShellEnv) -> String {
    env.get_var("IFS").unwrap_or_else(|| " \t\n".to_string())
}

/// A field under construction, tracking which of its characters were written
/// unquoted — the only ones allowed to glob or to be split.
#[derive(Clone, Debug, Default)]
struct Builder {
    text: String,
    /// One flag per char of `text`.
    bare: Vec<bool>,
}

impl Builder {
    fn push_str(&mut self, s: &str, bare: bool) {
        for c in s.chars() {
            self.text.push(c);
            self.bare.push(bare);
        }
    }

    fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

/// One expanded field, with its quoting still known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub text: String,
    /// Whether any character came from unquoted text, and so may glob.
    pub globbable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpandError(pub String);

impl std::fmt::Display for ExpandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Expand one word into the arguments it becomes.
///
/// Can be zero (an unquoted empty expansion), one, or many (field splitting or
/// a glob that matched).
pub fn expand_word(word: &Word, env: &mut dyn ShellEnv) -> Result<Vec<String>, ExpandError> {
    // Braces come first and are purely textual, so `{a,b}` becomes two words
    // before either is looked at any further.
    let mut out = Vec::new();
    for word in brace::expand(word) {
        expand_one_word(&word, env, &mut out)?;
    }
    Ok(out)
}

fn expand_one_word(
    word: &Word,
    env: &mut dyn ShellEnv,
    out: &mut Vec<String>,
) -> Result<(), ExpandError> {
    let fields = expand_fields(word, env, true)?;
    for f in fields {
        if f.globbable && has_live_metacharacters(&f.text) {
            let matched = glob_paths(&f.text, env);
            if matched.is_empty() {
                // POSIX: a pattern that matches nothing is left as written.
                out.push(unescape(&f.text));
            } else {
                out.extend(matched);
            }
        } else {
            out.push(unescape(&f.text));
        }
    }
    Ok(())
}

/// Expand where splitting and globbing must not happen: assignment values,
/// redirection targets, `case` subjects, here-string bodies.
pub fn expand_to_string(word: &Word, env: &mut dyn ShellEnv) -> Result<String, ExpandError> {
    let fields = expand_fields(word, env, false)?;
    Ok(fields
        .into_iter()
        .map(|f| unescape(&f.text))
        .collect::<Vec<_>>()
        .join(""))
}

/// Expand a word used as a pattern (`case`, `${v#pat}`), keeping the
/// metacharacters intact.
pub fn expand_pattern(word: &Word, env: &mut dyn ShellEnv) -> Result<String, ExpandError> {
    let fields = expand_fields(word, env, false)?;
    Ok(fields
        .into_iter()
        .map(|f| f.text)
        .collect::<Vec<_>>()
        .join(""))
}

/// Remove the escaping that marks a quoted metacharacter.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1}' {
            // Internal marker for "this character was quoted".
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Turn the internal quoted-character marker into a pattern-level `\` escape.
///
/// `unescape` drops the marker outright, which is right for a literal path and
/// wrong for a pattern: it is how `a'*'` came to glob, because the `*` the user
/// quoted was handed to the matcher live.
fn marker_to_pattern(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\u{1}' => {
                if let Some(next) = chars.next() {
                    out.push('\\');
                    out.push(next);
                }
            }
            // A backslash of its own would read as an escape in the pattern.
            '\\' => out.push_str("\\\\"),
            _ => out.push(c),
        }
    }
    out
}

/// Metacharacters that are still live. A marked one was quoted, so it is
/// literal and does not make the word a pattern at all.
fn has_live_metacharacters(s: &str) -> bool {
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '\u{1}' => {
                chars.next();
            }
            '*' | '?' | '[' => return true,
            _ => {}
        }
    }
    false
}

/// Protect a metacharacter that came from quoted text, so globbing skips it.
fn escape_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '\u{1}') {
            out.push('\u{1}');
        }
        out.push(c);
    }
    out
}

fn expand_fields(
    word: &Word,
    env: &mut dyn ShellEnv,
    split: bool,
) -> Result<Vec<Field>, ExpandError> {
    let separators = ifs(env);
    let mut fields: Vec<Builder> = vec![Builder::default()];
    // Did the word contain anything at all? `cmd $unset` must produce no
    // argument, but `cmd ""` must produce an empty one.
    let mut any_literal = false;

    for part in &word.0 {
        match part {
            Part::Lit { text, quoted } => {
                any_literal = true;
                let last = fields.last_mut().expect("never empty");
                if *quoted {
                    last.push_str(&escape_quoted(text), false);
                } else {
                    last.push_str(text, true);
                }
            }
            Part::Tilde { user } => {
                any_literal = true;
                let home = env
                    .home_dir(user.as_deref())
                    .map(|p| p.to_string_lossy().into_owned());
                let last = fields.last_mut().expect("never empty");
                match home {
                    // An unknown user is left literal, like every shell.
                    None => last.push_str(
                        &format!("~{}", user.clone().unwrap_or_default()),
                        false,
                    ),
                    Some(h) => last.push_str(&escape_quoted(&h), false),
                }
            }
            Part::Arith { src } => {
                any_literal = true;
                let value = eval_arith(src, env)?;
                let last = fields.last_mut().expect("never empty");
                last.push_str(&value, false);
            }
            Part::ProcSubst { src, reading } => {
                any_literal = true;
                let path = env
                    .substitute_process(src, *reading)
                    .map_err(ExpandError)?;
                let last = fields.last_mut().expect("never empty");
                last.push_str(&escape_quoted(&path), false);
            }
            Part::Command { src, quoted } => {
                any_literal = true;
                let out = env.capture(src).map_err(ExpandError)?;
                // Command substitution drops trailing newlines — otherwise
                // `x=$(pwd)` always ends with one.
                let out = out.trim_end_matches('\n').to_string();
                push_expansion(&mut fields, &out, *quoted, split, &separators);
            }
            Part::Param {
                name,
                modifier,
                quoted,
                index,
            } => {
                let expanded = expand_param(
                    name,
                    modifier.as_ref(),
                    *quoted,
                    index.as_deref(),
                    env,
                    &mut fields,
                    split,
                    &separators,
                )?;
                if expanded {
                    any_literal = true;
                }
            }
        }
    }

    let mut out: Vec<Field> = Vec::new();
    for (i, b) in fields.iter().enumerate() {
        // Drop a field that exists only because an expansion was empty.
        if b.is_empty() && !any_literal && fields.len() == 1 && i == 0 {
            continue;
        }
        if b.is_empty() && fields.len() > 1 {
            // Splitting never produces empty fields.
            continue;
        }
        out.push(Field {
            text: b.text.clone(),
            globbable: b.bare.iter().any(|x| *x),
        });
    }
    Ok(out)
}

/// Append an expansion's value, splitting it on `IFS` when it was unquoted.
fn push_expansion(
    fields: &mut Vec<Builder>,
    value: &str,
    quoted: bool,
    split: bool,
    separators: &str,
) {
    if quoted || !split || separators.is_empty() {
        // No splitting, and the value cannot glob: an expansion's own
        // characters are never patterns.
        fields
            .last_mut()
            .expect("never empty")
            .push_str(&escape_quoted(value), false);
        return;
    }

    let mut first = true;
    for piece in value.split(|c| separators.contains(c)) {
        if !first {
            fields.push(Builder::default());
        }
        // An unquoted expansion's own text does not glob either, but it does
        // split — which is exactly the `rm $file` trap.
        fields
            .last_mut()
            .expect("never empty")
            .push_str(&escape_quoted(piece), false);
        first = false;
    }
}

fn eval_arith(src: &str, env: &mut dyn ShellEnv) -> Result<String, ExpandError> {
    // Arithmetic reads and writes shell variables, so bridge the two.
    struct Bridge<'a> {
        env: &'a mut dyn ShellEnv,
        touched: BTreeMap<String, i64>,
    }
    impl arith::ArithVars for Bridge<'_> {
        fn get_num(&self, name: &str) -> i64 {
            self.env
                .get_var(name)
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(0)
        }
        fn set_num(&mut self, name: &str, value: i64) {
            self.touched.insert(name.to_string(), value);
        }
    }

    let mut bridge = Bridge {
        env,
        touched: BTreeMap::new(),
    };
    let value = arith::eval(src, &mut bridge).map_err(|e| ExpandError(e.to_string()))?;
    let touched = bridge.touched;
    for (k, v) in touched {
        env.set_var(&k, &v.to_string());
    }
    Ok(value.to_string())
}

/// Read a parameter, including the special ones.
fn param_value(name: &str, env: &dyn ShellEnv) -> Option<String> {
    match name {
        "?" => Some(env.last_status().to_string()),
        "$" => Some(env.shell_pid().to_string()),
        "#" => Some(env.positionals().len().to_string()),
        "0" => Some(env.shell_name()),
        "@" | "*" => Some(env.positionals().join(" ")),
        "-" => Some(String::new()),
        "!" => env.get_var("!"),
        n if n.chars().all(|c| c.is_ascii_digit()) => {
            let i: usize = n.parse().unwrap_or(0);
            env.positional(i)
        }
        n => env.get_var(n),
    }
}

#[allow(clippy::too_many_arguments)]
fn expand_param(
    name: &str,
    modifier: Option<&ParamModifier>,
    quoted: bool,
    index: Option<&str>,
    env: &mut dyn ShellEnv,
    fields: &mut Vec<Builder>,
    split: bool,
    separators: &str,
) -> Result<bool, ExpandError> {
    // Arrays. `${arr[@]}` behaves like `"$@"` — one field per element — and
    // `${arr[1]}` is a single element. A bare `$arr` is element 0, as in bash.
    if let Some(sub) = index {
        let items = env.get_array(name).unwrap_or_default();
        match sub {
            "@" | "*" => {
                if matches!(modifier, Some(ParamModifier::Length)) {
                    // `${#arr[@]}` is the element count, not a string length.
                    push_expansion(fields, &items.len().to_string(), quoted, split, separators);
                    return Ok(true);
                }
                if sub == "*" || quoted && sub == "*" {
                    let sep = separators.chars().next().unwrap_or(' ').to_string();
                    let joined = items.join(&sep);
                    push_expansion(fields, &joined, quoted, split, separators);
                    return Ok(!items.is_empty() || quoted);
                }
                let mut first = true;
                for item in &items {
                    if !first {
                        fields.push(Builder::default());
                    }
                    if quoted {
                        fields
                            .last_mut()
                            .expect("never empty")
                            .push_str(&escape_quoted(item), false);
                    } else {
                        push_expansion(fields, item, false, split, separators);
                    }
                    first = false;
                }
                return Ok(!items.is_empty());
            }
            _ => {
                // A numeric or computed subscript. Out of range is empty, not
                // an error — same as an unset variable.
                let i = sub.trim().parse::<usize>().unwrap_or(0);
                let value = items.get(i).cloned().unwrap_or_default();
                let value = if matches!(modifier, Some(ParamModifier::Length)) {
                    value.chars().count().to_string()
                } else {
                    value
                };
                let present = quoted || !value.is_empty();
                push_expansion(fields, &value, quoted, split, separators);
                return Ok(present);
            }
        }
    }
    // A bare `$arr` on an array is its first element, which is what bash does
    // and what trips people up — worth matching rather than inventing.
    if modifier.is_none() {
        if let Some(items) = env.get_array(name) {
            let value = items.first().cloned().unwrap_or_default();
            let present = quoted || !value.is_empty();
            push_expansion(fields, &value, quoted, split, separators);
            return Ok(present);
        }
    }

    // `"$@"` is the one expansion that becomes several arguments regardless of
    // quoting — the only way to forward arguments without re-splitting them.
    if (name == "@") && modifier.is_none() {
        let args = env.positionals();
        if quoted {
            let mut first = true;
            for a in &args {
                if !first {
                    fields.push(Builder::default());
                }
                fields
                    .last_mut()
                    .expect("never empty")
                    .push_str(&escape_quoted(a), false);
                first = false;
            }
            return Ok(!args.is_empty());
        }
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                fields.push(Builder::default());
            }
            push_expansion(fields, a, false, split, separators);
        }
        return Ok(!args.is_empty());
    }

    // `"$*"` joins with the first character of IFS.
    if name == "*" && modifier.is_none() {
        let sep = separators.chars().next().unwrap_or(' ').to_string();
        let joined = env.positionals().join(&sep);
        let present = !joined.is_empty();
        push_expansion(fields, &joined, quoted, split, separators);
        return Ok(present || quoted);
    }

    let raw = param_value(name, env);
    let value = match modifier {
        None => raw.unwrap_or_default(),
        Some(ParamModifier::Length) => raw
            .as_deref()
            .unwrap_or("")
            .chars()
            .count()
            .to_string(),
        Some(ParamModifier::DefaultIfUnset(w)) => match raw {
            Some(v) => v,
            // Unset only: an empty-but-set variable keeps its empty value.
            None => expand_parts_to_string(w, env)?,
        },
        Some(ParamModifier::DefaultIfEmpty(w)) => match raw {
            Some(v) if !v.is_empty() => v,
            _ => expand_parts_to_string(w, env)?,
        },
        Some(ParamModifier::AssignIfEmpty(w)) => match raw {
            Some(v) if !v.is_empty() => v,
            _ => {
                let v = expand_parts_to_string(w, env)?;
                env.set_var(name, &v);
                v
            }
        },
        Some(ParamModifier::AlternateIfSet(w)) => match raw {
            Some(v) if !v.is_empty() => expand_parts_to_string(w, env)?,
            _ => String::new(),
        },
        Some(ParamModifier::ErrorIfEmpty(w)) => match raw {
            Some(v) if !v.is_empty() => v,
            _ => {
                let msg = expand_parts_to_string(w, env)?;
                return Err(ExpandError(if msg.is_empty() {
                    format!("{name}: parameter null or not set")
                } else {
                    format!("{name}: {msg}")
                }));
            }
        },
        Some(ParamModifier::StripPrefix { pattern: pat, longest }) => {
            let p = expand_parts_to_pattern(pat, env)?;
            pattern::strip_prefix(raw.as_deref().unwrap_or(""), &p, *longest)
        }
        Some(ParamModifier::StripSuffix { pattern: pat, longest }) => {
            let p = expand_parts_to_pattern(pat, env)?;
            pattern::strip_suffix(raw.as_deref().unwrap_or(""), &p, *longest)
        }
    };

    // A quoted expansion always produces a field, even an empty one.
    let present = quoted || !value.is_empty();
    push_expansion(fields, &value, quoted, split, separators);
    Ok(present)
}

fn expand_parts_to_string(parts: &[Part], env: &mut dyn ShellEnv) -> Result<String, ExpandError> {
    expand_to_string(&Word(parts.to_vec()), env)
}

fn expand_parts_to_pattern(parts: &[Part], env: &mut dyn ShellEnv) -> Result<String, ExpandError> {
    expand_pattern(&Word(parts.to_vec()), env)
}

/// Expand a pathname pattern against the filesystem.
///
/// Component by component, so `src/*/mod.rs` works. Results are sorted, which
/// is what a shell guarantees and what makes a build reproducible.
fn glob_paths(pattern_text: &str, env: &dyn ShellEnv) -> Vec<String> {
    let cleaned = pattern_text;
    // `starts_with('/')` is false for `C:\foo`, so a Windows absolute pattern
    // was treated as relative and resolved against the cwd. `Path::is_absolute`
    // knows the platform's rule.
    let absolute = Path::new(cleaned).is_absolute();
    // Both separators, because a Windows user writes either.
    let components: Vec<&str> = cleaned
        .split(['/', '\\'])
        .filter(|c| !c.is_empty())
        .collect();
    if components.is_empty() {
        return Vec::new();
    }

    let base = if absolute {
        // The root of *this* pattern: `/` on unix, `C:\` on Windows.
        Path::new(cleaned)
            .ancestors()
            .last()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"))
    } else {
        env.cwd()
    };
    let mut current: Vec<PathBuf> = vec![base];

    for (depth, comp) in components.iter().enumerate() {
        let is_last = depth + 1 == components.len();
        let unescaped = unescape(comp);
        let mut next: Vec<PathBuf> = Vec::new();

        if !has_live_metacharacters(comp) {
            // A literal component: just descend.
            for dir in &current {
                let candidate = dir.join(&unescaped);
                if candidate.exists() || !is_last {
                    next.push(candidate);
                }
            }
            current = next;
            continue;
        }

        // The matcher gets the escaped form: a quoted `*` has to stay literal.
        let component_pattern = marker_to_pattern(comp);
        for dir in &current {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut here: Vec<PathBuf> = Vec::new();
            for e in entries.filter_map(Result::ok) {
                let name = e.file_name().to_string_lossy().into_owned();
                if pattern::matches(&component_pattern, &name, true) {
                    here.push(e.path());
                }
            }
            // Sorted per directory, so the overall order is stable.
            here.sort();
            next.extend(here);
        }
        current = next;
        if current.is_empty() {
            return Vec::new();
        }
    }

    let cwd = env.cwd();
    current
        .into_iter()
        .filter(|p| p.exists())
        .map(|p| {
            // Relative patterns produce relative results.
            if absolute {
                p.to_string_lossy().into_owned()
            } else {
                p.strip_prefix(&cwd)
                    .map(|r| r.to_string_lossy().into_owned())
                    .unwrap_or_else(|_| p.to_string_lossy().into_owned())
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::terminal::shell::parser;

    /// A scripted environment, so every rule below is tested without a real
    /// shell, a real filesystem or a real process.
    #[derive(Default)]
    struct TestEnv {
        vars: BTreeMap<String, String>,
        arrays: BTreeMap<String, Vec<String>>,
        args: Vec<String>,
        status: i32,
        home: Option<PathBuf>,
        cwd: PathBuf,
        /// Command substitution answers, keyed by the source text.
        captures: BTreeMap<String, String>,
        pub captured: Vec<String>,
    }

    impl TestEnv {
        fn new() -> Self {
            Self {
                cwd: PathBuf::from("/work"),
                home: Some(PathBuf::from("/home/u")),
                ..Default::default()
            }
        }
        fn var(mut self, k: &str, v: &str) -> Self {
            self.vars.insert(k.into(), v.into());
            self
        }
        fn args(mut self, a: &[&str]) -> Self {
            self.args = a.iter().map(|s| s.to_string()).collect();
            self
        }
        fn capture_as(mut self, src: &str, out: &str) -> Self {
            self.captures.insert(src.into(), out.into());
            self
        }
    }

    impl ShellEnv for TestEnv {
        fn get_var(&self, name: &str) -> Option<String> {
            self.vars.get(name).cloned()
        }
        fn set_var(&mut self, name: &str, value: &str) {
            self.vars.insert(name.into(), value.into());
        }
        fn positional(&self, index: usize) -> Option<String> {
            self.args.get(index.checked_sub(1)?).cloned()
        }
        fn positionals(&self) -> Vec<String> {
            self.args.clone()
        }
        fn last_status(&self) -> i32 {
            self.status
        }
        fn shell_pid(&self) -> u32 {
            4242
        }
        fn shell_name(&self) -> String {
            "vrsh".into()
        }
        fn home_dir(&self, user: Option<&str>) -> Option<PathBuf> {
            match user {
                None => self.home.clone(),
                Some("alice") => Some(PathBuf::from("/home/alice")),
                Some(_) => None,
            }
        }
        fn cwd(&self) -> PathBuf {
            self.cwd.clone()
        }
        fn get_array(&self, name: &str) -> Option<Vec<String>> {
            self.arrays.get(name).cloned()
        }
        fn substitute_process(&mut self, src: &str, _reading: bool) -> Result<String, String> {
            // The test env answers with a path-shaped string; the real one
            // writes a temp file.
            self.captured.push(format!("<({src})"));
            Ok(format!("/tmp/psub-{src}"))
        }
        fn capture(&mut self, src: &str) -> Result<String, String> {
            self.captured.push(src.to_string());
            self.captures
                .get(src)
                .cloned()
                .ok_or_else(|| format!("no scripted output for {src:?}"))
        }
    }

    /// Expand the arguments of a one-command input.
    fn args_of(src: &str, env: &mut TestEnv) -> Vec<String> {
        let list = parser::parse_str(src).expect("parses");
        let cmd = &list.items[0].0.first.commands[0];
        let words = match cmd {
            parser::Command::Simple(s) => s.words.clone(),
            other => panic!("{other:?}"),
        };
        let mut out = Vec::new();
        for w in &words {
            out.extend(expand_word(w, env).unwrap_or_else(|e| panic!("{src:?}: {e}")));
        }
        out
    }

    #[test]
    fn plain_words_pass_through() {
        let mut env = TestEnv::new();
        assert_eq!(args_of("ls -la /tmp", &mut env), ["ls", "-la", "/tmp"]);
    }

    #[test]
    fn a_variable_expands() {
        let mut env = TestEnv::new().var("NAME", "world");
        assert_eq!(args_of("echo $NAME", &mut env), ["echo", "world"]);
        assert_eq!(args_of("echo ${NAME}", &mut env), ["echo", "world"]);
        assert_eq!(args_of("echo pre${NAME}post", &mut env), ["echo", "preworldpost"]);
    }

    #[test]
    fn an_unquoted_expansion_splits_but_a_quoted_one_does_not() {
        // The difference between `rm $file` destroying two files and
        // `rm "$file"` removing the one you meant.
        let mut env = TestEnv::new().var("file", "my document.txt");
        assert_eq!(
            args_of("rm $file", &mut env),
            ["rm", "my", "document.txt"],
            "unquoted splits on IFS"
        );
        assert_eq!(
            args_of(r#"rm "$file""#, &mut env),
            ["rm", "my document.txt"],
            "quoted stays one argument"
        );
    }

    #[test]
    fn an_empty_unquoted_expansion_produces_no_argument() {
        // `cmd $empty` passes zero arguments; `cmd "$empty"` passes one empty
        // argument. The difference is argc.
        let mut env = TestEnv::new().var("empty", "");
        assert_eq!(args_of("cmd $empty", &mut env), ["cmd"]);
        assert_eq!(args_of("cmd $undefined", &mut env), ["cmd"]);
        assert_eq!(args_of(r#"cmd "$empty""#, &mut env), ["cmd", ""]);
        assert_eq!(args_of(r#"cmd "$undefined""#, &mut env), ["cmd", ""]);
    }

    #[test]
    fn at_expands_to_one_argument_per_parameter() {
        // `"$@"` is the only way to forward arguments without re-splitting.
        let mut env = TestEnv::new().args(&["one", "two words", "three"]);
        assert_eq!(
            args_of(r#"cmd "$@""#, &mut env),
            ["cmd", "one", "two words", "three"]
        );
        // Unquoted, each parameter is then split again.
        assert_eq!(
            args_of("cmd $@", &mut env),
            ["cmd", "one", "two", "words", "three"]
        );
        // No parameters means no arguments at all.
        let mut empty = TestEnv::new();
        assert_eq!(args_of(r#"cmd "$@""#, &mut empty), ["cmd"]);
    }

    #[test]
    fn star_joins_with_the_first_character_of_ifs() {
        let mut env = TestEnv::new().args(&["a", "b", "c"]);
        assert_eq!(args_of(r#"cmd "$*""#, &mut env), ["cmd", "a b c"]);

        let mut env = TestEnv::new().args(&["a", "b"]).var("IFS", ":");
        assert_eq!(args_of(r#"cmd "$*""#, &mut env), ["cmd", "a:b"]);
    }

    #[test]
    fn positional_and_special_parameters() {
        let mut env = TestEnv::new().args(&["first", "second"]);
        env.status = 3;
        assert_eq!(args_of("echo $1 $2", &mut env), ["echo", "first", "second"]);
        assert_eq!(args_of("echo $#", &mut env), ["echo", "2"]);
        assert_eq!(args_of("echo $?", &mut env), ["echo", "3"]);
        assert_eq!(args_of("echo $$", &mut env), ["echo", "4242"]);
        assert_eq!(args_of("echo $0", &mut env), ["echo", "vrsh"]);
        // A parameter past the end is empty, not an error.
        assert_eq!(args_of("echo $9", &mut env), ["echo"]);
    }

    #[test]
    fn default_and_alternate_modifiers() {
        let mut env = TestEnv::new().var("set", "v").var("empty", "");
        assert_eq!(args_of("echo ${set:-d}", &mut env), ["echo", "v"]);
        assert_eq!(args_of("echo ${empty:-d}", &mut env), ["echo", "d"]);
        assert_eq!(args_of("echo ${unset:-d}", &mut env), ["echo", "d"]);
        // `:-` tests empty-or-unset; `-` tests unset only.
        assert_eq!(args_of("echo ${empty-d}", &mut env), ["echo"]);
        assert_eq!(args_of("echo ${unset-d}", &mut env), ["echo", "d"]);
        // `:+` is the mirror image.
        assert_eq!(args_of("echo ${set:+yes}", &mut env), ["echo", "yes"]);
        assert_eq!(args_of("echo ${empty:+yes}", &mut env), ["echo"]);
    }

    #[test]
    fn assign_if_empty_actually_assigns() {
        let mut env = TestEnv::new();
        assert_eq!(args_of("echo ${name:=default}", &mut env), ["echo", "default"]);
        assert_eq!(env.get_var("name").as_deref(), Some("default"));
        // A second expansion now sees the assigned value.
        assert_eq!(args_of("echo ${name:=other}", &mut env), ["echo", "default"]);
    }

    #[test]
    fn error_if_empty_reports_the_message() {
        let mut env = TestEnv::new();
        let list = parser::parse_str("echo ${missing:?must be set}").unwrap();
        let w = match &list.items[0].0.first.commands[0] {
            parser::Command::Simple(s) => s.words[1].clone(),
            other => panic!("{other:?}"),
        };
        let err = expand_word(&w, &mut env).unwrap_err();
        assert!(err.0.contains("must be set"), "{err}");
    }

    #[test]
    fn length_and_strip_modifiers() {
        let mut env = TestEnv::new()
            .var("path", "/a/b/c.tar.gz")
            .var("word", "héllo");
        assert_eq!(args_of("echo ${#word}", &mut env), ["echo", "5"], "chars, not bytes");
        assert_eq!(args_of("echo ${path##*/}", &mut env), ["echo", "c.tar.gz"]);
        assert_eq!(args_of("echo ${path#*/}", &mut env), ["echo", "a/b/c.tar.gz"]);
        assert_eq!(args_of("echo ${path%.*}", &mut env), ["echo", "/a/b/c.tar"]);
        assert_eq!(args_of("echo ${path%%.*}", &mut env), ["echo", "/a/b/c"]);
    }

    #[test]
    fn command_substitution_trims_trailing_newlines() {
        // Otherwise every `x=$(pwd)` ends with a newline.
        let mut env = TestEnv::new().capture_as("pwd", "/work\n\n");
        assert_eq!(args_of("echo $(pwd)", &mut env), ["echo", "/work"]);
        // Interior newlines split when unquoted, and survive when quoted.
        let mut env = TestEnv::new().capture_as("ls", "a\nb\n");
        assert_eq!(args_of("echo $(ls)", &mut env), ["echo", "a", "b"]);
        assert_eq!(args_of(r#"echo "$(ls)""#, &mut env), ["echo", "a\nb"]);
    }

    #[test]
    fn arithmetic_expands_and_can_assign() {
        let mut env = TestEnv::new().var("i", "41");
        assert_eq!(args_of("echo $((i + 1))", &mut env), ["echo", "42"]);
        assert_eq!(args_of("echo $((i = 7))", &mut env), ["echo", "7"]);
        assert_eq!(env.get_var("i").as_deref(), Some("7"), "written back");
    }

    #[test]
    fn tilde_expands_only_where_it_means_home() {
        let mut env = TestEnv::new();
        assert_eq!(args_of("cd ~", &mut env), ["cd", "/home/u"]);
        assert_eq!(args_of("ls ~/src", &mut env), ["ls", "/home/u/src"]);
        assert_eq!(args_of("ls ~alice/d", &mut env), ["ls", "/home/alice/d"]);
        // An unknown user stays literal rather than becoming an empty path,
        // which would turn `ls ~nobody/etc` into `ls /etc`.
        assert_eq!(args_of("ls ~nobody/x", &mut env), ["ls", "~nobody/x"]);
        // Quoted, it is not a home directory at all.
        assert_eq!(args_of(r#"echo "~""#, &mut env), ["echo", "~"]);
    }

    #[test]
    fn an_expansion_result_is_never_itself_a_pattern() {
        // `x='*'; echo $x` prints `*`, not every file — the expansion's own
        // characters do not glob. This is the trap that makes naive shells
        // delete things.
        let mut env = TestEnv::new().var("x", "*");
        assert_eq!(args_of("echo $x", &mut env), ["echo", "*"]);
    }

    #[test]
    fn a_quoted_pattern_does_not_glob() {
        let mut env = TestEnv::new();
        // Nothing on the filesystem is consulted: the word is quoted, so it is
        // literal by construction.
        assert_eq!(args_of(r#"ls "*.rs""#, &mut env), ["ls", "*.rs"]);
        assert_eq!(args_of("ls '*.rs'", &mut env), ["ls", "*.rs"]);
        assert_eq!(args_of(r"ls \*.rs", &mut env), ["ls", "*.rs"]);
    }

    #[test]
    fn a_partly_quoted_word_still_globs_on_its_unquoted_half() {
        // The quoted run has to end where the quoting ends. A single `Part::Lit`
        // covering `a` + `*` would mark the `*` quoted and kill the glob.
        let dir = std::env::temp_dir().join(format!("vrsh-glob3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a.rs", "ab.rs", "b.rs"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        let mut env = TestEnv::new();
        env.cwd = dir.clone();

        assert_eq!(args_of("ls 'a'*", &mut env), ["ls", "a.rs", "ab.rs"]);
        assert_eq!(args_of(r"ls \a*", &mut env), ["ls", "a.rs", "ab.rs"]);
        // And the other way round: quoting the metacharacter still disables it.
        assert_eq!(args_of("ls a'*'", &mut env), ["ls", "a*"]);
        // An empty single-quoted word survives as an empty argument.
        assert_eq!(args_of("ls ''", &mut env), ["ls", ""]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unmatched_pattern_is_left_as_written() {
        // POSIX: the command sees `*.nonexistent` and reports its own error,
        // rather than being called with no arguments at all.
        let mut env = TestEnv::new();
        env.cwd = std::env::temp_dir();
        assert_eq!(
            args_of("ls *.definitely-no-such-extension", &mut env),
            ["ls", "*.definitely-no-such-extension"]
        );
    }

    #[test]
    fn globbing_finds_real_files_in_sorted_order() {
        let dir = std::env::temp_dir().join(format!("vrsh-glob-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["b.rs", "a.rs", "c.txt", ".hidden.rs"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        let mut env = TestEnv::new();
        env.cwd = dir.clone();

        // Sorted, so a build is reproducible.
        assert_eq!(args_of("ls *.rs", &mut env), ["ls", "a.rs", "b.rs"]);
        // A leading dot needs an explicit dot — why `rm *` spares dotfiles.
        assert!(!args_of("ls *", &mut env).contains(&".hidden.rs".to_string()));
        assert!(args_of("ls .*", &mut env).contains(&".hidden.rs".to_string()));
        // `?` matches exactly one character.
        assert_eq!(args_of("ls ?.txt", &mut env), ["ls", "c.txt"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn globbing_walks_directories() {
        let root = std::env::temp_dir().join(format!("vrsh-glob2-{}", std::process::id()));
        std::fs::create_dir_all(root.join("one")).unwrap();
        std::fs::create_dir_all(root.join("two")).unwrap();
        std::fs::write(root.join("one").join("mod.rs"), "x").unwrap();
        std::fs::write(root.join("two").join("mod.rs"), "x").unwrap();
        let mut env = TestEnv::new();
        env.cwd = root.clone();

        let got = args_of("ls */mod.rs", &mut env);
        assert_eq!(got, ["ls", "one/mod.rs", "two/mod.rs"]);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn adjacent_parts_concatenate_into_one_argument() {
        let mut env = TestEnv::new().var("dir", "/opt").var("name", "app");
        assert_eq!(args_of(r#"echo $dir/$name.log"#, &mut env), ["echo", "/opt/app.log"]);
        assert_eq!(args_of(r#"echo "$dir"/"$name""#, &mut env), ["echo", "/opt/app"]);
    }

    #[test]
    fn a_custom_ifs_changes_splitting() {
        let mut env = TestEnv::new().var("list", "a:b:c").var("IFS", ":");
        assert_eq!(args_of("echo $list", &mut env), ["echo", "a", "b", "c"]);
        // An empty IFS disables splitting entirely.
        let mut env = TestEnv::new().var("list", "a b c").var("IFS", "");
        assert_eq!(args_of("echo $list", &mut env), ["echo", "a b c"]);
    }

    #[test]
    fn splitting_never_produces_empty_fields() {
        let mut env = TestEnv::new().var("spaced", "  a   b  ");
        assert_eq!(args_of("echo $spaced", &mut env), ["echo", "a", "b"]);
    }

    #[test]
    fn expand_to_string_never_splits_or_globs() {
        // Used for assignment values and redirection targets, where splitting
        // would be wrong: `x=a b` is not two words.
        let mut env = TestEnv::new().var("v", "a b");
        let list = parser::parse_str("cmd > $v").unwrap();
        let target = match &list.items[0].0.first.commands[0] {
            parser::Command::Simple(s) => match &s.redirects[0] {
                crate::domain::terminal::shell::lexer::Redirect::Out { target, .. } => {
                    target.clone()
                }
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        };
        assert_eq!(expand_to_string(&target, &mut env).unwrap(), "a b");
    }
}

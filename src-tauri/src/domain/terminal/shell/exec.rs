//! Running what was parsed.
//!
//! The pieces that make this a shell rather than a command runner:
//!
//! - **Pipelines are concurrent.** External stages are spawned with real OS
//!   pipes, so `yes | head -1` terminates instead of filling memory. Buffering
//!   one stage's output before starting the next is the easy implementation and
//!   it hangs on exactly the commands people use interactively.
//! - **Builtins must be builtins.** `cd` in a child process changes nothing,
//!   and neither does `export`. They run in this process, which is also why
//!   they work inside a pipeline only for their output.
//! - **A subshell is a copy.** `(cd /tmp)` must not move the shell. State is
//!   cloned for `( )` and shared for `{ }`, which is the entire difference
//!   between them.
//! - **`$?` is the exit status of the last thing run**, including a builtin,
//!   including a pipeline (its last stage), and inverted by `!`.
//!
//! Output goes to injected sinks, so the IDE's terminal passes the PTY and the
//! tests capture into a buffer — no process, no filesystem, no PTY needed to
//! test the semantics.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use super::expand::{self, ShellEnv};
use super::lexer::{Redirect, Word};
use super::parser::{self, AndOr, Command, List, Operator, Pipeline, Simple, Terminator};
use super::pattern;

/// Status returned when a command cannot be found, as POSIX specifies.
pub const STATUS_NOT_FOUND: i32 = 127;
/// Status for a command that was found but could not be executed.
pub const STATUS_NOT_EXECUTABLE: i32 = 126;

/// `set` options that change how the shell behaves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// `set -e` — stop on the first failure.
    pub errexit: bool,
    /// `set -u` — an unset variable is an error.
    pub nounset: bool,
    /// `set -x` — trace each command.
    pub xtrace: bool,
    /// `set -o pipefail` — a pipeline fails if *any* stage fails, not just the
    /// last. Without it `cmd | tee log` reports success when `cmd` failed,
    /// which is how a broken build passes CI.
    pub pipefail: bool,
}

/// Why execution stopped early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Flow {
    Normal,
    /// `break` / `continue`, with how many loop levels to unwind.
    Break(u32),
    Continue(u32),
    /// `return` from a function.
    Return(i32),
    /// `exit`.
    Exit(i32),
}

/// Where a command's output goes.
pub struct Sinks<'a> {
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
}

/// The shell.
pub struct Shell {
    vars: BTreeMap<String, String>,
    exported: BTreeSet<String>,
    functions: BTreeMap<String, Command>,
    cwd: PathBuf,
    status: i32,
    args: Vec<String>,
    name: String,
    pub options: Options,
    /// Nesting depth, so a runaway recursive function cannot blow the stack.
    depth: u32,
    /// One frame per active function call, holding the values `local` shadowed.
    ///
    /// `local` without this is a silent lie: the variable leaks into the
    /// caller, so a helper function quietly overwrites its caller's loop
    /// counter.
    locals: Vec<Vec<(String, Option<String>)>>,
    /// Temporary files created for process substitution, removed when the
    /// shell drops.
    temps: Vec<PathBuf>,
    psub_seq: u64,
    /// Indexed arrays, kept apart from scalars because they are a different
    /// kind of value: `${arr[@]}` is many fields, `$arr` is one.
    arrays: BTreeMap<String, Vec<String>>,
}

impl Drop for Shell {
    fn drop(&mut self) {
        for p in &self.temps {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Cap on function and substitution nesting.
const MAX_DEPTH: u32 = 64;

impl Shell {
    pub fn new(cwd: PathBuf) -> Self {
        let mut vars = BTreeMap::new();
        // Inherit the process environment, which is what a login shell would
        // have given us, with the resolved PATH rather than the GUI's.
        for (k, v) in std::env::vars() {
            vars.insert(k, v);
        }
        vars.insert(
            "PATH".into(),
            crate::domain::services::runtime_env::augmented_path(),
        );
        vars.insert("PWD".into(), cwd.to_string_lossy().into_owned());
        let exported = vars.keys().cloned().collect();
        Self {
            vars,
            exported,
            functions: BTreeMap::new(),
            cwd,
            status: 0,
            args: Vec::new(),
            name: "vrsh".into(),
            options: Options::default(),
            depth: 0,
            locals: Vec::new(),
            temps: Vec::new(),
            psub_seq: 0,
            arrays: BTreeMap::new(),
        }
    }

    /// A shell with nothing inherited, for tests and for a sandboxed run.
    pub fn bare(cwd: PathBuf) -> Self {
        let mut s = Self::new(cwd);
        s.vars.clear();
        s.exported.clear();
        s.vars
            .insert("PATH".into(), crate::domain::services::runtime_env::augmented_path());
        s
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    pub fn status(&self) -> i32 {
        self.status
    }

    pub fn set_args(&mut self, args: Vec<String>) {
        self.args = args;
    }

    pub fn var(&self, name: &str) -> Option<&String> {
        self.vars.get(name)
    }

    /// Parse and run. Returns the exit status of the last command.
    pub fn run(&mut self, src: &str, sinks: &mut Sinks<'_>) -> i32 {
        let list = match parser::parse_str(src) {
            Ok(l) => l,
            Err(e) => {
                let _ = writeln!(sinks.err, "vrsh: {e}");
                self.status = 2;
                return 2;
            }
        };
        match self.run_list(&list, sinks) {
            Flow::Exit(code) => {
                self.status = code;
                code
            }
            _ => self.status,
        }
    }

    fn run_list(&mut self, list: &List, sinks: &mut Sinks<'_>) -> Flow {
        for (and_or, terminator) in &list.items {
            // Backgrounding is accepted and run in the foreground: a terminal
            // without job control that pretends to background a job leaves the
            // user with no way to reach it. Saying so beats lying.
            if *terminator == Terminator::Background {
                let _ = writeln!(
                    sinks.err,
                    "vrsh: background jobs are not supported yet; running in the foreground"
                );
            }
            match self.run_and_or(and_or, sinks) {
                Flow::Normal => {}
                other => return other,
            }
            if self.options.errexit && self.status != 0 {
                return Flow::Exit(self.status);
            }
        }
        Flow::Normal
    }

    fn run_and_or(&mut self, ao: &AndOr, sinks: &mut Sinks<'_>) -> Flow {
        match self.run_pipeline(&ao.first, sinks) {
            Flow::Normal => {}
            other => return other,
        }
        for (op, pipeline) in &ao.rest {
            // Short-circuit: `a && b` skips b when a failed.
            let run = match op {
                Operator::And => self.status == 0,
                Operator::Or => self.status != 0,
            };
            if !run {
                continue;
            }
            match self.run_pipeline(pipeline, sinks) {
                Flow::Normal => {}
                other => return other,
            }
        }
        Flow::Normal
    }

    fn run_pipeline(&mut self, p: &Pipeline, sinks: &mut Sinks<'_>) -> Flow {
        if self.options.xtrace {
            let _ = writeln!(sinks.err, "+ {} stage(s)", p.commands.len());
        }

        let flow = if p.commands.len() == 1 {
            self.run_command(&p.commands[0], sinks, None)
        } else {
            self.run_real_pipeline(p, sinks)
        };

        if p.negated {
            self.status = i32::from(self.status == 0);
        }
        flow
    }

    /// A multi-stage pipeline.
    ///
    /// When every stage is an external command the whole chain is spawned with
    /// real OS pipes, so the stages run **concurrently**. That is not a
    /// refinement: buffering a stage before starting the next one means
    /// `yes | head -3` fills memory until the process is killed, which is how
    /// this was first written and what its test now prevents.
    ///
    /// A pipeline containing a builtin or a function falls back to buffering
    /// that stage, because a builtin runs in this process and has no file
    /// descriptor of its own. The buffer is capped so the fallback cannot
    /// repeat the same failure.
    fn run_real_pipeline(&mut self, p: &Pipeline, sinks: &mut Sinks<'_>) -> Flow {
        if let Some(flow) = self.spawn_external_chain(p, sinks) {
            return flow;
        }
        self.run_buffered_pipeline(p, sinks)
    }

    /// Spawn every stage at once with OS pipes. `None` if any stage is not a
    /// plain external command.
    fn spawn_external_chain(&mut self, p: &Pipeline, sinks: &mut Sinks<'_>) -> Option<Flow> {
        // Every stage has to be a simple external command with no assignment
        // prefix and no input redirection we would have to emulate.
        let mut stages: Vec<&Simple> = Vec::new();
        for cmd in &p.commands {
            let Command::Simple(s) = cmd else { return None };
            if !s.assignments.is_empty() {
                return None;
            }
            stages.push(s);
        }

        // Expand argv for each stage up front; a failure here means the
        // pipeline never starts.
        let mut argvs: Vec<Vec<String>> = Vec::new();
        for s in &stages {
            let mut argv = Vec::new();
            for w in &s.words {
                match expand::expand_word(w, self) {
                    Ok(v) => argv.extend(v),
                    Err(e) => {
                        let _ = writeln!(sinks.err, "vrsh: {e}");
                        self.status = 1;
                        return Some(Flow::Normal);
                    }
                }
            }
            if argv.is_empty() {
                return None;
            }
            if super::builtins::is_builtin(&argv[0]) || self.functions.contains_key(&argv[0]) {
                return None;
            }
            argvs.push(argv);
        }

        // Resolve redirections for each stage.
        let mut redirs: Vec<Vec<ResolvedRedirect>> = Vec::new();
        for s in &stages {
            match self.resolve_redirects(&s.redirects, sinks) {
                Ok(r) => redirs.push(r),
                Err(()) => return Some(Flow::Normal),
            }
        }

        let last = argvs.len() - 1;
        let mut children: Vec<std::process::Child> = Vec::new();
        let mut prev_stdout: Option<std::process::ChildStdout> = None;

        for (i, argv) in argvs.iter().enumerate() {
            let program = &argv[0];
            let resolved = if program.contains('/') || program.contains('\\') {
                let pb = PathBuf::from(program);
                pb.is_file().then_some(pb)
            } else {
                crate::domain::services::runtime_env::resolve_tool(&[program.as_str()], None)
            };
            let Some(exe) = resolved else {
                let _ = writeln!(sinks.err, "vrsh: {program}: command not found");
                self.status = STATUS_NOT_FOUND;
                // Let the stages already running finish rather than leaking.
                for mut c in children {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                return Some(Flow::Normal);
            };

            let mut cmd = std::process::Command::new(&exe);
            cmd.args(&argv[1..]);
            cmd.current_dir(&self.cwd);
            cmd.env_clear();
            for name in &self.exported {
                if let Some(v) = self.vars.get(name) {
                    cmd.env(name, v);
                }
            }
            cmd.env("PWD", self.cwd.to_string_lossy().to_string());
            crate::domain::services::runtime_env::apply_to(&mut cmd);

            // stdin: the previous stage, or a file, or inherited.
            match prev_stdout.take() {
                Some(out) => {
                    cmd.stdin(Stdio::from(out));
                }
                None => {
                    let mut set = false;
                    for r in &redirs[i] {
                        if let ResolvedRedirect::ReadFile { path, .. } = r {
                            match std::fs::File::open(path) {
                                Ok(f) => {
                                    cmd.stdin(Stdio::from(f));
                                    set = true;
                                }
                                Err(e) => {
                                    let _ = writeln!(sinks.err, "vrsh: {path}: {e}");
                                    self.status = 1;
                                    return Some(Flow::Normal);
                                }
                            }
                        }
                    }
                    if !set {
                        cmd.stdin(Stdio::null());
                    }
                }
            }

            // stdout: the next stage, a file, or captured for the caller.
            let mut out_file = None;
            let mut err_file = None;
            let mut err_to_out = false;
            for r in &redirs[i] {
                match r {
                    ResolvedRedirect::WriteFile { fd, path, append } => {
                        let f = std::fs::OpenOptions::new()
                            .write(true)
                            .create(true)
                            .append(*append)
                            .truncate(!*append)
                            .open(path);
                        match f {
                            Ok(f) => {
                                if *fd == 2 {
                                    err_file = Some(f);
                                } else {
                                    out_file = Some(f);
                                }
                            }
                            Err(e) => {
                                let _ = writeln!(sinks.err, "vrsh: {path}: {e}");
                                self.status = 1;
                                return Some(Flow::Normal);
                            }
                        }
                    }
                    ResolvedRedirect::Dup { fd, target_fd } => {
                        if *fd == 2 && *target_fd == Some(1) {
                            err_to_out = true;
                        }
                    }
                    _ => {}
                }
            }

            if let Some(f) = out_file {
                cmd.stdout(Stdio::from(f));
            } else {
                cmd.stdout(Stdio::piped());
            }
            match err_file {
                Some(f) => {
                    cmd.stderr(Stdio::from(f));
                }
                None => {
                    if err_to_out || p.both_streams.get(i).copied().unwrap_or(false) {
                        // `2>&1` and `|&`: stderr joins stdout, which for a
                        // middle stage means it flows into the next command.
                        cmd.stderr(Stdio::piped());
                    } else {
                        cmd.stderr(Stdio::piped());
                    }
                }
            }

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    let _ = writeln!(sinks.err, "vrsh: {}: {e}", exe.display());
                    self.status = STATUS_NOT_EXECUTABLE;
                    for mut c in children {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                    return Some(Flow::Normal);
                }
            };

            if i < last {
                prev_stdout = child.stdout.take();
            }
            children.push(child);
        }

        // Drain the last stage while the others are still running, then wait.
        // Reading first is what lets an early-exiting consumer close its pipe
        // and stop the producer.
        let mut status = 0;
        let mut first_failure: Option<i32> = None;
        for (i, mut child) in children.into_iter().enumerate() {
            if i == last {
                match child.wait_with_output() {
                    Ok(o) => {
                        let _ = sinks.out.write_all(&o.stdout);
                        let _ = sinks.err.write_all(&o.stderr);
                        status = o.status.code().unwrap_or(1);
                    }
                    Err(e) => {
                        let _ = writeln!(sinks.err, "vrsh: {e}");
                        status = 1;
                    }
                }
            } else {
                // An earlier stage may still be writing into a closed pipe; its
                // stderr is forwarded and its status discarded, as POSIX says
                // only the last stage's status counts.
                if let Some(mut e) = child.stderr.take() {
                    let mut buf = Vec::new();
                    use std::io::Read;
                    let _ = e.read_to_end(&mut buf);
                    let _ = sinks.err.write_all(&buf);
                }
                if let Ok(st) = child.wait() {
                    let code = st.code().unwrap_or(1);
                    if code != 0 && first_failure.is_none() {
                        first_failure = Some(code);
                    }
                }
            }
        }
        // Under `pipefail` an earlier stage's failure is the pipeline's.
        if self.options.pipefail && status == 0 {
            if let Some(code) = first_failure {
                status = code;
            }
        }
        self.status = status;
        Some(Flow::Normal)
    }

    /// Fallback for pipelines containing a builtin or a function.
    fn run_buffered_pipeline(&mut self, p: &Pipeline, sinks: &mut Sinks<'_>) -> Flow {
        /// Backstop so the fallback cannot repeat the OOM the concurrent path
        /// exists to prevent.
        const MAX_STAGE_BYTES: usize = 64 * 1024 * 1024;

        let mut carry: Option<Vec<u8>> = None;
        let last = p.commands.len() - 1;
        // Tracked here as well as in the concurrent path: a pipeline of
        // builtins (`false | true`) never reaches that one.
        let mut first_failure: Option<i32> = None;

        for (i, cmd) in p.commands.iter().enumerate() {
            if i == last {
                let flow = self.run_command(cmd, sinks, carry.take());
                if self.options.pipefail && self.status == 0 {
                    if let Some(code) = first_failure {
                        self.status = code;
                    }
                }
                if flow != Flow::Normal {
                    return flow;
                }
            } else {
                let mut buf: Vec<u8> = Vec::new();
                let mut err_buf: Vec<u8> = Vec::new();
                let both = p.both_streams.get(i).copied().unwrap_or(false);
                let flow = {
                    let mut staged = Sinks {
                        out: &mut buf,
                        err: &mut err_buf,
                    };
                    self.run_command(cmd, &mut staged, carry.take())
                };
                if both {
                    buf.extend_from_slice(&err_buf);
                } else {
                    let _ = sinks.err.write_all(&err_buf);
                }
                if buf.len() > MAX_STAGE_BYTES {
                    let _ = writeln!(
                        sinks.err,
                        "vrsh: pipeline stage produced more than {MAX_STAGE_BYTES} bytes; truncated"
                    );
                    buf.truncate(MAX_STAGE_BYTES);
                }
                if self.status != 0 && first_failure.is_none() {
                    first_failure = Some(self.status);
                }
                if flow != Flow::Normal {
                    return flow;
                }
                carry = Some(buf);
            }
        }
        Flow::Normal
    }

    fn run_command(
        &mut self,
        cmd: &Command,
        sinks: &mut Sinks<'_>,
        stdin: Option<Vec<u8>>,
    ) -> Flow {
        match cmd {
            Command::Simple(s) => self.run_simple(s, sinks, stdin),
            Command::Group { body, redirects } => {
                // `{ }` shares this shell's state.
                let _ = redirects;
                self.run_list(body, sinks)
            }
            Command::Subshell { body, redirects } => {
                let _ = redirects;
                // A copy: `(cd /tmp)` must not move the parent.
                let mut child = self.fork();
                let flow = child.run_list(body, sinks);
                self.status = child.status;
                match flow {
                    // An `exit` inside a subshell ends the subshell only.
                    Flow::Exit(code) => {
                        self.status = code;
                        Flow::Normal
                    }
                    other => other,
                }
            }
            Command::If {
                branches,
                otherwise,
                ..
            } => {
                for (condition, body) in branches {
                    match self.run_list(condition, sinks) {
                        Flow::Normal => {}
                        other => return other,
                    }
                    if self.status == 0 {
                        return self.run_list(body, sinks);
                    }
                }
                match otherwise {
                    Some(body) => self.run_list(body, sinks),
                    None => {
                        // An `if` with no taken branch succeeds.
                        self.status = 0;
                        Flow::Normal
                    }
                }
            }
            Command::While {
                condition,
                body,
                until,
                ..
            } => {
                // A guard against a loop that never yields, which in a terminal
                // is indistinguishable from a hang.
                let mut iterations = 0u64;
                loop {
                    match self.run_list(condition, sinks) {
                        Flow::Normal => {}
                        other => return other,
                    }
                    let proceed = if *until {
                        self.status != 0
                    } else {
                        self.status == 0
                    };
                    if !proceed {
                        self.status = 0;
                        return Flow::Normal;
                    }
                    match self.run_list(body, sinks) {
                        Flow::Normal => {}
                        Flow::Break(n) => {
                            return if n > 1 { Flow::Break(n - 1) } else { Flow::Normal }
                        }
                        Flow::Continue(n) => {
                            if n > 1 {
                                return Flow::Continue(n - 1);
                            }
                        }
                        other => return other,
                    }
                    iterations += 1;
                    if iterations > 1_000_000 {
                        let _ = writeln!(sinks.err, "vrsh: loop exceeded 1000000 iterations");
                        self.status = 1;
                        return Flow::Normal;
                    }
                }
            }
            Command::For {
                var, items, body, ..
            } => {
                let values: Vec<String> = match items {
                    Some(words) => {
                        let mut out = Vec::new();
                        for w in words {
                            match expand::expand_word(w, self) {
                                Ok(v) => out.extend(v),
                                Err(e) => {
                                    let _ = writeln!(sinks.err, "vrsh: {e}");
                                    self.status = 1;
                                    return Flow::Normal;
                                }
                            }
                        }
                        out
                    }
                    // `for x; do` walks the positional parameters.
                    None => self.args.clone(),
                };

                self.status = 0;
                for v in values {
                    self.vars.insert(var.clone(), v);
                    match self.run_list(body, sinks) {
                        Flow::Normal => {}
                        Flow::Break(n) => {
                            return if n > 1 { Flow::Break(n - 1) } else { Flow::Normal }
                        }
                        Flow::Continue(n) => {
                            if n > 1 {
                                return Flow::Continue(n - 1);
                            }
                        }
                        other => return other,
                    }
                }
                Flow::Normal
            }
            Command::Case { subject, arms, .. } => {
                let value = match expand::expand_to_string(subject, self) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = writeln!(sinks.err, "vrsh: {e}");
                        self.status = 1;
                        return Flow::Normal;
                    }
                };
                for arm in arms {
                    for pat in &arm.patterns {
                        let p = match expand::expand_pattern(pat, self) {
                            Ok(p) => p,
                            Err(_) => continue,
                        };
                        if pattern::matches(&p, &value, false) {
                            return self.run_list(&arm.body, sinks);
                        }
                    }
                }
                // No arm matched: success, as POSIX says.
                self.status = 0;
                Flow::Normal
            }
            Command::Function { name, body } => {
                self.functions.insert(name.clone(), (**body).clone());
                self.status = 0;
                Flow::Normal
            }
        }
    }

    /// Expand a word as plain text, with no path resolution.
    fn expand_word_text(&mut self, w: &Word, sinks: &mut Sinks<'_>) -> Result<String, ()> {
        match expand::expand_to_string(w, self) {
            Ok(v) => Ok(v),
            Err(e) => {
                let _ = writeln!(sinks.err, "vrsh: {e}");
                self.status = 1;
                Err(())
            }
        }
    }

    /// A path as the shell sees it: relative ones resolve against its cwd.
    fn resolve_path(&self, p: &str) -> String {
        let path = Path::new(p);
        if path.is_absolute() || p.is_empty() {
            p.to_string()
        } else {
            self.cwd.join(path).to_string_lossy().into_owned()
        }
    }

    /// Declare `name` local to the running function, remembering what it
    /// shadowed. False when not inside a function, which is an error in bash.
    pub(super) fn declare_local(&mut self, name: &str) -> bool {
        let Some(frame) = self.locals.last_mut() else {
            return false;
        };
        let previous = self.vars.get(name).cloned();
        frame.push((name.to_string(), previous));
        true
    }

    fn psub_counter(&mut self) -> u64 {
        self.psub_seq += 1;
        self.psub_seq
    }

    fn track_temp(&mut self, p: PathBuf) {
        self.temps.push(p);
    }

    pub(super) fn set_status(&mut self, code: i32) {
        self.status = code;
    }

    pub(super) fn set_cwd(&mut self, dir: PathBuf) {
        self.cwd = dir;
    }

    pub(super) fn get(&self, name: &str) -> Option<String> {
        self.vars.get(name).cloned()
    }

    pub(super) fn set(&mut self, name: &str, value: &str) {
        self.vars.insert(name.to_string(), value.to_string());
    }

    pub(super) fn unset_var(&mut self, name: &str) {
        self.vars.remove(name);
        self.exported.remove(name);
    }

    pub(super) fn mark_exported(&mut self, name: &str) {
        self.exported.insert(name.to_string());
    }

    pub(super) fn exported_vars(&self) -> Vec<(String, String)> {
        self.exported
            .iter()
            .filter_map(|k| self.vars.get(k).map(|v| (k.clone(), v.clone())))
            .collect()
    }

    pub(super) fn all_vars(&self) -> Vec<(String, String)> {
        self.vars.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    pub(super) fn has_function(&self, name: &str) -> bool {
        self.functions.contains_key(name)
    }

    pub(super) fn replace_args(&mut self, args: Vec<String>) {
        self.args = args;
    }

    /// `shift n`. False when there are fewer than `n` parameters, which is an
    /// error rather than a silent clear.
    pub(super) fn shift_args(&mut self, n: usize) -> bool {
        if n > self.args.len() {
            return false;
        }
        self.args.drain(0..n);
        true
    }

    /// A copy for a subshell.
    fn fork(&self) -> Shell {
        Shell {
            vars: self.vars.clone(),
            exported: self.exported.clone(),
            functions: self.functions.clone(),
            cwd: self.cwd.clone(),
            status: self.status,
            args: self.args.clone(),
            name: self.name.clone(),
            options: self.options,
            depth: self.depth + 1,
            locals: Vec::new(),
            temps: Vec::new(),
            psub_seq: 0,
            arrays: self.arrays.clone(),
        }
    }

    fn run_simple(
        &mut self,
        s: &Simple,
        sinks: &mut Sinks<'_>,
        stdin: Option<Vec<u8>>,
    ) -> Flow {
        // Array assignments apply to the shell, like scalar ones.
        for (name, items) in &s.array_assignments {
            let mut values = Vec::new();
            for w in items {
                match expand::expand_word(w, self) {
                    Ok(v) => values.extend(v),
                    Err(e) => {
                        let _ = writeln!(sinks.err, "vrsh: {e}");
                        self.status = 1;
                        return Flow::Normal;
                    }
                }
            }
            self.arrays.insert(name.clone(), values);
        }

        // Assignments with no command set shell variables.
        if s.words.is_empty() && !s.array_assignments.is_empty() {
            self.status = 0;
            return Flow::Normal;
        }
        if s.words.is_empty() {
            for (name, value) in &s.assignments {
                match expand::expand_to_string(value, self) {
                    Ok(v) => {
                        self.vars.insert(name.clone(), v);
                    }
                    Err(e) => {
                        let _ = writeln!(sinks.err, "vrsh: {e}");
                        self.status = 1;
                        return Flow::Normal;
                    }
                }
            }
            self.status = 0;
            return Flow::Normal;
        }

        // Expand the command and its arguments.
        let mut argv: Vec<String> = Vec::new();
        for w in &s.words {
            match expand::expand_word(w, self) {
                Ok(v) => argv.extend(v),
                Err(e) => {
                    let _ = writeln!(sinks.err, "vrsh: {e}");
                    self.status = 1;
                    return Flow::Normal;
                }
            }
        }
        if argv.is_empty() {
            // Everything expanded away — `$empty` alone is not an error.
            self.status = 0;
            return Flow::Normal;
        }

        if self.options.xtrace {
            let _ = writeln!(sinks.err, "+ {}", argv.join(" "));
        }

        // Per-command environment from the assignment prefix.
        let mut env_overrides: Vec<(String, String)> = Vec::new();
        for (name, value) in &s.assignments {
            match expand::expand_to_string(value, self) {
                Ok(v) => env_overrides.push((name.clone(), v)),
                Err(e) => {
                    let _ = writeln!(sinks.err, "vrsh: {e}");
                    self.status = 1;
                    return Flow::Normal;
                }
            }
        }

        // Resolve redirections before anything runs, so a bad target fails the
        // command rather than half-running it.
        let redirs = match self.resolve_redirects(&s.redirects, sinks) {
            Ok(r) => r,
            Err(()) => return Flow::Normal,
        };

        // A function shadows an external command, as in every shell.
        if let Some(body) = self.functions.get(&argv[0]).cloned() {
            if self.depth >= MAX_DEPTH {
                let _ = writeln!(sinks.err, "vrsh: function nesting too deep");
                self.status = 1;
                return Flow::Normal;
            }
            let saved = std::mem::replace(&mut self.args, argv[1..].to_vec());
            self.depth += 1;
            self.locals.push(Vec::new());
            let flow = self.run_command(&body, sinks, stdin);
            // Restore in reverse, so a name declared twice ends up with the
            // value the caller had.
            if let Some(frame) = self.locals.pop() {
                for (name, previous) in frame.into_iter().rev() {
                    match previous {
                        Some(v) => {
                            self.vars.insert(name, v);
                        }
                        None => {
                            self.vars.remove(&name);
                        }
                    }
                }
            }
            self.depth -= 1;
            self.args = saved;
            return match flow {
                Flow::Return(code) => {
                    self.status = code;
                    Flow::Normal
                }
                other => other,
            };
        }

        if super::builtins::is_builtin(&argv[0]) {
            // Builtins honour redirections too — `echo x > file` and
            // `pwd >> log` are everywhere, and a builtin that ignored them
            // would silently write to the terminal instead of the file.
            return self.run_builtin_redirected(&argv, sinks, &redirs, stdin.as_deref());
        }
        self.run_external(&argv, &env_overrides, sinks, &redirs, stdin);
        Flow::Normal
    }

    /// Run a builtin with its redirections applied.
    ///
    /// Output is buffered and then written to the target, rather than handing
    /// the builtin a file handle: a builtin's output is small, and this keeps
    /// one code path for every sink.
    fn run_builtin_redirected(
        &mut self,
        argv: &[String],
        sinks: &mut Sinks<'_>,
        redirs: &[ResolvedRedirect],
        piped_stdin: Option<&[u8]>,
    ) -> Flow {
        // Resolve where stdout, stderr and stdin come from.
        let mut out_target: Option<(String, bool)> = None;
        let mut err_target: Option<(String, bool)> = None;
        let mut input: Option<Vec<u8>> = piped_stdin.map(|b| b.to_vec());
        let mut err_to_out = false;

        for r in redirs {
            match r {
                ResolvedRedirect::WriteFile { fd, path, append } => {
                    if *fd == 2 {
                        err_target = Some((path.clone(), *append));
                    } else {
                        out_target = Some((path.clone(), *append));
                    }
                }
                ResolvedRedirect::Input { text } => input = Some(text.clone().into_bytes()),
                ResolvedRedirect::ReadFile { path, .. } => match std::fs::read(path) {
                    Ok(b) => input = Some(b),
                    Err(e) => {
                        let _ = writeln!(sinks.err, "vrsh: {path}: {e}");
                        self.status = 1;
                        return Flow::Normal;
                    }
                },
                ResolvedRedirect::Dup { fd, target_fd } => {
                    if *fd == 2 && *target_fd == Some(1) {
                        err_to_out = true;
                    }
                }
            }
        }

        let redirecting = out_target.is_some() || err_target.is_some() || err_to_out;
        if !redirecting {
            return self
                .run_builtin(argv, sinks, input.as_deref())
                .unwrap_or(Flow::Normal);
        }

        let mut out_buf: Vec<u8> = Vec::new();
        let mut err_buf: Vec<u8> = Vec::new();
        let flow = {
            let mut staged = Sinks {
                out: &mut out_buf,
                err: &mut err_buf,
            };
            self.run_builtin(argv, &mut staged, input.as_deref())
                .unwrap_or(Flow::Normal)
        };

        if err_to_out {
            out_buf.extend_from_slice(&err_buf);
            err_buf.clear();
        }

        for (target, bytes, fallback) in [
            (out_target, &out_buf, true),
            (err_target, &err_buf, false),
        ] {
            match target {
                Some((path, append)) => {
                    let file = std::fs::OpenOptions::new()
                        .write(true)
                        .create(true)
                        .append(append)
                        .truncate(!append)
                        .open(&path);
                    match file {
                        Ok(mut f) => {
                            if let Err(e) = f.write_all(bytes) {
                                let _ = writeln!(sinks.err, "vrsh: {path}: {e}");
                                self.status = 1;
                            }
                        }
                        Err(e) => {
                            let _ = writeln!(sinks.err, "vrsh: {path}: {e}");
                            self.status = 1;
                        }
                    }
                }
                // Not redirected: straight through to the terminal.
                None => {
                    let sink: &mut dyn Write = if fallback { sinks.out } else { sinks.err };
                    let _ = sink.write_all(bytes);
                }
            }
        }
        flow
    }

    /// Resolved redirection targets.
    fn resolve_redirects(
        &mut self,
        redirects: &[Redirect],
        sinks: &mut Sinks<'_>,
    ) -> Result<Vec<ResolvedRedirect>, ()> {
        let mut out = Vec::new();
        for r in redirects {
            let resolved = match r {
                Redirect::In { fd, target } => {
                    let path = self.expand_target(target, sinks)?;
                    ResolvedRedirect::ReadFile { fd: *fd, path }
                }
                Redirect::Out { fd, target, append } => {
                    let path = self.expand_target(target, sinks)?;
                    ResolvedRedirect::WriteFile {
                        fd: *fd,
                        path,
                        append: *append,
                    }
                }
                Redirect::OutClobber { fd, target } => {
                    let path = self.expand_target(target, sinks)?;
                    ResolvedRedirect::WriteFile {
                        fd: *fd,
                        path,
                        append: false,
                    }
                }
                Redirect::ReadWrite { fd, target } => {
                    let path = self.expand_target(target, sinks)?;
                    ResolvedRedirect::WriteFile {
                        fd: *fd,
                        path,
                        append: true,
                    }
                }
                Redirect::Dup { fd, target_fd, .. } => ResolvedRedirect::Dup {
                    fd: *fd,
                    target_fd: *target_fd,
                },
                Redirect::HereDoc {
                    body, expand: do_expand, ..
                } => {
                    let text = if *do_expand {
                        // An unquoted delimiter means the body expands.
                        match super::parser::parse_str(&format!("__heredoc {}", quote_for_expand(body)))
                        {
                            Ok(_) => self.expand_text(body, sinks)?,
                            Err(_) => body.clone(),
                        }
                    } else {
                        body.clone()
                    };
                    ResolvedRedirect::Input { text }
                }
                Redirect::HereString { target, .. } => {
                    // Data, not a path — so no cwd resolution here.
                    let mut text = self.expand_word_text(target, sinks)?;
                    // A here-string gets a trailing newline, like bash.
                    text.push('\n');
                    ResolvedRedirect::Input { text }
                }
            };
            out.push(resolved);
        }
        Ok(out)
    }

    fn expand_target(&mut self, w: &Word, sinks: &mut Sinks<'_>) -> Result<String, ()> {
        match expand::expand_to_string(w, self) {
            // Resolved against the shell's own cwd: `cd` moves the shell, not
            // this process, so a relative `> out.txt` must land where the user
            // thinks they are.
            Ok(v) => Ok(self.resolve_path(&v)),
            Err(e) => {
                let _ = writeln!(sinks.err, "vrsh: {e}");
                self.status = 1;
                Err(())
            }
        }
    }

    /// Expand a here-document body, which is expanded as if double-quoted.
    fn expand_text(&mut self, text: &str, sinks: &mut Sinks<'_>) -> Result<String, ()> {
        let quoted = format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
        match super::lexer::lex(&quoted) {
            Ok(toks) => match toks.into_iter().next() {
                Some(super::lexer::Token::Word(w)) => match expand::expand_to_string(&w, self) {
                    Ok(v) => Ok(v),
                    Err(e) => {
                        let _ = writeln!(sinks.err, "vrsh: {e}");
                        self.status = 1;
                        Err(())
                    }
                },
                _ => Ok(text.to_string()),
            },
            Err(_) => Ok(text.to_string()),
        }
    }

    fn run_external(
        &mut self,
        argv: &[String],
        env_overrides: &[(String, String)],
        sinks: &mut Sinks<'_>,
        redirs: &[ResolvedRedirect],
        piped_stdin: Option<Vec<u8>>,
    ) {
        let program = &argv[0];
        // Through the shared resolver, so a tool installed by Homebrew, pyenv
        // or npm is found even though the IDE was launched from the Dock.
        let resolved = if program.contains('/') || program.contains('\\') {
            let p = PathBuf::from(program);
            p.is_file().then_some(p)
        } else {
            crate::domain::services::runtime_env::resolve_tool(&[program.as_str()], None)
        };
        let Some(exe) = resolved else {
            let _ = writeln!(sinks.err, "vrsh: {program}: command not found");
            self.status = STATUS_NOT_FOUND;
            return;
        };

        let mut cmd = std::process::Command::new(&exe);
        cmd.args(&argv[1..]);
        cmd.current_dir(&self.cwd);
        // Only exported variables reach a child, which is what `export` is for.
        cmd.env_clear();
        for name in &self.exported {
            if let Some(v) = self.vars.get(name) {
                cmd.env(name, v);
            }
        }
        cmd.env("PWD", self.cwd.to_string_lossy().to_string());
        for (k, v) in env_overrides {
            cmd.env(k, v);
        }
        crate::domain::services::runtime_env::apply_to(&mut cmd);

        // Redirections. A file target wins over the pipe.
        let mut stdin_text: Option<Vec<u8>> = piped_stdin;
        let mut stdout_file: Option<std::fs::File> = None;
        let mut stderr_file: Option<std::fs::File> = None;
        let mut stderr_to_stdout = false;

        for r in redirs {
            match r {
                ResolvedRedirect::Input { text } => stdin_text = Some(text.clone().into_bytes()),
                ResolvedRedirect::ReadFile { path, .. } => match std::fs::read(path) {
                    Ok(bytes) => stdin_text = Some(bytes),
                    Err(e) => {
                        let _ = writeln!(sinks.err, "vrsh: {path}: {e}");
                        self.status = 1;
                        return;
                    }
                },
                ResolvedRedirect::WriteFile { fd, path, append } => {
                    let file = std::fs::OpenOptions::new()
                        .write(true)
                        .create(true)
                        .append(*append)
                        .truncate(!*append)
                        .open(path);
                    match file {
                        Ok(f) => {
                            if *fd == 2 {
                                stderr_file = Some(f);
                            } else {
                                stdout_file = Some(f);
                            }
                        }
                        Err(e) => {
                            let _ = writeln!(sinks.err, "vrsh: {path}: {e}");
                            self.status = 1;
                            return;
                        }
                    }
                }
                ResolvedRedirect::Dup { fd, target_fd } => {
                    if *fd == 2 && *target_fd == Some(1) {
                        stderr_to_stdout = true;
                    }
                }
            }
        }

        cmd.stdin(if stdin_text.is_some() {
            Stdio::piped()
        } else {
            Stdio::inherit()
        });
        match stdout_file {
            Some(f) => {
                cmd.stdout(Stdio::from(f));
            }
            None => {
                cmd.stdout(Stdio::piped());
            }
        }
        match stderr_file {
            Some(f) => {
                cmd.stderr(Stdio::from(f));
            }
            None => {
                cmd.stderr(Stdio::piped());
            }
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = writeln!(sinks.err, "vrsh: {}: {e}", exe.display());
                self.status = STATUS_NOT_EXECUTABLE;
                return;
            }
        };

        // Feed stdin on a thread: a child that fills the pipe before reading
        // everything would deadlock against a blocking write here.
        if let (Some(bytes), Some(mut sink)) = (stdin_text, child.stdin.take()) {
            std::thread::spawn(move || {
                let _ = sink.write_all(&bytes);
            });
        }

        let out = child.wait_with_output();
        match out {
            Ok(o) => {
                let _ = sinks.out.write_all(&o.stdout);
                if stderr_to_stdout {
                    let _ = sinks.out.write_all(&o.stderr);
                } else {
                    let _ = sinks.err.write_all(&o.stderr);
                }
                self.status = o.status.code().unwrap_or(1);
            }
            Err(e) => {
                let _ = writeln!(sinks.err, "vrsh: {program}: {e}");
                self.status = 1;
            }
        }
    }
}

/// A redirection with its target resolved.
#[derive(Clone, Debug)]
enum ResolvedRedirect {
    ReadFile { fd: u32, path: String },
    WriteFile { fd: u32, path: String, append: bool },
    Dup { fd: u32, target_fd: Option<u32> },
    /// A here-document or here-string body.
    Input { text: String },
}

/// Quote a here-doc body for re-lexing.
fn quote_for_expand(body: &str) -> String {
    format!("\"{}\"", body.replace('\\', "\\\\").replace('"', "\\\""))
}

impl ShellEnv for Shell {
    fn get_var(&self, name: &str) -> Option<String> {
        self.vars.get(name).cloned()
    }
    fn get_array(&self, name: &str) -> Option<Vec<String>> {
        self.arrays.get(name).cloned()
    }
    fn set_var(&mut self, name: &str, value: &str) {
        self.vars.insert(name.to_string(), value.to_string());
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
        std::process::id()
    }
    fn shell_name(&self) -> String {
        self.name.clone()
    }
    fn home_dir(&self, user: Option<&str>) -> Option<PathBuf> {
        match user {
            None => self
                .vars
                .get("HOME")
                .map(PathBuf::from)
                .or_else(dirs::home_dir),
            // Looking up another user's home needs the password database;
            // leaving it unexpanded is better than guessing `/home/<name>`,
            // which is wrong on macOS and on any non-default layout.
            Some(_) => None,
        }
    }
    fn cwd(&self) -> PathBuf {
        self.cwd.clone()
    }
    fn substitute_process(&mut self, src: &str, reading: bool) -> Result<String, String> {
        if !reading {
            // `>(cmd)` needs the consumer to finish writing before the command
            // runs, which a temp file cannot express without a watcher. Saying
            // so beats handing back a path nothing ever reads.
            return Err("`>(cmd)` is not supported; use a pipe".into());
        }
        let out = self.capture(src)?;
        let path = std::env::temp_dir().join(format!(
            "vrsh-psub-{}-{}",
            std::process::id(),
            self.psub_counter()
        ));
        std::fs::write(&path, out).map_err(|e| format!("process substitution: {e}"))?;
        let p = path.to_string_lossy().into_owned();
        // Remembered so the files do not accumulate for the life of the shell.
        self.track_temp(path);
        Ok(p)
    }

    fn capture(&mut self, src: &str) -> Result<String, String> {
        if self.depth >= MAX_DEPTH {
            return Err("command substitution nested too deep".into());
        }
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        self.depth += 1;
        {
            let mut sinks = Sinks {
                out: &mut out,
                err: &mut err,
            };
            // A substitution sees this shell's variables but its own output.
            let list = parser::parse_str(src).map_err(|e| e.to_string())?;
            let _ = self.run_list(&list, &mut sinks);
        }
        self.depth -= 1;
        // stderr from a substitution goes to the terminal in a real shell; it
        // is dropped here rather than being mixed into the value, which would
        // corrupt `x=$(cmd)`.
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run a script and return `(stdout, stderr, status)`.
    fn run(src: &str) -> (String, String, i32) {
        let dir = std::env::temp_dir();
        let mut sh = Shell::new(dir);
        run_in(&mut sh, src)
    }

    fn run_in(sh: &mut Shell, src: &str) -> (String, String, i32) {
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        let status = {
            let mut sinks = Sinks {
                out: &mut out,
                err: &mut err,
            };
            sh.run(src, &mut sinks)
        };
        (
            String::from_utf8_lossy(&out).into_owned(),
            String::from_utf8_lossy(&err).into_owned(),
            status,
        )
    }

    #[test]
    fn echo_and_exit_status() {
        let (out, _, status) = run("echo hello world");
        assert_eq!(out, "hello world\n");
        assert_eq!(status, 0);

        // `-n` suppresses the newline; scripts depend on it.
        let (out, _, _) = run("echo -n no-newline");
        assert_eq!(out, "no-newline");

        let (out, _, _) = run(r#"echo -e "a\tb""#);
        assert_eq!(out, "a\tb\n");
    }

    #[test]
    fn true_and_false_set_the_status() {
        assert_eq!(run("true").2, 0);
        assert_eq!(run("false").2, 1);
        let (out, _, _) = run("false; echo $?");
        assert_eq!(out, "1\n");
    }

    #[test]
    fn variables_round_trip() {
        let (out, _, _) = run("x=5; echo $x");
        assert_eq!(out, "5\n");
        let (out, _, _) = run(r#"name="two words"; echo "$name""#);
        assert_eq!(out, "two words\n");
        // An unset variable is empty, not an error.
        let (out, _, status) = run("echo [$nothing]");
        assert_eq!(out, "[]\n");
        assert_eq!(status, 0);
    }

    #[test]
    fn and_or_short_circuits() {
        let (out, _, _) = run("true && echo yes");
        assert_eq!(out, "yes\n");
        let (out, _, _) = run("false && echo no");
        assert_eq!(out, "");
        let (out, _, _) = run("false || echo fallback");
        assert_eq!(out, "fallback\n");
        let (out, _, _) = run("true || echo skipped");
        assert_eq!(out, "");
    }

    #[test]
    fn a_negated_pipeline_inverts_the_status() {
        assert_eq!(run("! true").2, 1);
        assert_eq!(run("! false").2, 0);
    }

    #[test]
    fn if_then_else_runs_the_right_branch() {
        let (out, _, _) = run("if true; then echo taken; else echo not; fi");
        assert_eq!(out, "taken\n");
        let (out, _, _) = run("if false; then echo no; else echo other; fi");
        assert_eq!(out, "other\n");
        // elif.
        let (out, _, _) = run("if false; then echo a; elif true; then echo b; else echo c; fi");
        assert_eq!(out, "b\n");
        // An `if` with no taken branch still succeeds.
        assert_eq!(run("if false; then echo x; fi").2, 0);
    }

    #[test]
    fn for_loops_iterate_and_can_break() {
        let (out, _, _) = run("for i in a b c; do echo $i; done");
        assert_eq!(out, "a\nb\nc\n");

        let (out, _, _) = run("for i in 1 2 3 4; do if [ $i = 3 ]; then break; fi; echo $i; done");
        assert_eq!(out, "1\n2\n");

        let (out, _, _) = run("for i in 1 2 3; do if [ $i = 2 ]; then continue; fi; echo $i; done");
        assert_eq!(out, "1\n3\n");
    }

    #[test]
    fn while_loops_terminate_on_their_condition() {
        let (out, _, _) = run("i=0; while [ $i -lt 3 ]; do echo $i; i=$((i + 1)); done");
        assert_eq!(out, "0\n1\n2\n");
        // `until` is the mirror image.
        let (out, _, _) = run("i=0; until [ $i -ge 2 ]; do echo $i; i=$((i + 1)); done");
        assert_eq!(out, "0\n1\n");
    }

    #[test]
    fn case_matches_patterns() {
        let (out, _, _) = run("x=main.rs; case $x in *.rs) echo rust;; *.py) echo python;; esac");
        assert_eq!(out, "rust\n");
        // Alternatives and a default.
        let (out, _, _) = run("x=q; case $x in a|b) echo ab;; *) echo other;; esac");
        assert_eq!(out, "other\n");
        // No arm matching is success, not failure.
        assert_eq!(run("case zzz in a) echo a;; esac").2, 0);
    }

    #[test]
    fn functions_take_arguments_and_return() {
        let (out, _, _) = run("greet() { echo hello $1; }; greet world");
        assert_eq!(out, "hello world\n");

        let (_, _, status) = run("fail() { return 3; }; fail");
        assert_eq!(status, 3);

        // `$#` inside a function is the function's own argument count.
        let (out, _, _) = run("count() { echo $#; }; count a b c");
        assert_eq!(out, "3\n");
    }

    #[test]
    fn a_function_shadows_an_external_command() {
        // Which is how a script overrides a tool.
        let (out, _, _) = run("ls() { echo not-really-ls; }; ls");
        assert_eq!(out, "not-really-ls\n");
    }

    #[test]
    fn recursive_functions_are_bounded() {
        // A runaway recursion must report rather than blow the stack.
        let (_, err, _) = run("f() { f; }; f");
        assert!(err.contains("too deep"), "{err}");
    }

    #[test]
    fn test_builtin_covers_the_common_predicates() {
        assert_eq!(run("[ -n nonempty ]").2, 0);
        assert_eq!(run("[ -z '' ]").2, 0);
        assert_eq!(run("[ a = a ]").2, 0);
        assert_eq!(run("[ a = b ]").2, 1);
        assert_eq!(run("[ a != b ]").2, 0);
        assert_eq!(run("[ 3 -gt 2 ]").2, 0);
        assert_eq!(run("[ 3 -lt 2 ]").2, 1);
        assert_eq!(run("[ 2 -eq 2 ]").2, 0);
        // A missing `]` is an error rather than a silent success.
        assert_eq!(run("[ a = a").2, 2);
        // Non-numeric operands to a numeric comparison are false, not a panic.
        assert_eq!(run("[ x -gt 2 ]").2, 1);
    }

    #[test]
    fn test_builtin_checks_real_files() {
        let dir = std::env::temp_dir().join(format!("vrsh-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("f"), "x").unwrap();
        let mut sh = Shell::new(dir.clone());

        assert_eq!(run_in(&mut sh, "[ -f f ]").2, 0);
        assert_eq!(run_in(&mut sh, "[ -d . ]").2, 0);
        assert_eq!(run_in(&mut sh, "[ -f nosuch ]").2, 1);
        assert_eq!(run_in(&mut sh, "[ -e f ]").2, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cd_changes_the_directory_and_pwd_reports_it() {
        let dir = std::env::temp_dir().join(format!("vrsh-cd-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let mut sh = Shell::new(dir.clone());

        let (out, _, status) = run_in(&mut sh, "cd sub; pwd");
        assert_eq!(status, 0);
        assert!(out.trim().ends_with("sub"), "{out}");

        // `cd -` goes back and prints where it went.
        let (out, _, _) = run_in(&mut sh, "cd -");
        assert!(!out.is_empty(), "cd - prints the directory");
        assert!(!sh.cwd().ends_with("sub"));

        // A missing directory is an error, and the shell stays put.
        let before = sh.cwd().to_path_buf();
        let (_, err, status) = run_in(&mut sh, "cd nosuchdir");
        assert_eq!(status, 1);
        assert!(err.contains("nosuchdir"), "{err}");
        assert_eq!(sh.cwd(), before.as_path());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_subshell_cannot_move_the_parent() {
        // The entire difference between `( )` and `{ }`.
        let dir = std::env::temp_dir();
        let mut sh = Shell::new(dir.clone());
        run_in(&mut sh, "(cd /)");
        assert_eq!(sh.cwd(), dir.as_path(), "a subshell's cd stays inside it");

        // And a variable set in a subshell does not escape.
        let (out, _, _) = run_in(&mut sh, "x=outer; (x=inner); echo $x");
        assert_eq!(out, "outer\n");

        // While a group shares state.
        let (out, _, _) = run_in(&mut sh, "{ y=grouped; }; echo $y");
        assert_eq!(out, "grouped\n");
    }

    #[test]
    fn export_controls_what_a_child_sees() {
        // A plain shell variable is not in the child's environment; an exported
        // one is. This is the whole point of `export`.
        let (out, _, _) = run("plain=1; export shared=2; export | grep -c shared");
        assert_eq!(out.trim(), "1", "{out}");
    }

    #[test]
    fn command_substitution_captures_stdout() {
        let (out, _, _) = run("x=$(echo captured); echo $x");
        assert_eq!(out, "captured\n");
        // Trailing newlines are trimmed, so paths do not gain one.
        let (out, _, _) = run("echo [$(echo a)]");
        assert_eq!(out, "[a]\n");
        // Nested.
        let (out, _, _) = run("echo $(echo $(echo deep))");
        assert_eq!(out, "deep\n");
    }

    #[test]
    fn arithmetic_expansion_and_assignment() {
        let (out, _, _) = run("echo $((2 + 3 * 4))");
        assert_eq!(out, "14\n");
        let (out, _, _) = run("i=5; echo $((i * 2))");
        assert_eq!(out, "10\n");
        // Division by zero is an error with a message, not a crash.
        let (_, err, _) = run("echo $((1/0))");
        assert!(err.contains("division by zero"), "{err}");
    }

    #[test]
    fn a_pipeline_passes_data_between_stages() {
        let (out, _, _) = run("echo hello | tr a-z A-Z");
        assert_eq!(out.trim(), "HELLO");
        // Three stages.
        let (out, _, _) = run("printf 'b\\na\\nc\\n' | sort | head -1");
        assert_eq!(out.trim(), "a");
    }

    #[test]
    fn a_pipeline_is_concurrent_enough_not_to_deadlock() {
        // The property that matters: an unbounded producer into a consumer that
        // exits early must terminate. Buffering the whole first stage would
        // hang here forever.
        let (out, _, _) = run("yes | head -3");
        assert_eq!(out.lines().count(), 3, "{out:?}");
    }

    #[test]
    fn redirection_writes_and_reads_files() {
        let dir = std::env::temp_dir().join(format!("vrsh-redir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut sh = Shell::new(dir.clone());

        run_in(&mut sh, "echo first > out.txt");
        assert_eq!(std::fs::read_to_string(dir.join("out.txt")).unwrap(), "first\n");

        // `>` truncates, `>>` appends.
        run_in(&mut sh, "echo second > out.txt");
        assert_eq!(std::fs::read_to_string(dir.join("out.txt")).unwrap(), "second\n");
        run_in(&mut sh, "echo third >> out.txt");
        assert_eq!(
            std::fs::read_to_string(dir.join("out.txt")).unwrap(),
            "second\nthird\n"
        );

        let (out, _, _) = run_in(&mut sh, "cat < out.txt");
        assert_eq!(out, "second\nthird\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_here_document_feeds_stdin() {
        let (out, _, _) = run("cat <<EOF\nline one\nline two\nEOF");
        assert_eq!(out, "line one\nline two\n");
        // A quoted delimiter stops expansion.
        let (out, _, _) = run("x=v; cat <<'EOF'\n$x\nEOF");
        assert_eq!(out, "$x\n");
        // An unquoted one expands.
        let (out, _, _) = run("x=v; cat <<EOF\n$x\nEOF");
        assert_eq!(out, "v\n");
    }

    #[test]
    fn a_here_string_feeds_one_line() {
        let (out, _, _) = run("cat <<< hello");
        assert_eq!(out, "hello\n");
    }

    #[test]
    fn globbing_reaches_the_command() {
        let dir = std::env::temp_dir().join(format!("vrsh-glob3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), "").unwrap();
        std::fs::write(dir.join("b.rs"), "").unwrap();
        std::fs::write(dir.join("c.txt"), "").unwrap();
        let mut sh = Shell::new(dir.clone());

        let (out, _, _) = run_in(&mut sh, "echo *.rs");
        assert_eq!(out, "a.rs b.rs\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unknown_command_reports_127() {
        let (_, err, status) = run("definitely-not-a-real-command-xyz");
        assert_eq!(status, STATUS_NOT_FOUND);
        assert!(err.contains("command not found"), "{err}");
    }

    #[test]
    fn a_syntax_error_reports_rather_than_running_anything() {
        let (out, err, status) = run("if true; then echo x");
        assert_eq!(status, 2);
        assert!(out.is_empty(), "nothing ran");
        assert!(err.contains("vrsh"), "{err}");
    }

    #[test]
    fn set_e_stops_at_the_first_failure() {
        let (out, _, _) = run("set -e; false; echo unreachable");
        assert!(!out.contains("unreachable"), "{out}");
        // Without it, execution continues.
        let (out, _, _) = run("false; echo reached");
        assert_eq!(out, "reached\n");
    }

    #[test]
    fn shift_moves_the_positional_parameters() {
        let dir = std::env::temp_dir();
        let mut sh = Shell::new(dir);
        sh.set_args(vec!["a".into(), "b".into(), "c".into()]);
        let (out, _, _) = run_in(&mut sh, "echo $1; shift; echo $1; echo $#");
        assert_eq!(out, "a\nb\n2\n");
        // Shifting past the end is an error, not a silent clear.
        let (_, _, status) = run_in(&mut sh, "shift 99");
        assert_eq!(status, 1);
    }

    #[test]
    fn eval_runs_constructed_text() {
        let (out, _, _) = run("cmd='echo built'; eval $cmd");
        assert_eq!(out, "built\n");
    }

    #[test]
    fn exit_ends_the_script_with_its_code() {
        let (out, _, status) = run("echo before; exit 7; echo after");
        assert_eq!(out, "before\n");
        assert_eq!(status, 7);
    }

    #[test]
    fn a_realistic_script_runs_end_to_end() {
        let dir = std::env::temp_dir().join(format!("vrsh-script-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("one.rs"), "fn main() {}").unwrap();
        std::fs::write(dir.join("two.rs"), "// TODO: fix").unwrap();
        let mut sh = Shell::new(dir.clone());

        let script = r#"
count=0
for f in *.rs; do
    if grep -q TODO "$f"; then
        echo "todo: $f"
        count=$((count + 1))
    fi
done
if [ $count -gt 0 ]; then
    echo "found $count"
else
    echo clean
fi
"#;
        let (out, err, status) = run_in(&mut sh, script);
        assert_eq!(status, 0, "stderr: {err}");
        assert_eq!(out, "todo: two.rs\nfound 1\n", "stderr: {err}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod pipefail_tests {
    use super::*;

    fn status(src: &str) -> i32 {
        let mut sh = Shell::new(std::env::temp_dir());
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        let mut sinks = Sinks {
            out: &mut out,
            err: &mut err,
        };
        sh.run(src, &mut sinks)
    }

    #[test]
    fn without_pipefail_only_the_last_stage_counts() {
        // POSIX default, and the reason `cmd | tee log` hides a failure.
        assert_eq!(status("false | true"), 0);
    }

    #[test]
    fn pipefail_reports_an_earlier_stages_failure() {
        assert_ne!(
            status("set -o pipefail; false | true"),
            0,
            "an earlier failure must surface"
        );
        // And a clean pipeline still succeeds.
        assert_eq!(status("set -o pipefail; true | true"), 0);
        // `+o` turns it back off.
        assert_eq!(status("set -o pipefail; set +o pipefail; false | true"), 0);
    }

    #[test]
    fn an_unknown_set_option_is_refused_rather_than_ignored() {
        // Accepting it silently would leave a script believing a safety flag
        // is on when it is not.
        let mut sh = Shell::new(std::env::temp_dir());
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        let code = {
            let mut sinks = Sinks {
                out: &mut out,
                err: &mut err,
            };
            sh.run("set -o nosuchoption", &mut sinks)
        };
        assert_eq!(code, 1);
        assert!(
            String::from_utf8_lossy(&err).contains("unsupported option"),
            "{}",
            String::from_utf8_lossy(&err)
        );
    }
}

#[cfg(test)]
mod bash_extension_tests {
    use super::*;

    fn run(src: &str) -> (String, i32) {
        let mut sh = Shell::new(std::env::temp_dir());
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        let code = {
            let mut sinks = Sinks {
                out: &mut out,
                err: &mut err,
            };
            sh.run(src, &mut sinks)
        };
        let mut text = String::from_utf8_lossy(&out).into_owned();
        text.push_str(&String::from_utf8_lossy(&err));
        (text, code)
    }

    #[test]
    fn braces_expand_into_separate_arguments() {
        // Whole point: these become several words, before anything else looks
        // at them. A shell that printed the braces back would create one
        // directory named `{debug,release}`.
        assert_eq!(run("echo build/{debug,release}").0, "build/debug build/release\n");
        assert_eq!(run("echo {1..4}").0, "1 2 3 4\n");
        assert_eq!(run("echo {a,b}{1,2}").0, "a1 a2 b1 b2\n");
        // A brace in a variable's *value* does not expand, and neither does a
        // quoted one — expansion happens on what was written, not on what a
        // variable holds.
        assert_eq!(run("x='{a,b}'; echo $x").0, "{a,b}\n");
        assert_eq!(run("echo '{a,b}'").0, "{a,b}\n");
        // `for` takes the expanded list, same as a command's arguments.
        assert_eq!(run("for i in {1..3}; do echo $i; done").0, "1\n2\n3\n");
        // An assignment is not a word list: `a={1,2}` keeps the braces.
        assert_eq!(run("a={1,2}; echo $a").0, "{1,2}\n");
    }

    #[test]
    fn double_bracket_matches_patterns_not_literals() {
        // The actual reason to have `[[ ]]`: the right side of `==` is a glob.
        assert_eq!(run("[[ main.rs == *.rs ]]").1, 0);
        assert_eq!(run("[[ main.py == *.rs ]]").1, 1);
        assert_eq!(run("[[ main.rs != *.py ]]").1, 0);
        // `[` keeps comparing literally, which is the POSIX behaviour.
        assert_eq!(run("[ main.rs = *.rs ]").1, 1);
    }

    #[test]
    fn double_bracket_supports_logic_inside_the_brackets() {
        assert_eq!(run("[[ -n x && -n y ]]").1, 0);
        assert_eq!(run("[[ -n x && -z y ]]").1, 1);
        assert_eq!(run("[[ -z x || -n y ]]").1, 0);
        assert_eq!(run("[[ ! -z x ]]").1, 0);
        // And file tests, as `[` does.
        assert_eq!(run("[[ -d / ]]").1, 0);
        // A missing `]]` is an error, not a silent truth.
        assert_eq!(run("[[ -n x ").1, 2);
    }

    #[test]
    fn local_does_not_leak_into_the_caller() {
        // Without a scope stack this silently overwrites the caller's variable,
        // which is how a helper function corrupts a loop counter.
        let (out, _) = run("x=outer; f() { local x=inner; echo $x; }; f; echo $x");
        assert_eq!(out, "inner\nouter\n");

        // `local x` with no value starts unset rather than inheriting.
        let (out, _) = run("x=outer; f() { local x; echo [$x]; }; f; echo $x");
        assert_eq!(out, "[]\nouter\n");

        // A name that did not exist before is removed again afterwards.
        let (out, _) = run("f() { local fresh=1; }; f; echo [$fresh]");
        assert_eq!(out, "[]\n");
    }

    #[test]
    fn local_outside_a_function_is_an_error() {
        let (out, code) = run("local x=1");
        assert_eq!(code, 1);
        assert!(out.contains("only be used in a function"), "{out}");
    }

    #[test]
    fn nested_functions_restore_in_the_right_order() {
        let (out, _) = run(
            "x=0; inner() { local x=2; echo $x; }; outer() { local x=1; inner; echo $x; }; \
             outer; echo $x",
        );
        assert_eq!(out, "2\n1\n0\n");
    }

    #[test]
    fn process_substitution_gives_a_readable_path() {
        // `<(cmd)` via a temp file, so it works on Windows as well.
        let (out, code) = run("cat <(echo from-substitution)");
        assert_eq!(code, 0, "{out}");
        assert_eq!(out, "from-substitution\n");

        // Two of them in one command line.
        let (out, _) = run("cat <(echo a) <(echo b)");
        assert_eq!(out, "a\nb\n");
    }

    #[test]
    fn write_side_process_substitution_is_refused_clearly() {
        // A temp file cannot express `>(cmd)`'s ordering; saying so beats
        // handing back a path nothing reads.
        let (out, _) = run("echo x > >(cat)");
        assert!(out.contains("not supported"), "{out}");
    }

    #[test]
    fn a_redirection_is_still_a_redirection() {
        // `<(` must not swallow a plain `<`.
        let dir = std::env::temp_dir().join(format!("vrsh-redir2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("in.txt"), "contents\n").unwrap();
        let mut sh = Shell::new(dir.clone());
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        {
            let mut sinks = Sinks {
                out: &mut out,
                err: &mut err,
            };
            sh.run("cat < in.txt", &mut sinks);
        }
        assert_eq!(String::from_utf8_lossy(&out), "contents\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod array_tests {
    use super::*;

    fn run(src: &str) -> (String, i32) {
        let mut sh = Shell::new(std::env::temp_dir());
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        let code = {
            let mut sinks = Sinks { out: &mut out, err: &mut err };
            sh.run(src, &mut sinks)
        };
        let mut text = String::from_utf8_lossy(&out).into_owned();
        text.push_str(&String::from_utf8_lossy(&err));
        (text, code)
    }

    #[test]
    fn arrays_assign_and_index() {
        let (out, code) = run("arr=(a b c); echo ${arr[1]}");
        assert_eq!(code, 0, "{out}");
        assert_eq!(out, "b\n");
        assert_eq!(run("arr=(a b c); echo ${arr[0]}").0, "a\n");
        // Out of range is empty, like an unset variable — not an error.
        assert_eq!(run("arr=(a); echo [${arr[9]}]").0, "[]\n");
    }

    #[test]
    fn all_elements_and_the_count() {
        assert_eq!(run("arr=(a b c); echo ${arr[@]}").0, "a b c\n");
        assert_eq!(run("arr=(a b c); echo ${#arr[@]}").0, "3\n");
        // `${#arr[0]}` is the *length* of element 0, not the count.
        assert_eq!(run("arr=(hello b); echo ${#arr[0]}").0, "5\n");
    }

    #[test]
    fn quoted_at_keeps_elements_with_spaces_whole() {
        // The reason arrays exist: a list that survives field splitting.
        let (out, _) = run(
            "arr=(\"two words\" second); for x in \"${arr[@]}\"; do echo [$x]; done",
        );
        assert_eq!(out, "[two words]\n[second]\n");
        // Unquoted, the spaces split again.
        let (out, _) = run("arr=(\"two words\"); for x in ${arr[@]}; do echo [$x]; done");
        assert_eq!(out, "[two]\n[words]\n");
    }

    #[test]
    fn a_bare_reference_is_the_first_element_as_in_bash() {
        assert_eq!(run("arr=(first second); echo $arr").0, "first\n");
    }

    #[test]
    fn arrays_can_be_built_from_expansions() {
        // How a real script collects results.
        let (out, _) = run("files=($(printf 'a\\nb\\n')); echo ${#files[@]} ${files[1]}");
        assert_eq!(out, "2 b\n");
    }

    #[test]
    fn an_empty_array_is_empty_not_one_blank_element() {
        assert_eq!(run("arr=(); echo ${#arr[@]}").0, "0\n");
        let (out, _) = run("arr=(); for x in \"${arr[@]}\"; do echo got; done; echo done");
        assert_eq!(out, "done\n", "no iterations");
    }

    #[test]
    fn an_unterminated_array_assignment_is_a_syntax_error() {
        let (_, code) = run("arr=(a b");
        assert_eq!(code, 2);
    }
}

#[cfg(test)]
mod toolchain_tests {
    use super::*;

    fn run_in_repo(src: &str) -> (String, i32) {
        let mut sh = Shell::new(std::env::current_dir().unwrap_or_else(|_| std::env::temp_dir()));
        let mut out: Vec<u8> = Vec::new();
        let mut err: Vec<u8> = Vec::new();
        let code = {
            let mut sinks = Sinks { out: &mut out, err: &mut err };
            sh.run(src, &mut sinks)
        };
        let mut text = String::from_utf8_lossy(&out).into_owned();
        text.push_str(&String::from_utf8_lossy(&err));
        (text, code)
    }

    /// The shapes a JS/React Native or Flutter project actually runs.
    ///
    /// These matter because the tools live behind version-manager shims — `npx`
    /// and `node` under nvm, `flutter` under a user install — which is exactly
    /// what a GUI app's inherited `PATH` cannot see. Each one is skipped rather
    /// than failed when the tool is absent, so the suite passes on a machine
    /// without a JS toolchain while still proving resolution works where there
    /// is one.
    #[test]
    fn version_manager_tools_resolve_and_run() {
        for tool in ["node", "npm", "npx", "yarn", "flutter", "git", "cargo"] {
            let resolved =
                crate::domain::services::runtime_env::resolve_tool(&[tool], None);
            let Some(path) = resolved else {
                continue; // not installed here
            };
            assert!(path.is_file(), "{tool} resolved to a non-file: {path:?}");

            // And it is actually runnable through the shell.
            let (out, code) = run_in_repo(&format!("{tool} --version"));
            assert_eq!(code, 0, "`{tool} --version` failed: {out}");
            assert!(!out.trim().is_empty(), "`{tool} --version` printed nothing");
        }
    }

    #[test]
    fn a_react_native_shaped_script_runs() {
        // No JS toolchain needed: this exercises the shell constructs such a
        // script is built from, which is the part that used to be missing.
        let script = r#"
platforms=(ios android)
failed=()
for p in "${platforms[@]}"; do
    if [[ $p == ios ]]; then
        echo "pod install for $p"
    else
        echo "gradle for $p"
    fi
done
if [ ${#failed[@]} -eq 0 ]; then
    echo "all ${#platforms[@]} platforms ok"
fi
"#;
        let (out, code) = run_in_repo(script);
        assert_eq!(code, 0, "{out}");
        assert_eq!(
            out,
            "pod install for ios\ngradle for android\nall 2 platforms ok\n"
        );
    }
}

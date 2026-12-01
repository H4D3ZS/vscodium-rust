//! Tests for the correction loop.
use super::*;
use crate::Span;

fn diag(level: &str, message: &str, line: Option<usize>) -> Diagnostic {
    Diagnostic {
        message: message.to_string(),
        level: level.to_string(),
        span: line.map(|line_start| Span {
            file_name: "src/lib.rs".to_string(),
            line_start,
            column_start: 5,
        }),
    }
}

/// Replays a fixed sequence of corrections and counts calls.
struct Scripted {
    patches: Vec<CodePatch>,
    calls: usize,
    last_prompt: String,
}

impl Scripted {
    fn new(patches: Vec<CodePatch>) -> Self {
        Self {
            patches,
            calls: 0,
            last_prompt: String::new(),
        }
    }
}

impl PatchSource for Scripted {
    fn correct(&mut self, request: &CorrectionRequest) -> Result<CodePatch> {
        self.last_prompt = request.render_prompt(5);
        let patch = self
            .patches
            .get(self.calls)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("scripted source ran out of patches"))?;
        self.calls += 1;
        Ok(patch)
    }
}

fn temp_workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), "// original\n").unwrap();
    dir
}

/// Succeeds or fails based on a queue of scripted verdicts, so the
/// loop's control flow can be tested without invoking a compiler.
enum Scriptable {
    Verdicts(std::cell::RefCell<Vec<Vec<Diagnostic>>>),
}

impl Scriptable {
    fn run(&self) -> Vec<Diagnostic> {
        match self {
            Scriptable::Verdicts(q) => {
                let mut q = q.borrow_mut();
                if q.is_empty() {
                    Vec::new()
                } else {
                    q.remove(0)
                }
            }
        }
    }
}

#[test]
fn correction_prompt_includes_file_line_and_message() {
    let request = CorrectionRequest {
        failed_attempt: 1,
        attempts_remaining: 2,
        patch: CodePatch::new("src/lib.rs", "fn main() {}"),
        diagnostics: vec![diag("error", "cannot find value `x`", Some(42))],
    };
    let prompt = request.render_prompt(5);
    assert!(prompt.contains("src/lib.rs:42:5"), "{prompt}");
    assert!(prompt.contains("cannot find value `x`"), "{prompt}");
    assert!(prompt.contains("attempt 1 of 3"), "{prompt}");
}

#[test]
fn correction_prompt_caps_cascading_errors() {
    // One bad edit can produce hundreds of errors; pasting them all
    // into a small context window evicts the code needed to fix it.
    let diagnostics: Vec<Diagnostic> = (1..=50)
        .map(|i| diag("error", &format!("error number {i}"), Some(i)))
        .collect();
    let request = CorrectionRequest {
        failed_attempt: 1,
        attempts_remaining: 1,
        patch: CodePatch::new("src/lib.rs", ""),
        diagnostics,
    };
    let prompt = request.render_prompt(3);
    assert!(prompt.contains("error number 1"));
    assert!(prompt.contains("error number 3"));
    assert!(!prompt.contains("error number 4"), "{prompt}");
    assert!(prompt.contains("47 further errors"), "{prompt}");
}

#[test]
fn warnings_are_not_treated_as_errors() {
    let request = CorrectionRequest {
        failed_attempt: 1,
        attempts_remaining: 1,
        patch: CodePatch::new("src/lib.rs", ""),
        diagnostics: vec![
            diag("warning", "unused variable", Some(3)),
            diag("error", "type mismatch", Some(7)),
        ],
    };
    assert_eq!(request.errors().len(), 1);
    assert_eq!(request.errors()[0].message, "type mismatch");
}

#[test]
fn prompt_survives_a_diagnostic_with_no_span() {
    let request = CorrectionRequest {
        failed_attempt: 1,
        attempts_remaining: 1,
        patch: CodePatch::new("src/lib.rs", ""),
        diagnostics: vec![diag("error", "linking failed", None)],
    };
    let prompt = request.render_prompt(5);
    assert!(prompt.contains("linking failed"), "{prompt}");
}

#[test]
fn prompt_forbids_deleting_code_to_satisfy_the_compiler() {
    // The cheapest way to make a build pass is to remove the failing
    // call, which a small model will happily do unless told not to.
    let request = CorrectionRequest {
        failed_attempt: 1,
        attempts_remaining: 1,
        patch: CodePatch::new("src/lib.rs", ""),
        diagnostics: vec![diag("error", "boom", Some(1))],
    };
    assert!(request.render_prompt(5).contains("Do not delete"));
}

#[test]
fn windows_paths_render_with_forward_slashes() {
    let request = CorrectionRequest {
        failed_attempt: 1,
        attempts_remaining: 0,
        patch: CodePatch::new(PathBuf::from("src").join("hw").join("mbox.c"), ""),
        diagnostics: vec![diag("error", "boom", Some(1))],
    };
    assert!(request.render_prompt(1).contains("src/hw/mbox.c"));
}

#[test]
fn command_verifier_reports_failure_from_stderr() {
    let dir = temp_workspace();
    let verifier = Verifier::Command {
        #[cfg(windows)]
        program: "cmd".to_string(),
        #[cfg(windows)]
        args: vec!["/C".into(), "echo boom 1>&2 && exit 1".into()],
        #[cfg(not(windows))]
        program: "sh".to_string(),
        #[cfg(not(windows))]
        args: vec!["-c".into(), "echo boom >&2; exit 1".into()],
    };
    let diagnostics = verifier.run(dir.path(), dir.path()).unwrap();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].level, "error");
    assert!(diagnostics[0].message.contains("boom"), "{diagnostics:?}");
}

#[test]
fn command_verifier_reports_success_as_no_diagnostics() {
    let dir = temp_workspace();
    let verifier = Verifier::Command {
        #[cfg(windows)]
        program: "cmd".to_string(),
        #[cfg(windows)]
        args: vec!["/C".into(), "exit 0".into()],
        #[cfg(not(windows))]
        program: "sh".to_string(),
        #[cfg(not(windows))]
        args: vec!["-c".into(), "exit 0".into()],
    };
    assert!(verifier.run(dir.path(), dir.path()).unwrap().is_empty());
}

#[test]
fn a_passing_patch_is_accepted_on_the_first_attempt() {
    let dir = temp_workspace();
    let loop_ = CorrectionLoop::new(dir.path()).with_verifier(Verifier::Command {
        #[cfg(windows)]
        program: "cmd".to_string(),
        #[cfg(windows)]
        args: vec!["/C".into(), "exit 0".into()],
        #[cfg(not(windows))]
        program: "sh".to_string(),
        #[cfg(not(windows))]
        args: vec!["-c".into(), "exit 0".into()],
    });

    let mut source = Scripted::new(vec![]);
    let outcome = loop_
        .run(CodePatch::new("src/lib.rs", "fn good() {}"), &mut source)
        .unwrap();

    assert!(outcome.compiles());
    assert_eq!(outcome.attempts(), 1);
    assert_eq!(source.calls, 0, "no correction should have been requested");
}

#[test]
fn a_failing_patch_exhausts_attempts_and_asks_for_corrections() {
    let dir = temp_workspace();
    let loop_ = CorrectionLoop::new(dir.path())
        .with_verifier(Verifier::Command {
            #[cfg(windows)]
            program: "cmd".to_string(),
            #[cfg(windows)]
            args: vec!["/C".into(), "echo nope 1>&2 && exit 1".into()],
            #[cfg(not(windows))]
            program: "sh".to_string(),
            #[cfg(not(windows))]
            args: vec!["-c".into(), "echo nope >&2; exit 1".into()],
        })
        .with_config(LoopConfig {
            max_attempts: 3,
            ..Default::default()
        });

    let mut source = Scripted::new(vec![
        CodePatch::new("src/lib.rs", "attempt 2"),
        CodePatch::new("src/lib.rs", "attempt 3"),
    ]);
    let outcome = loop_
        .run(CodePatch::new("src/lib.rs", "attempt 1"), &mut source)
        .unwrap();

    assert!(!outcome.compiles());
    assert_eq!(outcome.attempts(), 3);
    // Corrections are requested after attempts 1 and 2, but not
    // after the last one — asking for a patch nobody will try is
    // a wasted model call.
    assert_eq!(source.calls, 2);
    assert!(source.last_prompt.contains("nope"), "{}", source.last_prompt);
}

#[test]
fn a_failed_cycle_leaves_the_real_workspace_untouched() {
    let dir = temp_workspace();
    let before = std::fs::read_to_string(dir.path().join("src/lib.rs")).unwrap();

    let loop_ = CorrectionLoop::new(dir.path())
        .with_verifier(Verifier::Command {
            #[cfg(windows)]
            program: "cmd".to_string(),
            #[cfg(windows)]
            args: vec!["/C".into(), "exit 1".into()],
            #[cfg(not(windows))]
            program: "sh".to_string(),
            #[cfg(not(windows))]
            args: vec!["-c".into(), "exit 1".into()],
        })
        .with_config(LoopConfig {
            max_attempts: 1,
            commit_on_success: true,
            ..Default::default()
        });

    let mut source = Scripted::new(vec![]);
    let outcome = loop_
        .run(CodePatch::new("src/lib.rs", "DESTRUCTIVE"), &mut source)
        .unwrap();

    assert!(!outcome.compiles());
    let after = std::fs::read_to_string(dir.path().join("src/lib.rs")).unwrap();
    assert_eq!(before, after, "a failed cycle modified the real workspace");
}

#[test]
fn commit_is_off_unless_requested() {
    let dir = temp_workspace();
    let ok = Verifier::Command {
        #[cfg(windows)]
        program: "cmd".to_string(),
        #[cfg(windows)]
        args: vec!["/C".into(), "exit 0".into()],
        #[cfg(not(windows))]
        program: "sh".to_string(),
        #[cfg(not(windows))]
        args: vec!["-c".into(), "exit 0".into()],
    };

    let mut source = Scripted::new(vec![]);
    let outcome = CorrectionLoop::new(dir.path())
        .with_verifier(ok)
        .run(CodePatch::new("src/lib.rs", "NEW"), &mut source)
        .unwrap();

    assert!(matches!(outcome, Outcome::Compiles { committed: false, .. }));
    let on_disk = std::fs::read_to_string(dir.path().join("src/lib.rs")).unwrap();
    assert_eq!(on_disk, "// original\n", "workspace written without opt-in");
}

#[test]
fn commit_on_success_writes_the_patch() {
    let dir = temp_workspace();
    let ok = Verifier::Command {
        #[cfg(windows)]
        program: "cmd".to_string(),
        #[cfg(windows)]
        args: vec!["/C".into(), "exit 0".into()],
        #[cfg(not(windows))]
        program: "sh".to_string(),
        #[cfg(not(windows))]
        args: vec!["-c".into(), "exit 0".into()],
    };

    let mut source = Scripted::new(vec![]);
    let outcome = CorrectionLoop::new(dir.path())
        .with_verifier(ok)
        .with_config(LoopConfig {
            commit_on_success: true,
            ..Default::default()
        })
        .run(CodePatch::new("src/lib.rs", "COMMITTED"), &mut source)
        .unwrap();

    assert!(matches!(outcome, Outcome::Compiles { committed: true, .. }));
    let on_disk = std::fs::read_to_string(dir.path().join("src/lib.rs")).unwrap();
    assert_eq!(on_disk, "COMMITTED");
}

#[test]
fn max_attempts_of_zero_is_clamped_to_one() {
    let dir = temp_workspace();
    let ok = Verifier::Command {
        #[cfg(windows)]
        program: "cmd".to_string(),
        #[cfg(windows)]
        args: vec!["/C".into(), "exit 0".into()],
        #[cfg(not(windows))]
        program: "sh".to_string(),
        #[cfg(not(windows))]
        args: vec!["-c".into(), "exit 0".into()],
    };
    let mut source = Scripted::new(vec![]);
    let outcome = CorrectionLoop::new(dir.path())
        .with_verifier(ok)
        .with_config(LoopConfig {
            max_attempts: 0,
            ..Default::default()
        })
        .run(CodePatch::new("src/lib.rs", "x"), &mut source)
        .unwrap();
    assert_eq!(outcome.attempts(), 1);
}

#[test]
fn scriptable_verdicts_helper_drains_in_order() {
    let s = Scriptable::Verdicts(std::cell::RefCell::new(vec![
        vec![diag("error", "first", None)],
        vec![],
    ]));
    assert_eq!(s.run().len(), 1);
    assert!(s.run().is_empty());
}

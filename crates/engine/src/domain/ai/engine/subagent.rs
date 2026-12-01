//! Per-thread nesting depth of `task`-tool sub-agents.
// Depth of nested `Sentient::autonomous_loop` calls started by the `task`
// tool, per thread.
//
// This was a process-global counter, which was fine while sub-agents ran one
// at a time: the parent incremented it, the child read it through the global,
// and `task` → `task` recursion was caught. Parallel fan-out breaks that — N
// concurrent siblings would push a *global* counter to N and each would see
// itself as N levels deep, so the second sibling rejected itself as nested.
//
// A sub-agent gets its own thread and its own current-thread runtime, so a
// `tokio::task_local` would not survive the hop either. Instead each child
// thread is told its own depth on entry, and everything its loop dispatches
// runs on that same thread. Breadth is therefore free, depth is still bounded.
thread_local! {
    static SUBAGENT_DEPTH: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Current sub-agent nesting depth on this thread (0 at the top level).
pub fn subagent_depth() -> usize {
    SUBAGENT_DEPTH.with(|d| d.get())
}

/// Declare this thread's nesting depth. Called once at the top of a sub-agent's
/// own thread, with the parent's depth + 1, before its runtime starts.
pub fn set_subagent_depth(depth: usize) {
    SUBAGENT_DEPTH.with(|d| d.set(depth));
}

/// RAII bump of [`subagent_depth`] for work that stays on this thread.
///
/// A sub-agent on its own thread uses [`set_subagent_depth`] instead; this
/// remains for in-thread nesting and for tests.
pub struct SubagentDepthGuard(usize);

impl SubagentDepthGuard {
    pub fn enter() -> Self {
        let prev = subagent_depth();
        set_subagent_depth(prev + 1);
        Self(prev)
    }
}

impl Drop for SubagentDepthGuard {
    fn drop(&mut self) {
        // Restore rather than decrement: the child thread may have been handed
        // an absolute depth, and a blind `-1` would not get back to it.
        set_subagent_depth(self.0);
    }
}

#[cfg(test)]
mod subagent_depth_tests {
    use super::{set_subagent_depth, subagent_depth, SubagentDepthGuard};

    #[test]
    fn guard_brackets_depth_and_restores_the_previous_value() {
        let base = subagent_depth();
        {
            let _g = SubagentDepthGuard::enter();
            assert_eq!(subagent_depth(), base + 1);
            {
                let _g2 = SubagentDepthGuard::enter();
                assert_eq!(subagent_depth(), base + 2);
            }
            assert_eq!(subagent_depth(), base + 1);
        }
        assert_eq!(subagent_depth(), base);
    }

    #[test]
    fn depth_is_per_thread_so_siblings_do_not_see_each_other() {
        // The bug this replaced: with a global counter, two concurrent
        // sub-agents each read depth 2 and the second refused to run.
        set_subagent_depth(0);
        let handles: Vec<_> = (0..4)
            .map(|_| {
                std::thread::spawn(|| {
                    // Each sibling is told it is exactly one level down.
                    set_subagent_depth(1);
                    assert_eq!(subagent_depth(), 1);
                    // And a grandchild of this sibling is still refused.
                    let _g = SubagentDepthGuard::enter();
                    subagent_depth()
                })
            })
            .collect();
        for h in handles {
            assert_eq!(h.join().unwrap(), 2);
        }
        // The parent thread never moved.
        assert_eq!(subagent_depth(), 0);
    }
}

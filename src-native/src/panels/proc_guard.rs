//! Bounds for background helpers: retry backoff, one-at-a-time work, subprocess
//! deadlines, and child processes that are killed and reaped with their session.

use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(50);

/// Exponential delay from `base`, doubling up to `max`.
pub struct Backoff {
    base: Duration,
    max: Duration,
    next: Duration,
}

impl Backoff {
    pub const fn new(base: Duration, max: Duration) -> Self {
        Self { base, max, next: base }
    }

    pub fn next_delay(&mut self) -> Duration {
        let delay = self.next;
        self.next = self.next.saturating_mul(2).min(self.max);
        delay
    }

    pub fn reset(&mut self) {
        self.next = self.base;
    }
}

/// Claims `flag` until dropped; `None` while someone else holds it.
pub struct SingleFlight(&'static AtomicBool);

impl SingleFlight {
    pub fn acquire(flag: &'static AtomicBool) -> Option<Self> {
        (!flag.swap(true, Ordering::SeqCst)).then(|| Self(flag))
    }
}

impl Drop for SingleFlight {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

pub fn sleep_unless(delay: Duration, cancelled: &dyn Fn() -> bool) {
    let deadline = Instant::now() + delay;
    while !cancelled() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(POLL));
    }
}

pub fn kill_and_reap(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Run `cmd` with its output discarded, killing it at `timeout` or on cancel.
/// Returns true only for a successful exit.
pub fn run_with_timeout(mut cmd: Command, timeout: Duration, cancelled: &dyn Fn() -> bool) -> bool {
    // Null, not piped: nobody drains a pipe here, so a chatty child would block.
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else { return false };
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline && !cancelled() => std::thread::sleep(POLL),
            _ => {
                kill_and_reap(child);
                return false;
            }
        }
    }
}

/// The child processes of one start/stop cycle. The generation number tells
/// threads from an earlier cycle that they are stale.
pub struct ProcessSession {
    generation: AtomicU64,
    children: Mutex<Vec<Child>>,
}

impl ProcessSession {
    pub const fn new() -> Self {
        Self { generation: AtomicU64::new(0), children: Mutex::new(Vec::new()) }
    }

    /// End the current cycle (kill and reap its children) and open a new one.
    pub fn restart(&self) -> u64 {
        let mut children = self.children.lock().unwrap_or_else(|e| e.into_inner());
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        children.drain(..).for_each(kill_and_reap);
        generation
    }

    pub fn is_current(&self, generation: u64) -> bool {
        self.generation.load(Ordering::SeqCst) == generation
    }

    /// Hand `child` to cycle `generation`. A child arriving after that cycle
    /// ended is killed immediately.
    pub fn adopt(&self, generation: u64, child: Child) {
        let mut children = self.children.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_current(generation) {
            children.push(child);
        } else {
            kill_and_reap(child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_to_the_cap_and_resets() {
        let ms = Duration::from_millis;
        let mut b = Backoff::new(ms(150), ms(500));
        let delays: Vec<_> = (0..4).map(|_| b.next_delay()).collect();
        assert_eq!(delays, [ms(150), ms(300), ms(500), ms(500)]);
        b.reset();
        assert_eq!(b.next_delay(), ms(150));
    }

    #[test]
    fn single_flight_admits_one_holder() {
        static FLAG: AtomicBool = AtomicBool::new(false);
        let first = SingleFlight::acquire(&FLAG);
        assert!(first.is_some());
        assert!(SingleFlight::acquire(&FLAG).is_none());
        drop(first);
        assert!(SingleFlight::acquire(&FLAG).is_some());
    }

    #[cfg(unix)]
    fn sleeper() -> Command {
        let mut cmd = Command::new("sleep");
        cmd.arg("30");
        cmd
    }

    #[cfg(unix)]
    fn is_alive(pid: u32) -> bool {
        // Fails once the process is both dead and reaped.
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    #[cfg(unix)]
    #[test]
    fn a_hung_subprocess_is_killed_at_the_deadline_or_on_cancel() {
        let started = Instant::now();
        assert!(!run_with_timeout(sleeper(), Duration::from_millis(200), &|| false));
        assert!(!run_with_timeout(sleeper(), Duration::from_secs(30), &|| true));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[cfg(unix)]
    #[test]
    fn restart_kills_children_and_rejects_stale_ones() {
        let session = ProcessSession::new();
        let first = session.restart();
        let child = sleeper().spawn().unwrap();
        let pid = child.id();
        session.adopt(first, child);
        assert!(is_alive(pid));

        let second = session.restart();
        assert!(!is_alive(pid));
        assert!(!session.is_current(first) && session.is_current(second));

        let late = sleeper().spawn().unwrap();
        let late_pid = late.id();
        session.adopt(first, late);
        assert!(!is_alive(late_pid));
    }
}

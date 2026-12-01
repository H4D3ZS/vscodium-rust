//! Background-job bookkeeping: status, elapsed time, terminal transitions.
//!
//! Moved out of `panels/jobs.rs`; the panel keeps only its rendering. See the
//! parent module for why.


/// Execution status of a background task or process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobStatus {
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobStatus::Running => "Running",
            JobStatus::Completed => "Completed",
            JobStatus::Failed => "Failed",
            JobStatus::Cancelled => "Cancelled",
        }
    }
}

/// A monitored background process, compiler pass, or agent action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundJob {
    pub id: String,
    pub name: String,
    pub description: String,
    pub progress: u8, // 0..=100
    pub status: JobStatus,
    pub started_at: String,
    /// Unix seconds when the job started, so the panel can show a live elapsed
    /// time. `started_at` alone was a frozen "Just now" string that still read
    /// "Just now" an hour into a build.
    pub started_unix: i64,
    /// Set when the job reaches a terminal state, so a finished job shows how
    /// long it took instead of counting forever.
    pub finished_unix: Option<i64>,
    pub cancellable: bool,
}

impl BackgroundJob {
    /// Seconds this job has been running, or took.
    pub fn elapsed_secs(&self, now: i64) -> i64 {
        let end = self.finished_unix.unwrap_or(now);
        (end - self.started_unix).max(0)
    }

    /// "3s" / "2m 14s" / "1h 05m" — compact enough for a row.
    pub fn elapsed_label(&self, now: i64) -> String {
        let secs = self.elapsed_secs(now);
        if secs < 60 {
            format!("{secs}s")
        } else if secs < 3600 {
            format!("{}m {:02}s", secs / 60, secs % 60)
        } else {
            format!("{}h {:02}m", secs / 3600, (secs % 3600) / 60)
        }
    }
}

/// State for the Background Jobs monitor panel.
#[derive(Clone, Debug)]
pub struct JobsState {
    pub jobs: Vec<BackgroundJob>,
    pub next_id: usize,
}

impl Default for JobsState {
    fn default() -> Self {
        Self {
            jobs: Vec::new(),
            next_id: 1,
        }
    }
}

impl JobsState {
    pub fn running_count(&self) -> usize {
        self.jobs
            .iter()
            .filter(|j| j.status == JobStatus::Running)
            .count()
    }

    pub fn register(&mut self, name: &str, description: &str, cancellable: bool) -> String {
        let id = format!("job-{}", self.next_id);
        self.next_id += 1;
        self.jobs.push(BackgroundJob {
            id: id.clone(),
            name: name.to_string(),
            description: description.to_string(),
            progress: 0,
            status: JobStatus::Running,
            started_at: "Just now".to_string(),
            started_unix: crate::domain::shell::chat_store::now_secs(),
            finished_unix: None,
            cancellable,
        });
        id
    }

    pub fn update(&mut self, id: &str, progress: u8, status: JobStatus) {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
            j.progress = progress.min(100);
            j.status = status;
            j.finished_unix = (status != JobStatus::Running)
                .then(|| crate::domain::shell::chat_store::now_secs());
        }
    }

    pub fn complete(&mut self, id: &str, ok: bool) {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
            j.progress = 100;
            j.status = if ok {
                JobStatus::Completed
            } else {
                JobStatus::Failed
            };
            j.finished_unix = Some(crate::domain::shell::chat_store::now_secs());
        }
    }

    pub fn cancel(&mut self, id: &str) {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
            if j.cancellable && j.status == JobStatus::Running {
                j.status = JobStatus::Cancelled;
                j.finished_unix = Some(crate::domain::shell::chat_store::now_secs());
            }
        }
    }

    pub fn clear_completed(&mut self) {
        self.jobs.retain(|j| j.status == JobStatus::Running);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(started: i64, finished: Option<i64>) -> BackgroundJob {
        BackgroundJob {
            id: "j".into(),
            name: "build".into(),
            description: String::new(),
            progress: 0,
            status: JobStatus::Running,
            started_at: "Just now".into(),
            started_unix: started,
            finished_unix: finished,
            cancellable: true,
        }
    }

    #[test]
    fn elapsed_counts_up_while_running_and_freezes_when_done() {
        let running = job(1_000, None);
        assert_eq!(running.elapsed_secs(1_042), 42);
        // Later "now" means more elapsed — it is live.
        assert_eq!(running.elapsed_secs(1_100), 100);

        let done = job(1_000, Some(1_030));
        // A finished job reports how long it took, whatever the clock says now.
        assert_eq!(done.elapsed_secs(9_999), 30);

        // A clock that jumps backwards must not produce a negative duration.
        assert_eq!(running.elapsed_secs(900), 0);
    }

    #[test]
    fn elapsed_label_scales_with_duration() {
        assert_eq!(job(0, Some(3)).elapsed_label(0), "3s");
        assert_eq!(job(0, Some(134)).elapsed_label(0), "2m 14s");
        assert_eq!(job(0, Some(3_900)).elapsed_label(0), "1h 05m");
    }

    #[test]
    fn terminal_transitions_stamp_the_finish_time() {
        let mut jobs = JobsState::default();
        let id = jobs.register("build", "cargo", true);
        assert!(jobs.jobs[0].finished_unix.is_none());
        assert_eq!(jobs.running_count(), 1);

        jobs.complete(&id, true);
        assert!(jobs.jobs[0].finished_unix.is_some());
        assert_eq!(jobs.running_count(), 0);

        // Cancelling also stops the clock.
        let id2 = jobs.register("index", "kortex", true);
        jobs.cancel(&id2);
        assert!(jobs.jobs[1].finished_unix.is_some());

        // And so does a status update that is not Running.
        let id3 = jobs.register("scan", "vega", false);
        jobs.update(&id3, 50, JobStatus::Failed);
        assert!(jobs.jobs[2].finished_unix.is_some());
        // While a Running update leaves it open.
        let id4 = jobs.register("fetch", "net", false);
        jobs.update(&id4, 10, JobStatus::Running);
        assert!(jobs.jobs[3].finished_unix.is_none());
    }
}

use super::*;

#[derive(Clone)]
pub struct WhiteboardState {
    /// Freehand whiteboard, persisted with the workspace.
    pub board: ::engine::domain::workspace::whiteboard::Board,
    pub color: u32,
    pub width: f32,
    /// A stroke is in progress, so pointer movement extends it.
    pub drawing: bool,
}

#[derive(Clone)]
pub struct AutomationState {
    /// Scheduled agent runs. Loaded from disk at startup; the render tick asks
    /// which are due.
    pub list: Vec<::engine::domain::services::automation::Automation>,
    /// Draft fields for the automations panel.
    pub draft_name: String,
    pub draft_prompt: String,
    pub draft_schedule: String,
    /// Last error from the draft, shown inline rather than as a toast that
    /// disappears before it is read.
    pub draft_error: Option<String>,
    /// Throttles the due-check. Scanning the list every 16ms to compare unix
    /// seconds is pure waste.
    pub checked_at: Option<std::time::Instant>,
}

impl HadesNativeState {
    pub(crate) fn automations_path(&self) -> std::path::PathBuf {
        ::engine::domain::services::automation::automations_path(self.session_dir.as_deref())
    }

    pub fn load_automations(&mut self) {
        self.automation.list =
            ::engine::domain::services::automation::load(&self.automations_path());
    }

    pub fn save_automations(&self) {
        ::engine::domain::services::automation::save(
            &self.automations_path(),
            &self.automation.list,
        );
    }

    /// Add the draft as an automation. Returns the error to show inline when
    /// the schedule or the fields do not make sense — a scheduled run is not
    /// something to create from a half-filled form.
    pub fn add_automation_from_draft(&mut self) -> Result<(), String> {
        use ::engine::domain::services::automation::{Automation, Schedule};

        let name = self.automation.draft_name.trim();
        let prompt = self.automation.draft_prompt.trim();
        if name.is_empty() {
            return Err("Give it a name.".to_string());
        }
        if prompt.is_empty() {
            return Err("Say what the agent should do.".to_string());
        }
        let schedule = Schedule::parse(&self.automation.draft_schedule)?;

        let now = chat_store::now_secs();
        let mut a = Automation::new(name, prompt, schedule, now);
        // Scope to the open project when there is one: a standing instruction
        // about this repo should not run against whatever is open later.
        if self.workspace.is_open && self.workspace.root.is_dir() {
            a.workspace = Some(self.workspace.root.clone());
        }
        self.automation.list.push(a);
        self.save_automations();
        self.automation.draft_name.clear();
        self.automation.draft_prompt.clear();
        self.automation.draft_error = None;
        Ok(())
    }

    pub fn toggle_automation(&mut self, id: &str) {
        if let Some(a) = self.automation.list.iter_mut().find(|a| a.id == id) {
            a.enabled = !a.enabled;
            self.save_automations();
        }
    }

    pub fn remove_automation(&mut self, id: &str) {
        self.automation.list.retain(|a| a.id != id);
        self.save_automations();
    }

    /// Ids of automations due now, at most one per check.
    ///
    /// One at a time on purpose: they share a single local model, and firing
    /// three standing instructions at once would queue three agent loops behind
    /// each other while the user is trying to work.
    pub fn due_automation(&mut self) -> Option<String> {
        // Only worth checking a few times a minute.
        let due_for_check = self
            .automation
            .checked_at
            .map(|t| t.elapsed() >= std::time::Duration::from_secs(20))
            .unwrap_or(true);
        if !due_for_check || self.automation.list.is_empty() {
            return None;
        }
        self.automation.checked_at = Some(std::time::Instant::now());

        // Never start one on top of a turn the user is waiting for.
        if self.chat.thinking {
            return None;
        }

        let now = chat_store::now_secs();
        let id = ::engine::domain::services::automation::due_now(&self.automation.list, now)
            .first()
            .map(|a| a.id.clone())?;
        // Stamp before running: a run that crashes must not re-fire in a loop.
        if let Some(a) = self.automation.list.iter_mut().find(|a| a.id == id) {
            a.mark_ran(now);
        }
        self.save_automations();
        Some(id)
    }

    /// Start the due automation's run, if any. Returns its name so the caller
    /// can say what fired.
    ///
    /// Each run gets its **own** conversation: appending a scheduled run to
    /// whatever the user last had open would interleave machine-initiated work
    /// with theirs and poison that thread's context.
    pub fn run_due_automation(&mut self) -> Option<String> {
        let id = self.due_automation()?;
        let (name, prompt) = self
            .automation
            .list
            .iter()
            .find(|a| a.id == id)
            .map(|a| (a.name.clone(), a.prompt.clone()))?;

        self.create_agent_thread();
        if let Some(t) = self.chat.threads.get_mut(self.chat.active_thread) {
            t.title = format!("Automation: {name}");
        }
        if self.send_ai_prompt(&prompt) {
            self.toast_manager
                .push_info(&format!("Automation \"{name}\" started"));
            Some(name)
        } else {
            None
        }
    }

    pub(crate) fn usage_path(&self) -> std::path::PathBuf {
        usage_stats::usage_path(self.session_dir.as_deref())
    }

    pub fn load_usage(&mut self) {
        self.usage = usage_stats::load(&self.usage_path());
    }

    /// Written on each completed turn rather than per token, so this needs no
    /// debounce of its own — a turn is seconds apart at best.
    pub fn save_usage(&self) {
        usage_stats::save(&self.usage_path(), &self.usage);
    }

    pub fn reset_usage(&mut self) {
        self.usage.clear();
        self.save_usage();
    }

    pub(crate) fn whiteboard_path(&self) -> PathBuf {
        // Per workspace: a board belongs to the project it was drawn for.
        let dir = if self.workspace.is_open && self.workspace.root.is_dir() {
            self.workspace.root.join(".vscodium")
        } else {
            dirs::home_dir().unwrap_or_default().join(".vscodium-rust")
        };
        dir.join("whiteboard.json")
    }

    pub fn whiteboard_begin(&mut self, p: ::engine::domain::workspace::whiteboard::Point) {
        let (c, w) = (self.whiteboard.color, self.whiteboard.width);
        self.whiteboard.board.begin(c, w, p);
        self.whiteboard.drawing = true;
    }

    pub fn whiteboard_end(&mut self) {
        if !self.whiteboard.drawing {
            return;
        }
        self.whiteboard.board.end();
        self.whiteboard.drawing = false;
        // Save per stroke rather than per point: cheap, and a crash loses at
        // most the stroke in progress.
        let _ = self.whiteboard.board.save(&self.whiteboard_path());
    }

    pub fn whiteboard_undo(&mut self) {
        if self.whiteboard.board.undo() {
            let _ = self.whiteboard.board.save(&self.whiteboard_path());
        }
    }

    pub fn whiteboard_clear(&mut self) {
        self.whiteboard.board.clear();
        let _ = self.whiteboard.board.save(&self.whiteboard_path());
    }

    pub fn load_whiteboard(&mut self) {
        self.whiteboard.board =
            ::engine::domain::workspace::whiteboard::Board::load(&self.whiteboard_path());
    }
}

impl Default for AutomationState {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            draft_name: String::new(),
            draft_prompt: String::new(),
            draft_schedule: String::from("daily 09:00"),
            draft_error: None,
            checked_at: None,
        }
    }
}

impl Default for WhiteboardState {
    fn default() -> Self {
        Self {
            board: Default::default(),
            color: 0xe6e7e9,
            width: 0.009,
            drawing: false,
        }
    }
}

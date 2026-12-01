//! State of one Mermaid tab: its diagrams, the active one and the canvas view.

use super::job::{Job, Poller};
use super::outcome::{self, Outcome};
use super::pan_zoom::{PanZoom, ViewBounds};
use std::sync::{Arc, Mutex};
use visual::mermaid::Diagram;

/// Raster scale for the canvas (retina-sharp at 100%).
const CANVAS_SCALE: f32 = 2.0;

pub struct MermaidSession {
    pub title: String,
    pub diagrams: Vec<Diagram>,
    pub active: usize,
    pub show_source: bool,
    pub pz: PanZoom,
    pub bounds: ViewBounds,
    pub poller: Poller,
    pub repairing: bool,
    pub notice: Option<String>,
    /// Render of the active diagram only, so memory stays at one bitmap.
    job: Mutex<Option<Job<Outcome>>>,
}

pub enum View {
    Pending,
    Done(Arc<Outcome>),
}

impl MermaidSession {
    pub fn new(title: String, diagrams: Vec<Diagram>) -> Self {
        Self {
            title,
            diagrams,
            active: 0,
            show_source: false,
            pz: PanZoom::default(),
            bounds: ViewBounds::default(),
            poller: Poller::default(),
            repairing: false,
            notice: None,
            job: Mutex::new(None),
        }
    }

    pub fn code(&self) -> &str {
        self.diagrams
            .get(self.active)
            .map_or("", |d| d.code.as_str())
    }

    pub fn select(&mut self, idx: usize) {
        if idx < self.diagrams.len() && idx != self.active {
            self.active = idx;
            self.reset_view();
        }
    }

    pub fn set_code(&mut self, code: String, notice: &str) {
        if let Some(d) = self.diagrams.get_mut(self.active) {
            d.code = code;
            self.show_source = false;
            self.reset_view();
            self.notice = Some(notice.to_string());
        }
    }

    fn reset_view(&mut self) {
        self.pz.fit();
        self.notice = None;
        if let Ok(mut j) = self.job.lock() {
            *j = None;
        }
    }

    /// The active diagram's render, starting it on first use.
    pub fn view(&self) -> View {
        let Ok(mut slot) = self.job.lock() else {
            return View::Pending;
        };
        if slot.is_none() {
            *slot = outcome::spawn(self.code().to_string(), CANVAS_SCALE);
        }
        match slot.as_ref().and_then(Job::get) {
            Some(o) => View::Done(o),
            None => View::Pending,
        }
    }

    /// Content size for pan/zoom (falls back to a placeholder while loading).
    pub fn content_size(&self) -> (f32, f32) {
        match self.view() {
            View::Done(o) => match &*o {
                Outcome::Ready { natural, .. } => *natural,
                Outcome::Failed(_) => (400.0, 300.0),
            },
            View::Pending => (400.0, 300.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diag(code: &str) -> Diagram {
        Diagram {
            title: "t".into(),
            code: code.into(),
        }
    }

    #[test]
    fn renders_lazily_and_resets_on_switch() {
        let mut s = MermaidSession::new(
            "x".into(),
            vec![diag("flowchart LR\nA-->B"), diag("graph TD\nX-->Y")],
        );
        let mut spins = 0;
        let first = loop {
            if let View::Done(o) = s.view() {
                break o;
            }
            spins += 1;
            assert!(spins < 500, "render never finished");
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert!(matches!(&*first, Outcome::Ready { .. }));
        s.select(1);
        assert_eq!(s.code(), "graph TD\nX-->Y");
        s.select(9);
        assert_eq!(s.active, 1);
        s.set_code("graph TD\nQ-->R".into(), "fixed");
        assert_eq!(s.notice.as_deref(), Some("fixed"));
    }
}

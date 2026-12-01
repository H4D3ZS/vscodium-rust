//! State of one JSON visualisation tab. The tree is parsed on a worker thread;
//! everything derived from it lives behind one mutex so rendering (which only
//! has `&` access) can initialise and cache it lazily.

use super::job::{Job, Poller};
use super::pan_zoom::{PanZoom, ViewBounds};
use gpui_kit::gpui::UniformListScrollHandle;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};
use visual::json::{
    build_graph, flatten_visible, layout_graph, search, Graph, Hit, NodeId, ParseError, Tree,
    VisibleRow,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Tree,
    Graph,
}

pub type Parsed = Result<Tree, ParseError>;

pub struct SearchResult {
    pub query: String,
    pub hits: Vec<Hit>,
    pub more: bool,
}

pub struct Inner {
    pub mode: Mode,
    pub expanded: HashSet<NodeId>,
    pub graph_expanded: HashSet<NodeId>,
    pub rows: Arc<Vec<VisibleRow>>,
    pub rows_truncated: bool,
    pub selected: Option<NodeId>,
    pub hit_cursor: usize,
    ready: bool,
    graph: Option<Arc<Graph>>,
    search: Option<Arc<SearchResult>>,
}

pub struct JsonSession {
    pub pz: PanZoom,
    pub bounds: ViewBounds,
    pub poller: Poller,
    pub scroll: UniformListScrollHandle,
    parsed: Mutex<Option<Job<Parsed>>>,
    /// Source text until the parse finishes (kept so a capped spawn can retry).
    text: Mutex<Option<Arc<String>>>,
    inner: Mutex<Inner>,
}

impl JsonSession {
    pub fn new(text: String) -> Self {
        Self {
            pz: PanZoom::default(),
            bounds: ViewBounds::default(),
            poller: Poller::default(),
            scroll: UniformListScrollHandle::new(),
            parsed: Mutex::new(None),
            text: Mutex::new(Some(Arc::new(text))),
            inner: Mutex::new(Inner {
                mode: Mode::Tree,
                expanded: HashSet::new(),
                graph_expanded: HashSet::new(),
                rows: Arc::new(Vec::new()),
                rows_truncated: false,
                selected: None,
                hit_cursor: 0,
                ready: false,
                graph: None,
                search: None,
            }),
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `None` while parsing; `Some(Err)` when the text is not valid JSON.
    pub fn parsed(&self) -> Option<Arc<Parsed>> {
        let parsed = {
            let mut job = self.parsed.lock().ok()?;
            if job.is_none() {
                let text = self.text.lock().ok()?.clone()?;
                *job = Job::try_spawn(move || Tree::parse(&text));
            }
            job.as_ref()?.get()?
        };
        if let Ok(mut t) = self.text.lock() {
            *t = None;
        }
        let mut inner = self.lock();
        if !inner.ready {
            if let Ok(t) = &*parsed {
                inner.expanded = t.default_expanded(2, 5_000);
                inner.graph_expanded = t.default_expanded(3, 400);
                let (rows, trunc) = flatten_visible(t, &inner.expanded);
                inner.rows = Arc::new(rows);
                inner.rows_truncated = trunc;
            }
            inner.ready = true;
        }
        Some(parsed)
    }

    fn reflow(inner: &mut Inner, t: &Tree) {
        let (rows, trunc) = flatten_visible(t, &inner.expanded);
        inner.rows = Arc::new(rows);
        inner.rows_truncated = trunc;
    }

    pub fn toggle(&self, t: &Tree, id: NodeId) {
        let mut i = self.lock();
        if !i.expanded.remove(&id) {
            i.expanded.insert(id);
        }
        Self::reflow(&mut i, t);
    }

    pub fn set_expanded_depth(&self, t: &Tree, depth: usize) {
        let mut i = self.lock();
        i.expanded = t.default_expanded(depth, 20_000);
        Self::reflow(&mut i, t);
    }

    pub fn toggle_graph(&self, id: NodeId) {
        let mut i = self.lock();
        if !i.graph_expanded.remove(&id) {
            i.graph_expanded.insert(id);
        }
        i.graph = None;
    }

    /// Expand every ancestor of `id`; returns its row index.
    pub fn reveal(&self, t: &Tree, id: NodeId) -> Option<usize> {
        let mut i = self.lock();
        i.expanded.extend(t.ancestors(id));
        Self::reflow(&mut i, t);
        i.selected = Some(id);
        i.rows.iter().position(|r| r.id == id)
    }

    /// Size of the laid-out graph, once built.
    pub fn cached_graph_size(&self) -> Option<(f32, f32)> {
        self.lock()
            .graph
            .as_ref()
            .map(|g| (g.width.max(1.0), g.height.max(1.0)))
    }

    pub fn graph(&self, t: &Tree) -> Arc<Graph> {
        let mut i = self.lock();
        if let Some(g) = &i.graph {
            return g.clone();
        }
        let mut g = build_graph(t, &i.graph_expanded);
        layout_graph(&mut g);
        let g = Arc::new(g);
        i.graph = Some(g.clone());
        g
    }

    /// Cached per query so typing re-searches only when the text changes.
    pub fn search(&self, t: &Tree, query: &str) -> Arc<SearchResult> {
        let mut i = self.lock();
        if let Some(r) = i.search.as_ref().filter(|r| r.query == query) {
            return r.clone();
        }
        let (hits, more) = search(t, query);
        let r = Arc::new(SearchResult {
            query: query.to_string(),
            hits,
            more,
        });
        i.search = Some(r.clone());
        i.hit_cursor = 0;
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(s: &JsonSession) -> Arc<Parsed> {
        for _ in 0..500 {
            if let Some(p) = s.parsed() {
                return p;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("parse never finished");
    }

    #[test]
    fn lazy_init_toggle_reveal_and_search() {
        let s = JsonSession::new(r#"{"a":{"b":{"c":{"d":[1,2,{"needle":1}]}}}}"#.into());
        let p = wait(&s);
        let t = p.as_ref().as_ref().unwrap();
        let before = s.lock().rows.len();
        assert!(before >= 3 && before < t.len());
        let r = s.search(t, "needle");
        assert_eq!(r.hits.len(), 1);
        let row = s.reveal(t, r.hits[0].id).unwrap();
        assert_eq!(s.lock().rows[row].id, r.hits[0].id);
        assert!(s.lock().rows.len() > before);
        let root_collapsed = {
            s.toggle(t, 0);
            s.lock().rows.len()
        };
        assert_eq!(root_collapsed, 1);
        assert!(s.graph(t).nodes.len() >= 2);
    }

    #[test]
    fn invalid_json_reports_error() {
        let s = JsonSession::new("{oops".into());
        assert!(wait(&s).is_err());
    }
}

//! Facade: associate a document with a schema, load it once (with remote refs)
//! and hand out validation, completion and hover.

use crate::assoc::{Associations, SchemaRef};
use crate::fetch::HttpLoader;
use crate::loader::{load_wanted, parse_schema_text, BundledLoader, Chain, FileLoader, Loader};
use crate::registry::Registry;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_CACHED: usize = 32;
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// A schema loaded with everything it references.
#[derive(Clone)]
pub struct LoadedSchema {
    pub uri: String,
    pub registry: Arc<Registry>,
}

pub struct SchemaEngine {
    pub assoc: Associations,
    loader: Box<dyn Loader>,
    cache: Mutex<HashMap<String, (Instant, Result<LoadedSchema, String>)>>,
}

/// Bundled metaschemas, local files, then (when `offline` is false) cached HTTPS.
pub fn default_loader(cache_dir: Option<PathBuf>, offline: bool) -> Box<dyn Loader> {
    let mut http = HttpLoader::new(cache_dir);
    http.offline = offline;
    Box::new(Chain(vec![Box::new(BundledLoader), Box::new(FileLoader), Box::new(http)]))
}

impl SchemaEngine {
    pub fn new(assoc: Associations, loader: Box<dyn Loader>) -> Self {
        Self { assoc, loader, cache: Mutex::new(HashMap::new()) }
    }

    /// True when `load` for this schema would not touch the network or disk.
    pub fn is_loaded(&self, r: &SchemaRef) -> bool {
        self.cache.lock().map(|c| c.get(&r.uri).is_some_and(|(t, v)| v.is_ok() || t.elapsed() < RETRY_AFTER)).unwrap_or(false)
    }

    pub fn load(&self, r: &SchemaRef) -> Result<LoadedSchema, String> {
        if let Ok(c) = self.cache.lock() {
            if let Some((t, res)) = c.get(&r.uri) {
                if res.is_ok() || t.elapsed() < RETRY_AFTER {
                    return res.clone();
                }
            }
        }
        let res = self.build(r);
        if let Ok(mut c) = self.cache.lock() {
            if c.len() >= MAX_CACHED {
                let oldest = c.iter().min_by_key(|(_, (t, _))| *t).map(|(k, _)| k.clone());
                if let Some(k) = oldest {
                    c.remove(&k);
                }
            }
            c.insert(r.uri.clone(), (Instant::now(), res.clone()));
        }
        res
    }

    fn build(&self, r: &SchemaRef) -> Result<LoadedSchema, String> {
        let value = match &r.inline {
            Some(v) => v.clone(),
            None => parse_schema_text(&self.loader.load(&r.uri)?)?,
        };
        let mut reg = Registry::new();
        reg.add(&r.uri, value)?;
        let _unresolved = load_wanted(&mut reg, self.loader.as_ref());
        Ok(LoadedSchema { uri: r.uri.clone(), registry: Arc::new(reg) })
    }

    /// Drop cached schemas (settings changed, schema file saved).
    pub fn invalidate(&self) {
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
    }
}

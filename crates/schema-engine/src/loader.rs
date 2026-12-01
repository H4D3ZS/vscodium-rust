//! Where schema documents come from: bundled metaschemas, local files, the network.

use crate::registry::Registry;
use serde_json::Value;

pub trait Loader: Send + Sync {
    /// Raw text of the document at `uri`.
    fn load(&self, uri: &str) -> Result<String, String>;
}

macro_rules! meta {
    ($($uri:literal => $file:literal),* $(,)?) => {
        const BUNDLED: &[(&str, &str)] = &[$(($uri, include_str!(concat!("../data/metaschema/", $file)))),*];
    };
}

meta! {
    "http://json-schema.org/draft-04/schema" => "draft-04.json",
    "http://json-schema.org/draft-06/schema" => "draft-06.json",
    "http://json-schema.org/draft-07/schema" => "draft-07.json",
    "https://json-schema.org/draft/2019-09/schema" => "2019-09.json",
    "https://json-schema.org/draft/2019-09/meta/core" => "2019-09-core.json",
    "https://json-schema.org/draft/2019-09/meta/applicator" => "2019-09-applicator.json",
    "https://json-schema.org/draft/2019-09/meta/validation" => "2019-09-validation.json",
    "https://json-schema.org/draft/2019-09/meta/meta-data" => "2019-09-meta-data.json",
    "https://json-schema.org/draft/2019-09/meta/format" => "2019-09-format.json",
    "https://json-schema.org/draft/2019-09/meta/content" => "2019-09-content.json",
    "https://json-schema.org/draft/2020-12/schema" => "2020-12.json",
    "https://json-schema.org/draft/2020-12/meta/core" => "2020-12-core.json",
    "https://json-schema.org/draft/2020-12/meta/applicator" => "2020-12-applicator.json",
    "https://json-schema.org/draft/2020-12/meta/validation" => "2020-12-validation.json",
    "https://json-schema.org/draft/2020-12/meta/meta-data" => "2020-12-meta-data.json",
    "https://json-schema.org/draft/2020-12/meta/unevaluated" => "2020-12-unevaluated.json",
    "https://json-schema.org/draft/2020-12/meta/format-annotation" => "2020-12-format-annotation.json",
    "https://json-schema.org/draft/2020-12/meta/content" => "2020-12-content.json",
}

/// Metaschemas shipped in the binary; never touches the network.
pub struct BundledLoader;

impl Loader for BundledLoader {
    fn load(&self, uri: &str) -> Result<String, String> {
        let key = uri.split_once('#').map_or(uri, |(u, _)| u);
        BUNDLED.iter().find(|(u, _)| *u == key).map(|(_, t)| (*t).to_string()).ok_or_else(|| format!("no bundled schema {key}"))
    }
}

/// `file://` documents (workspace schemas), size-capped.
pub struct FileLoader;

impl Loader for FileLoader {
    fn load(&self, uri: &str) -> Result<String, String> {
        let url = url::Url::parse(uri).map_err(|e| e.to_string())?;
        if url.scheme() != "file" {
            return Err("not a file URI".into());
        }
        let path = url.to_file_path().map_err(|()| "bad file URI".to_string())?;
        let len = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
        if len > 8 * 1024 * 1024 {
            return Err(format!("{uri} is larger than 8 MiB"));
        }
        std::fs::read_to_string(path).map_err(|e| e.to_string())
    }
}

/// Tries each loader in order.
pub struct Chain(pub Vec<Box<dyn Loader>>);

impl Loader for Chain {
    fn load(&self, uri: &str) -> Result<String, String> {
        let mut last = format!("no loader for {uri}");
        for l in &self.0 {
            match l.load(uri) {
                Ok(t) => return Ok(t),
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

/// Parse schema text leniently (comments and trailing commas allowed).
pub fn parse_schema_text(text: &str) -> Result<Value, String> {
    let p = crate::json_parser::parse(text, crate::json_parser::Options::JSONC);
    match (p.root, p.errors.first()) {
        (Some(root), None) => Ok(root.to_value()),
        (_, Some(e)) => Err(format!("invalid schema JSON at byte {}: {}", e.start, e.message)),
        (None, None) => Err("empty schema document".into()),
    }
}

/// Load every not-yet-known remote `$ref` target, transitively, within the
/// registry's document cap. Failures are skipped: the ref simply stays unresolved.
pub fn load_wanted(reg: &mut Registry, loader: &dyn Loader) -> Vec<String> {
    let mut failures = Vec::new();
    for _round in 0..8 {
        let wanted = reg.take_wanted();
        if wanted.is_empty() {
            break;
        }
        for uri in wanted {
            let res = loader.load(&uri).and_then(|t| parse_schema_text(&t)).and_then(|v| reg.add(&uri, v));
            if let Err(e) = res {
                failures.push(format!("{uri}: {e}"));
            }
        }
    }
    failures
}

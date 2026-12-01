//! JSON Schema dialects and the keyword layout that differs between them.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Dialect {
    Draft4,
    Draft6,
    Draft7,
    Draft2019,
    Draft2020,
}

impl Dialect {
    /// Dialect named by a `$schema` URI, if recognised.
    pub fn from_uri(uri: &str) -> Option<Dialect> {
        let u = uri.to_ascii_lowercase();
        let pairs = [
            ("draft-04", Dialect::Draft4),
            ("draft-06", Dialect::Draft6),
            ("draft-07", Dialect::Draft7),
            ("2019-09", Dialect::Draft2019),
            ("2020-12", Dialect::Draft2020),
        ];
        pairs.iter().find(|(k, _)| u.contains(k)).map(|(_, d)| *d)
    }

    pub fn of_schema(schema: &Value) -> Option<Dialect> {
        schema.get("$schema").and_then(Value::as_str).and_then(Dialect::from_uri)
    }

    /// Keyword that names a subschema's own URI.
    pub fn id_keyword(self) -> &'static str {
        if self == Dialect::Draft4 {
            "id"
        } else {
            "$id"
        }
    }

    /// Draft 4 to 7 ignore keywords next to `$ref`.
    pub fn ref_overrides_siblings(self) -> bool {
        self <= Dialect::Draft7
    }

    /// `items` is an array of tuple schemas (before 2020-12).
    pub fn tuple_items_keyword(self) -> bool {
        self < Dialect::Draft2020
    }
}

/// Keywords whose value is one subschema.
pub const SINGLE: &[&str] = &[
    "additionalProperties",
    "additionalItems",
    "items",
    "contains",
    "propertyNames",
    "not",
    "if",
    "then",
    "else",
    "unevaluatedItems",
    "unevaluatedProperties",
    "contentSchema",
];
/// Keywords whose value is an array of subschemas.
pub const LISTS: &[&str] = &["allOf", "anyOf", "oneOf", "prefixItems", "items"];
/// Keywords whose value is a map name -> subschema.
pub const MAPS: &[&str] = &[
    "properties",
    "patternProperties",
    "dependentSchemas",
    "$defs",
    "definitions",
    "dependencies",
];

/// Call `f(pointer_segments, subschema)` for each direct subschema of `schema`.
pub fn for_each_subschema<'a>(schema: &'a Value, f: &mut dyn FnMut(Vec<String>, &'a Value)) {
    let Some(obj) = schema.as_object() else { return };
    for k in SINGLE {
        if let Some(v) = obj.get(*k).filter(|v| v.is_object() || v.is_boolean()) {
            f(vec![(*k).to_string()], v);
        }
    }
    for k in LISTS {
        if let Some(arr) = obj.get(*k).and_then(Value::as_array) {
            for (i, v) in arr.iter().enumerate() {
                f(vec![(*k).to_string(), i.to_string()], v);
            }
        }
    }
    for k in MAPS {
        if let Some(m) = obj.get(*k).and_then(Value::as_object) {
            for (name, v) in m.iter().filter(|(_, v)| v.is_object() || v.is_boolean()) {
                f(vec![(*k).to_string(), name.clone()], v);
            }
        }
    }
}

/// RFC 6901 pointer from segments.
pub fn pointer(segs: &[String]) -> String {
    segs.iter().fold(String::new(), |acc, s| format!("{acc}/{}", s.replace('~', "~0").replace('/', "~1")))
}

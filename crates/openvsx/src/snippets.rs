//! Declarative VSIX snippets, parsed without loading executable extension code.

use crate::assets::{asset_path, load_json};
use crate::{manifest::SnippetContribution, Error, Result};
use serde::Deserialize;
use std::path::Path;

#[derive(Debug)]
pub struct Snippet {
    /// Empty for a global snippet available in every language.
    pub languages: Vec<String>,
    pub prefixes: Vec<String>,
    pub description: String,
    pub body: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Text {
    Single(String),
    Multiple(Vec<String>),
}

impl Text {
    fn list(self) -> Vec<String> {
        match self {
            Self::Single(value) => vec![value],
            Self::Multiple(values) => values,
        }
    }
}

#[derive(Deserialize)]
struct Definition {
    scope: Option<String>,
    prefix: Option<Text>,
    description: Option<Text>,
    body: Text,
}

pub fn load(directory: &Path, contribution: &SnippetContribution) -> Result<Vec<Snippet>> {
    let root = directory.canonicalize()?;
    let path = asset_path(&root, &root, Path::new(&contribution.path))?;
    let value = load_json(&path)?;
    let Some(definitions) = value.as_object() else {
        return Err(Error::Invalid("snippet file must contain an object".into()));
    };
    let mut snippets = Vec::new();
    for (name, value) in definitions {
        let Ok(definition) = Definition::deserialize(value) else {
            continue;
        };
        let language = contribution.language.trim();
        let languages = if language.is_empty() {
            definition
                .scope
                .as_deref()
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|scope| !scope.is_empty())
                .map(str::to_ascii_lowercase)
                .collect()
        } else {
            vec![language.to_ascii_lowercase()]
        };
        let mut prefixes = definition
            .prefix
            .map(Text::list)
            .unwrap_or_else(|| vec![name.clone()]);
        prefixes.retain(|prefix| !prefix.trim().is_empty());
        if !prefixes.is_empty() {
            snippets.push(Snippet {
                languages,
                prefixes,
                description: definition
                    .description
                    .map(|text| text.list().join("\n"))
                    .unwrap_or_else(|| name.clone()),
                body: definition.body.list().join("\n"),
            });
        }
    }
    Ok(snippets)
}

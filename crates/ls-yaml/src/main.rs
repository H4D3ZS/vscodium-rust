//! `vscodium-yaml-ls`: YAML language server over stdio.

use ls_yaml::YamlLanguage;
use std::sync::Arc;

fn main() {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("vscodium-yaml-ls {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if let Err(e) = schema_engine::lsp::run_stdio(Arc::new(YamlLanguage)) {
        eprintln!("vscodium-yaml-ls: {e}");
        std::process::exit(1);
    }
}

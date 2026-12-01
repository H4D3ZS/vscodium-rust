//! `vscodium-json-ls`: JSON language server over stdio.

use ls_json::JsonLanguage;
use std::sync::Arc;

fn main() {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("vscodium-json-ls {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if let Err(e) = schema_engine::lsp::run_stdio(Arc::new(JsonLanguage)) {
        eprintln!("vscodium-json-ls: {e}");
        std::process::exit(1);
    }
}

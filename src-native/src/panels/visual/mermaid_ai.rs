//! "Repair with AI": feed parser errors to the local model and retry.

use ::engine::domain::ai::local_runtime::manager;
use visual::mermaid::{repair_with_model, Diag, MAX_MODEL_RETRIES};

/// Max tokens for a corrected diagram.
const REPLY_TOKENS: u32 = 2048;

/// Blocking; run it off the UI thread.
pub fn repair_blocking(src: &str, errors: &[Diag]) -> Result<String, String> {
    let ai =
        manager::active().ok_or("No local model is running. Start one from the Local AI panel.")?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let mut transport_error = None;
    let result = repair_with_model(
        src,
        errors,
        |prompt| match rt.block_on(manager::chat(&ai, prompt, REPLY_TOKENS)) {
            Ok(text) => text,
            Err(e) => {
                transport_error = Some(e);
                String::new()
            }
        },
        MAX_MODEL_RETRIES,
    );
    match result {
        Ok(code) => Ok(code),
        Err(diags) => Err(transport_error.unwrap_or_else(|| {
            let first = diags.first().map(|d| d.to_string()).unwrap_or_default();
            format!("The model could not produce valid Mermaid ({first})")
        })),
    }
}

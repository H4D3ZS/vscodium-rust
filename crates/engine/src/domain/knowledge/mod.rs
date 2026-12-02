//! Local reference knowledge. Everything served from here is untrusted DATA for
//! the model or the user to read; none of it is ever loaded as instructions.

pub mod bounty_kb;
pub(crate) mod workspace_notes;

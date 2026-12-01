//! A POSIX shell, in Rust, bundled with the IDE.
//!
//! The terminal used to need a POSIX shell to already exist on the machine. On
//! macOS and Linux that is fine; on Windows it meant either the portable Git
//! for Windows tree or a fall back to PowerShell — a different language, where
//! every `ls | grep`, `rm -rf build` and `export FOO=1` an agent or a project
//! script writes means something else or nothing at all.
//!
//! So the shell ships with the IDE instead, written here, identical on every
//! platform and depending on nothing outside this binary.
//!
//! **What this is not.** Not a complete bash or zsh: those are each ~200k lines
//! of C, most of it the interactive layer (zle, programmable completion,
//! history expansion) and bash-specific extensions (arrays, coprocesses,
//! `[[ ]]` with regex). This implements the POSIX `sh` language as bash and zsh
//! accept it for non-interactive use — the surface that scripts and agents
//! actually write — and says so rather than pretending otherwise.
//!
//! Layers:
//!
//! - [`lexer`] — quoting and word structure. Quoting is resolved into *parts*
//!   rather than text, because whether a `*` globs and whether an expansion is
//!   field-split both depend on how it was written.
//! - [`parser`] — the grammar: pipelines, `&&`/`||` chains, redirections,
//!   subshells, `if`/`while`/`for`/`case` and functions.
//! - [`pattern`] — `*`, `?` and `[...]`, shared by globbing, `case` and the
//!   `${v#pat}` strips so all three agree on what a pattern means.
//! - [`arith`] — `$(( ... ))`, integer only, with C precedence.
//! - [`brace`] — `{a,b}` and `{1..9}`, before any other expansion.

pub mod arith;
pub mod brace;
pub mod builtins;
pub mod exec;
pub mod expand;
pub mod lexer;
pub mod parser;
pub mod pattern;

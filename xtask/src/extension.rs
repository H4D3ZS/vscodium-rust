//! `cargo xtask pack-extension <dir> [--out <file>]`: zips an extension's Rust
//! source into `<id>-<version>.rs-vsix`, writing the source-tree sha256 into
//! the packed `extension.toml`. Nothing is compiled; the IDE builds it locally
//! after the user approves it.

use std::path::{Path, PathBuf};

use extension_protocol::package::pack;

pub fn pack_extension(root: &Path, args: &[String]) {
    let mut dir = None;
    let mut out = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => out = it.next().map(PathBuf::from),
            other => dir = Some(PathBuf::from(other)),
        }
    }
    let Some(dir) = dir else {
        eprintln!("usage: cargo xtask pack-extension <dir> [--out <file.rs-vsix>]");
        std::process::exit(2);
    };
    let dir = if dir.is_absolute() { dir } else { root.join(dir) };
    let manifest = match extension_protocol::package::Manifest::load(&dir) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{}: {e}", dir.display());
            std::process::exit(1);
        }
    };
    let out = out.unwrap_or_else(|| dir.join(format!("{}-{}.rs-vsix", manifest.id, manifest.version)));
    match pack(&dir, &out) {
        Ok(m) => println!("packed {} (source sha256 {})", out.display(), m.sha256),
        Err(e) => {
            eprintln!("pack failed: {e}");
            std::process::exit(1);
        }
    }
}

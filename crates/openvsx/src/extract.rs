//! Safe `.vsix` (zip) extraction. Mirrors the rules of the engine's
//! `local_runtime/archive.rs` (no traversal, no symlinks, no SUID/SGID/sticky), plus entry
//! and expanded-size caps against zip bombs. Only the `extension/` subtree is unpacked.

use crate::{Error, Result};
use std::io::Read;
use std::path::Path;

pub const MAX_ENTRIES: usize = 20_000;
pub const MAX_EXPANDED: u64 = 1024 * 1024 * 1024;

pub fn extract_vsix(archive: &Path, dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| Error::Unsafe(e.to_string()))?;
    if zip.len() > MAX_ENTRIES {
        return Err(Error::Unsafe(format!("{} entries", zip.len())));
    }
    let mut expanded = 0u64;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(|e| Error::Unsafe(e.to_string()))?;
        // `enclosed_name` rejects `..` and absolute paths (zip-slip).
        let Some(rel) = entry.enclosed_name() else { continue };
        let Ok(rel) = rel.strip_prefix("extension") else { continue };
        if rel.as_os_str().is_empty() || entry.is_symlink() {
            continue;
        }
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        expanded += entry.size();
        if expanded > MAX_EXPANDED {
            return Err(Error::Unsafe("expanded size over cap".into()));
        }
        write_entry(entry, &out)?;
    }
    Ok(())
}

fn write_entry(mut entry: zip::read::ZipFile<'_, std::fs::File>, out: &Path) -> Result<()> {
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Replace a pre-existing symlink rather than writing through it.
    if std::fs::symlink_metadata(out).is_ok_and(|m| m.file_type().is_symlink()) {
        std::fs::remove_file(out)?;
    }
    let declared = entry.size();
    let mut f = std::fs::File::create(out)?;
    // Header sizes can lie: bound the actual bytes read.
    let copied = std::io::copy(&mut (&mut entry).take(declared.saturating_add(1)), &mut f)?;
    if copied > declared {
        return Err(Error::Unsafe("entry larger than declared".into()));
    }
    #[cfg(unix)]
    if let Some(mode) = entry.unix_mode() {
        use std::os::unix::fs::PermissionsExt;
        // Strip SUID/SGID/sticky; keep rwx only.
        std::fs::set_permissions(out, std::fs::Permissions::from_mode(mode & 0o777))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    pub fn make(path: &Path, entries: &[(&str, &[u8], u32)]) {
        let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (n, body, mode) in entries {
            let o = zip::write::SimpleFileOptions::default().unix_permissions(*mode);
            w.start_file(*n, o).unwrap();
            w.write_all(body).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn extracts_extension_subtree_and_blocks_escape() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("x.vsix");
        make(&a, &[
            ("extension/package.json", b"{}", 0o644),
            ("extension/server/bin", b"x", 0o4755),
            ("extension/../../evil", b"x", 0o644),
            ("[Content_Types].xml", b"x", 0o644),
        ]);
        let out = d.path().join("out");
        extract_vsix(&a, &out).unwrap();
        assert!(out.join("package.json").is_file());
        assert!(!out.join("[Content_Types].xml").exists());
        assert!(!d.path().join("evil").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let m = std::fs::metadata(out.join("server/bin")).unwrap().permissions().mode();
            assert_eq!(m & 0o7000, 0, "SUID must be stripped");
            assert_eq!(m & 0o111, 0o111);
        }
    }

    #[test]
    fn skips_symlink_entries() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("x.vsix");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&a).unwrap());
        w.add_symlink("extension/link", "/etc/passwd", zip::write::SimpleFileOptions::default()).unwrap();
        w.finish().unwrap();
        let out = d.path().join("out");
        extract_vsix(&a, &out).unwrap();
        assert!(std::fs::symlink_metadata(out.join("link")).is_err());
    }
}

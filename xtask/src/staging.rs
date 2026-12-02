use std::{fs, io, path::Path};

/// macOS caches executable signatures by file identity. Publish the new copy
/// at the destination only after copying it to a fresh inode.
pub(crate) fn copy_for_release(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let dir = to
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let staged = tempfile::NamedTempFile::new_in(dir)?;
        fs::copy(from, staged.path())?;
        staged.persist(to).map_err(|err| err.error)?;
    }
    #[cfg(not(target_os = "macos"))]
    fs::copy(from, to)?;
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    #[test]
    fn releases_replace_the_inode_and_preserve_executable_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("build");
        let target = dir.path().join("installed");
        fs::write(&source, "new executable").unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(&target, "old executable").unwrap();
        let mut old = fs::File::open(&target).unwrap();

        copy_for_release(&source, &target).unwrap();

        let metadata = fs::metadata(&target).unwrap();
        assert_ne!(old.metadata().unwrap().ino(), metadata.ino());
        assert_eq!(metadata.mode() & 0o777, 0o755);
        assert_eq!(fs::read_to_string(&target).unwrap(), "new executable");
        let mut contents = String::new();
        old.read_to_string(&mut contents).unwrap();
        assert_eq!(contents, "old executable");
    }
}

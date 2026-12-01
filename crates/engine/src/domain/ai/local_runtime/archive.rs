//! Extracting release archives (`.zip`, `.tar.gz`) safely.

use std::path::Path;

pub fn extract(archive: &Path, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let name = archive.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    if name.ends_with(".zip") {
        extract_zip(file, dest)
    } else if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        tar::Archive::new(flate2::read::GzDecoder::new(file)).unpack(dest).map_err(|e| e.to_string())
    } else {
        Err(format!("unsupported archive: {name}"))
    }
}

fn extract_zip(file: std::fs::File, dest: &Path) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        // `enclosed_name` rejects `..` and absolute paths (zip-slip).
        let Some(rel) = entry.enclosed_name().map(Path::to_path_buf) else { continue };
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut f = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut f).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode));
        }
    }
    Ok(())
}

/// First regular file named `name` under `root` (archives nest it a level down).
pub fn find_file(root: &Path, name: &str) -> Option<std::path::PathBuf> {
    walkdir::WalkDir::new(root)
        .max_depth(4)
        .into_iter()
        .filter_map(Result::ok)
        .find(|e| e.file_type().is_file() && e.file_name() == name)
        .map(|e| e.into_path())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn tar_gz_round_trip_keeps_exec_bit() {
        let dir = tempfile::tempdir().unwrap();
        let arc = dir.path().join("x.tar.gz");
        let gz = flate2::write::GzEncoder::new(std::fs::File::create(&arc).unwrap(), flate2::Compression::fast());
        let mut b = tar::Builder::new(gz);
        let body = b"#!/bin/sh\n";
        let mut h = tar::Header::new_gnu();
        h.set_size(body.len() as u64);
        h.set_mode(0o755);
        h.set_cksum();
        b.append_data(&mut h, "top/tool", &body[..]).unwrap();
        b.into_inner().unwrap().finish().unwrap();

        let out = dir.path().join("out");
        extract(&arc, &out).unwrap();
        let found = find_file(&out, "tool").unwrap();
        assert!(found.ends_with("top/tool"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&found).unwrap().permissions().mode() & 0o111, 0o111);
        }
    }

    #[test]
    fn zip_extracts_and_rejects_path_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let arc = dir.path().join("x.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&arc).unwrap());
        let opts = zip::write::FileOptions::default().unix_permissions(0o755);
        w.start_file("tool", opts).unwrap();
        w.write_all(b"x").unwrap();
        w.start_file("../evil.txt", opts).unwrap();
        w.write_all(b"x").unwrap();
        w.finish().unwrap();

        let out = dir.path().join("out");
        extract(&arc, &out).unwrap();
        assert!(find_file(&out, "tool").is_some());
        assert!(!dir.path().join("evil.txt").exists());
    }

    #[test]
    fn unknown_archive_type_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.7z");
        std::fs::write(&f, b"x").unwrap();
        assert!(extract(&f, &dir.path().join("o")).is_err());
    }
}

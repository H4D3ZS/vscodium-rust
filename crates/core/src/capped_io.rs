//! File reads that check the size before reading anything.

use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind, Read};
use std::path::Path;

/// How much of a file is inspected for NUL bytes before treating it as text.
const BINARY_SNIFF_BYTES: usize = 8 * 1024;

fn check_file(metadata: Metadata, max: u64) -> io::Result<()> {
    if !metadata.is_file() {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "not a regular file",
        ));
    }
    let len = metadata.len();
    if len > max {
        return Err(oversized_file(max));
    }
    Ok(())
}

fn oversized_file(max: u64) -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        format!("file exceeds {max} byte limit"),
    )
}

/// Read a UTF-8 file, refusing anything over `max` bytes.
pub fn read_text_capped(path: &Path, max: u64) -> io::Result<String> {
    String::from_utf8(read_bytes_capped(path, max)?)
        .map_err(|error| io::Error::new(ErrorKind::InvalidData, error.utf8_error()))
}

/// Read raw bytes, refusing anything over `max` bytes.
pub fn read_bytes_capped(path: &Path, max: u64) -> io::Result<Vec<u8>> {
    check_file(fs::metadata(path)?, max)?;
    let file = File::open(path)?;
    check_file(file.metadata()?, max)?;
    let mut bytes = Vec::new();
    file.take(max.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(oversized_file(max));
    }
    Ok(bytes)
}

/// A file's text, for searching. `None` for anything not worth searching: not a
/// regular file, over `max`, binary, or not UTF-8. Size is checked first.
pub fn read_searchable_text(path: &Path, max: u64) -> Option<String> {
    let bytes = read_bytes_capped(path, max).ok()?;
    if bytes[..bytes.len().min(BINARY_SNIFF_BYTES)].contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capped_reads_refuse_large_files_and_searchable_skips_binary() {
        let dir = std::env::temp_dir().join(format!("core-kit-io-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let text = write("a.txt", "héllo".as_bytes());
        let binary = write("a.bin", b"ab\0cd");
        let large = write("a.log", &[b'a'; 11]);

        assert_eq!(read_text_capped(&text, 10).unwrap(), "héllo");
        assert!(read_text_capped(&large, 10).is_err());
        assert!(read_bytes_capped(&large, 10).is_err());
        assert_eq!(read_bytes_capped(&binary, 10).unwrap().len(), 5);
        assert_eq!(read_text_capped(&text, 6).unwrap(), "héllo");
        assert_eq!(
            read_bytes_capped(&dir, 10).unwrap_err().kind(),
            ErrorKind::InvalidInput
        );
        assert_eq!(read_searchable_text(&text, 10).as_deref(), Some("héllo"));
        assert_eq!(read_searchable_text(&binary, 10), None);
        assert_eq!(read_searchable_text(&large, 10), None);
        assert_eq!(read_searchable_text(&dir, 10), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn capped_reads_refuse_devices() {
        assert_eq!(
            read_text_capped(Path::new("/dev/null"), 64)
                .unwrap_err()
                .kind(),
            ErrorKind::InvalidInput
        );
    }
}

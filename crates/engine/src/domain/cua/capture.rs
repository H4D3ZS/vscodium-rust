//! Screen capture for Computer Use.
//!
//! Shelling out to the platform's own tool rather than taking a capture crate:
//! every desktop already ships one, they handle multi-monitor and HiDPI
//! correctly, and macOS routes them through the Screen Recording permission
//! prompt the user should see. The cost is a process spawn per frame, which is
//! irrelevant next to a model's thinking time.
//!
//! The PNG header parsing here is pure, so the dimensions a model reasons about
//! are covered by tests even though the capture itself cannot be.

use std::path::PathBuf;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

/// Width and height from a PNG's IHDR chunk.
///
/// The agent scales coordinates against these, so a wrong answer here puts
/// clicks in the wrong place. Returns `None` for anything that is not a PNG
/// rather than guessing.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const MAGIC: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    // 8 magic + 4 length + 4 "IHDR" + 8 dimensions
    if bytes.len() < 24 || !bytes.starts_with(MAGIC) || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    // A zero dimension is a malformed header, not a 0-pixel screen.
    (w > 0 && h > 0).then_some((w, h))
}

fn temp_png() -> PathBuf {
    let name = format!(
        "kortex-cua-{}-{}.png",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    std::env::temp_dir().join(name)
}

/// Capture the whole screen as a base64 PNG.
///
/// The image is returned inline because that is what a vision model consumes;
/// the temp file is removed either way, including when the capture tool fails
/// half-way and leaves a truncated file behind.
pub fn screenshot() -> Result<Value> {
    let path = temp_png();
    let outcome = run_capture(&path);
    let read = outcome.and_then(|()| {
        std::fs::read(&path).map_err(|e| anyhow!("capture produced no readable file: {e}"))
    });
    let _ = std::fs::remove_file(&path);
    let bytes = read?;

    if bytes.is_empty() {
        return Err(anyhow!("capture produced an empty file"));
    }
    let (width, height) = png_size(&bytes).ok_or_else(|| {
        anyhow!("capture produced {} bytes that are not a PNG", bytes.len())
    })?;

    Ok(json!({
        "status": "success",
        "format": "png",
        "width": width,
        "height": height,
        "bytes": bytes.len(),
        "image_base64": base64_encode(&bytes),
    }))
}

#[cfg(target_os = "macos")]
fn run_capture(path: &std::path::Path) -> Result<()> {
    // -x: no shutter sound. The first call raises the Screen Recording prompt;
    // until it is granted this writes a black or empty image rather than
    // failing, which is why the caller checks the PNG rather than the exit code
    // alone.
    let out = std::process::Command::new("screencapture")
        .args(["-x", "-t", "png"])
        .arg(path)
        .output()
        .map_err(|e| anyhow!("screencapture not available: {e}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "screencapture failed: {}. Grant Screen Recording in System Settings → \
             Privacy & Security.",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn run_capture(path: &std::path::Path) -> Result<()> {
    // CopyFromScreen over the virtual screen, so a multi-monitor desktop comes
    // back whole instead of just the primary display.
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
         $b = [System.Windows.Forms.SystemInformation]::VirtualScreen; \
         $bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height; \
         $g = [System.Drawing.Graphics]::FromImage($bmp); \
         $g.CopyFromScreen($b.Left, $b.Top, 0, 0, $bmp.Size); \
         $bmp.Save('{}', [System.Drawing.Imaging.ImageFormat]::Png); \
         $g.Dispose(); $bmp.Dispose()",
        path.display()
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| anyhow!("powershell not available: {e}"))?;
    if !out.status.success() {
        return Err(anyhow!(
            "screen capture failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn run_capture(path: &std::path::Path) -> Result<()> {
    // Wayland first (`grim`), then the X11 tools, because a Wayland session
    // running Xwayland will happily give `import` a black frame.
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let candidates: &[(&str, &[&str])] = if wayland {
        &[
            ("grim", &[]),
            ("import", &["-window", "root"]),
            ("scrot", &["-o"]),
        ]
    } else {
        &[
            ("import", &["-window", "root"]),
            ("scrot", &["-o"]),
            ("grim", &[]),
        ]
    };

    let mut tried = Vec::new();
    for (bin, args) in candidates {
        match std::process::Command::new(bin).args(*args).arg(path).output() {
            Ok(out) if out.status.success() => return Ok(()),
            Ok(out) => tried.push(format!(
                "{bin}: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            )),
            Err(e) => tried.push(format!("{bin}: {e}")),
        }
    }
    Err(anyhow!(
        "no working screen capture tool. Install grim (Wayland) or imagemagick / \
         scrot (X11). Tried — {}",
        tried.join("; ")
    ))
}

/// Base64, so a capture can be handed to a vision model without pulling in a
/// dependency for 20 lines of table lookup.
fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_header(w: u32, h: u32) -> Vec<u8> {
        let mut v = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        v.extend_from_slice(&13u32.to_be_bytes());
        v.extend_from_slice(b"IHDR");
        v.extend_from_slice(&w.to_be_bytes());
        v.extend_from_slice(&h.to_be_bytes());
        v
    }

    #[test]
    fn reads_dimensions_from_a_png_header() {
        assert_eq!(png_size(&png_header(2560, 1440)), Some((2560, 1440)));
        assert_eq!(png_size(&png_header(1, 1)), Some((1, 1)));
    }

    #[test]
    fn anything_that_is_not_a_png_reads_as_none() {
        // Truncated, wrong magic, wrong chunk, and zero dimensions each have to
        // fail loudly: a wrong size silently misplaces every later click.
        assert_eq!(png_size(&[]), None);
        assert_eq!(png_size(&png_header(100, 100)[..20]), None);
        assert_eq!(png_size(b"GIF89a-------------------"), None);

        let mut wrong_chunk = png_header(10, 10);
        wrong_chunk[12..16].copy_from_slice(b"IDAT");
        assert_eq!(png_size(&wrong_chunk), None);

        assert_eq!(png_size(&png_header(0, 10)), None);
        assert_eq!(png_size(&png_header(10, 0)), None);
    }

    #[test]
    fn base64_matches_the_standard_alphabet_and_padding() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        // High bytes must not sign-extend.
        assert_eq!(base64_encode(&[0xff, 0xff, 0xff]), "////");
        assert_eq!(base64_encode(&[0x00, 0x00, 0x00]), "AAAA");
    }

    #[test]
    fn a_temp_path_is_unique_per_call() {
        let (a, b) = (temp_png(), temp_png());
        assert_ne!(a, b);
        assert_eq!(a.extension().unwrap(), "png");
    }
}

//! Disk-usage treemap for a workspace.
//!
//! Ported from upstream's `TreemappingPane`: answers "what is actually taking
//! up this repo" at a glance — a vendored binary, a 2GB `target/`, a committed
//! dataset — which a file tree sorted by name never shows.
//!
//! Scanning and layout are both here and both pure (one filesystem walk, no
//! UI types), so the geometry is unit-tested without a window.

use std::path::{Path, PathBuf};

/// One child of the directory being shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    /// Recursive size in bytes for a directory, file size for a file.
    pub size: u64,
    pub is_dir: bool,
    /// Files contained (1 for a file), so a row can say "12k files".
    pub files: u64,
}

/// A laid-out rectangle in the unit space the caller asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    /// Index into the slice that was laid out.
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Immediate children of `dir`, largest first.
///
/// Symlinks are never followed: a link back up the tree would otherwise make
/// the walk unbounded, and a link's target is somebody else's bytes anyway.
pub fn scan(dir: &Path) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Entry> = read
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let path = e.path();
            let meta = e.metadata().ok()?;
            if meta.file_type().is_symlink() {
                return None;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if meta.is_dir() {
                let (size, files) = dir_size(&path);
                Some(Entry { name, path, size, is_dir: true, files })
            } else {
                Some(Entry { name, path, size: meta.len(), is_dir: false, files: 1 })
            }
        })
        .collect();
    out.sort_by(|a, b| b.size.cmp(&a.size));
    out
}

/// Recursive `(bytes, files)` for a directory.
fn dir_size(dir: &Path) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut files = 0u64;
    for entry in walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                bytes = bytes.saturating_add(meta.len());
                files += 1;
            }
        }
    }
    (bytes, files)
}

/// Squarified treemap layout (Bruls, Huizing & van Wijk).
///
/// Area is proportional to value and tiles stay close to square, which is what
/// makes relative sizes readable; a naive slice-and-dice gives slivers that are
/// impossible to compare or click. `sizes` is expected largest-first.
pub fn squarify(sizes: &[u64], width: f32, height: f32) -> Vec<Tile> {
    let total: u64 = sizes.iter().sum();
    if total == 0 || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }

    // Work in area units so a row's aspect ratio can be compared directly.
    let scale = (width * height) as f64 / total as f64;
    let areas: Vec<f64> = sizes.iter().map(|s| *s as f64 * scale).collect();

    let mut tiles = Vec::with_capacity(sizes.len());
    // The rectangle still to be filled.
    let (mut x, mut y, mut w, mut h) = (0.0f32, 0.0f32, width, height);
    let mut i = 0usize;

    while i < areas.len() {
        let short = w.min(h) as f64;
        if short <= 0.0 {
            break;
        }
        // Grow the row while doing so improves its worst aspect ratio.
        let mut row_end = i + 1;
        let mut row_area: f64 = areas[i];
        while row_end < areas.len() {
            let next_area = row_area + areas[row_end];
            if worst_ratio(&areas[i..row_end + 1], next_area, short)
                <= worst_ratio(&areas[i..row_end], row_area, short)
            {
                row_area = next_area;
                row_end += 1;
            } else {
                break;
            }
        }

        // The row spans the SHORTER side and its thickness is taken off the
        // longer one — spanning the long side instead leaves the remainder
        // unfilled and makes tile areas wrong.
        let thickness = (row_area / short) as f32;
        let mut offset = 0.0f32;
        let horizontal = w <= h;
        for (k, area) in areas[i..row_end].iter().enumerate() {
            let length = (*area / row_area * short) as f32;
            let tile = if horizontal {
                // Row runs left→right across the full width.
                Tile { index: i + k, x: x + offset, y, w: length, h: thickness.min(h) }
            } else {
                // Row runs top→bottom down the full height.
                Tile { index: i + k, x, y: y + offset, w: thickness.min(w), h: length }
            };
            tiles.push(tile);
            offset += length;
        }
        if horizontal {
            y += thickness;
            h = (h - thickness).max(0.0);
        } else {
            x += thickness;
            w = (w - thickness).max(0.0);
        }
        i = row_end;
    }

    tiles
}

/// Worst (largest) aspect ratio in a candidate row.
fn worst_ratio(row: &[f64], row_area: f64, short: f64) -> f64 {
    if row.is_empty() || row_area <= 0.0 {
        return f64::MAX;
    }
    let max = row.iter().cloned().fold(0.0f64, f64::max);
    let min = row.iter().cloned().fold(f64::MAX, f64::min);
    let side = row_area / short;
    // side² · max / area² against area² / (side² · min)
    let a = (side * side * max) / (row_area * row_area);
    let b = (row_area * row_area) / (side * side * min);
    a.max(b)
}

/// "1.2 GB" / "340 MB" / "12 KB" / "900 B".
pub fn format_size(bytes: u64) -> String {
    const UNITS: [(&str, u64); 4] = [
        ("GB", 1024 * 1024 * 1024),
        ("MB", 1024 * 1024),
        ("KB", 1024),
        ("B", 1),
    ];
    for (unit, scale) in UNITS {
        if bytes >= scale {
            let value = bytes as f64 / scale as f64;
            return if value >= 100.0 || scale == 1 {
                format!("{:.0} {unit}", value)
            } else {
                format!("{:.1} {unit}", value)
            };
        }
    }
    "0 B".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_covers_the_box_without_overlap() {
        let sizes = [50u64, 25, 15, 10];
        let (w, h) = (400.0f32, 300.0f32);
        let tiles = squarify(&sizes, w, h);
        assert_eq!(tiles.len(), sizes.len());

        for t in &tiles {
            assert!(t.x >= -0.01 && t.y >= -0.01, "{t:?} starts outside");
            assert!(t.x + t.w <= w + 0.01, "{t:?} overflows width");
            assert!(t.y + t.h <= h + 0.01, "{t:?} overflows height");
            assert!(t.w > 0.0 && t.h > 0.0, "{t:?} is degenerate");
        }

        // Total area matches the box, so every byte is represented.
        let covered: f32 = tiles.iter().map(|t| t.w * t.h).sum();
        assert!((covered - w * h).abs() < w * h * 0.02, "covered {covered} of {}", w * h);

        // No two tiles overlap.
        for (i, a) in tiles.iter().enumerate() {
            for b in &tiles[i + 1..] {
                let disjoint = a.x + a.w <= b.x + 0.01
                    || b.x + b.w <= a.x + 0.01
                    || a.y + a.h <= b.y + 0.01
                    || b.y + b.h <= a.y + 0.01;
                assert!(disjoint, "{a:?} overlaps {b:?}");
            }
        }
    }

    #[test]
    fn area_is_proportional_to_size() {
        let sizes = [80u64, 20];
        let tiles = squarify(&sizes, 100.0, 100.0);
        let big = tiles.iter().find(|t| t.index == 0).unwrap();
        let small = tiles.iter().find(|t| t.index == 1).unwrap();
        let ratio = (big.w * big.h) / (small.w * small.h);
        assert!((ratio - 4.0).abs() < 0.2, "ratio {ratio}");
    }

    #[test]
    fn tiles_stay_roughly_square() {
        // The point of squarifying: even a long tail must not become slivers.
        let sizes: Vec<u64> = (1..=20).rev().map(|i| i * 10).collect();
        let tiles = squarify(&sizes, 600.0, 400.0);
        for t in &tiles {
            let ratio = (t.w / t.h).max(t.h / t.w);
            assert!(ratio < 12.0, "{t:?} has aspect {ratio}");
        }
    }

    #[test]
    fn degenerate_input_is_empty_not_a_panic() {
        assert!(squarify(&[], 10.0, 10.0).is_empty());
        assert!(squarify(&[0, 0], 10.0, 10.0).is_empty());
        assert!(squarify(&[1, 2], 0.0, 10.0).is_empty());
        assert!(squarify(&[1, 2], 10.0, -5.0).is_empty());
    }

    #[test]
    fn sizes_read_as_human_units() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(900), "900 B");
        assert_eq!(format_size(12 * 1024), "12.0 KB");
        assert_eq!(format_size(340 * 1024 * 1024), "340 MB");
        assert_eq!(format_size(3 * 1024 * 1024 * 1024 / 2), "1.5 GB");
    }

    #[test]
    fn scan_reports_recursive_directory_sizes() {
        let root = std::env::temp_dir().join(format!("treemap-test-{}", std::process::id()));
        let nested = root.join("deep").join("deeper");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(root.join("small.txt"), b"ab").unwrap();
        std::fs::write(nested.join("big.bin"), vec![0u8; 4096]).unwrap();

        let entries = scan(&root);
        // Largest first: the directory holding 4KB outranks the 2-byte file.
        assert_eq!(entries[0].name, "deep");
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].size, 4096);
        assert_eq!(entries[0].files, 1);
        assert_eq!(entries[1].name, "small.txt");
        assert_eq!(entries[1].size, 2);

        let _ = std::fs::remove_dir_all(&root);
    }
}

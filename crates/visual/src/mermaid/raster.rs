use resvg::{tiny_skia, usvg};
use std::sync::{Arc, OnceLock};

/// Tightly packed RGBA8 (premultiplied; opaque when a background is given).
pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Intrinsic (scale 1.0) SVG size, for fit-to-view maths.
    pub natural: (f32, f32),
}

/// Never allocate more than this many pixels (~48 MB RGBA) or this long a side.
const MAX_PIXELS: u64 = 12 * 1024 * 1024;
const MAX_SIDE: f32 = 8192.0;

fn fonts() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
    .clone()
}

fn parse(svg: &str) -> Result<usvg::Tree, String> {
    let opt = usvg::Options {
        fontdb: fonts(),
        font_family: "Inter".into(),
        ..Default::default()
    };
    usvg::Tree::from_str(svg, &opt).map_err(|e| e.to_string())
}

fn pixmap(
    svg: &str,
    scale: f32,
    background: Option<[u8; 4]>,
) -> Result<(tiny_skia::Pixmap, (f32, f32)), String> {
    let tree = parse(svg)?;
    let size = tree.size();
    let (nw, nh) = (size.width().max(1.0), size.height().max(1.0));
    let mut s = scale.clamp(0.05, 16.0);
    let px = |s: f32| (nw * s).ceil() as u64 * (nh * s).ceil() as u64;
    while px(s) > MAX_PIXELS || nw.max(nh) * s > MAX_SIDE {
        s *= 0.8;
    }
    let (w, h) = ((nw * s).ceil() as u32, (nh * s).ceil() as u32);
    let mut pm = tiny_skia::Pixmap::new(w.max(1), h.max(1)).ok_or("bitmap allocation failed")?;
    if let Some([r, g, b, a]) = background {
        pm.fill(tiny_skia::Color::from_rgba8(r, g, b, a));
    }
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(s, s),
        &mut pm.as_mut(),
    );
    Ok((pm, (nw, nh)))
}

/// Rasterise at `scale` (clamped so the bitmap stays under the pixel cap).
pub fn rasterize(svg: &str, scale: f32, background: Option<[u8; 4]>) -> Result<Raster, String> {
    let (pm, natural) = pixmap(svg, scale, background)?;
    Ok(Raster {
        width: pm.width(),
        height: pm.height(),
        rgba: pm.take(),
        natural,
    })
}

/// Same as [`rasterize`] but encoded as a PNG file.
pub fn rasterize_png(
    svg: &str,
    scale: f32,
    background: Option<[u8; 4]>,
) -> Result<Vec<u8>, String> {
    pixmap(svg, scale, background)?
        .0
        .encode_png()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rasterizes_and_caps() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="50"><rect width="100" height="50" fill="red"/></svg>"#;
        let r = rasterize(svg, 2.0, None).unwrap();
        assert_eq!((r.width, r.height), (200, 100));
        assert_eq!(r.rgba.len(), 200 * 100 * 4);
        let huge = rasterize(svg, 16.0, None).unwrap();
        assert!(huge.width as u64 * huge.height as u64 <= MAX_PIXELS);
        assert!(rasterize("not svg", 1.0, None).is_err());
        assert_eq!(&rasterize_png(svg, 1.0, None).unwrap()[1..4], b"PNG");
    }
}

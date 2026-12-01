//! Android binary XML (AXML) decoder: string pool plus element/attribute
//! walk. Everything is bounds-checked and element count is capped.

use crate::util::{u16le, u32le};

const MAX_ELEMENTS: usize = 20_000;
const MAX_STRINGS: usize = 50_000;
const NONE: u32 = 0xFFFF_FFFF;

#[derive(Debug, Clone, Default)]
pub struct Element {
    pub name: String,
    pub depth: usize,
    /// (attribute name, rendered value)
    pub attrs: Vec<(String, String)>,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

fn pool_string(d: &[u8], start: usize, off: usize, utf8: bool) -> Option<String> {
    let p = start.checked_add(off)?;
    if utf8 {
        let skip = |q: usize| {
            if d.get(q)? & 0x80 != 0 {
                Some(2)
            } else {
                Some(1)
            }
        };
        let mut q = p + skip(p)?;
        let (n, w) = if d.get(q)? & 0x80 != 0 {
            (
                (usize::from(d[q] & 0x7f) << 8) | usize::from(*d.get(q + 1)?),
                2,
            )
        } else {
            (usize::from(d[q]), 1)
        };
        q += w;
        return Some(String::from_utf8_lossy(d.get(q..q.checked_add(n)?)?).into_owned());
    }
    let mut n = usize::from(u16le(d, p)?);
    let mut q = p + 2;
    if n & 0x8000 != 0 {
        n = ((n & 0x7fff) << 16) | usize::from(u16le(d, q)?);
        q += 2;
    }
    let units: Vec<u16> = (0..n.min(4096))
        .map_while(|i| u16le(d, q + i * 2))
        .collect();
    Some(String::from_utf16_lossy(&units))
}

fn parse_pool(d: &[u8], at: usize) -> Option<Vec<String>> {
    let count = (u32le(d, at + 8)? as usize).min(MAX_STRINGS);
    let flags = u32le(d, at + 16)?;
    let strings_start = at + u32le(d, at + 20)? as usize;
    let offs = at + u16le(d, at + 2)? as usize;
    (0..count)
        .map(|i| {
            pool_string(
                d,
                strings_start,
                u32le(d, offs + i * 4)? as usize,
                flags & 0x100 != 0,
            )
        })
        .collect()
}

fn value(pool: &[String], raw: u32, ty: u8, data: u32) -> String {
    if raw != NONE {
        return pool.get(raw as usize).cloned().unwrap_or_default();
    }
    match ty {
        0x03 => pool.get(data as usize).cloned().unwrap_or_default(),
        0x12 => (data != 0).to_string(),
        0x10 => (data as i32).to_string(),
        0x11 => format!("{data:#x}"),
        0x01 => format!("@{data:#x}"),
        _ => format!("{data:#x}"),
    }
}

/// Decode a whole AXML document into a flat element list (document order).
pub fn parse(d: &[u8]) -> Result<Vec<Element>, String> {
    if u16le(d, 0) != Some(0x0003) {
        return Err("not binary XML".into());
    }
    let mut pool: Vec<String> = Vec::new();
    let mut out: Vec<Element> = Vec::new();
    let mut depth = 0usize;
    let mut p = u16le(d, 2).ok_or("truncated")? as usize;
    while p + 8 <= d.len() && out.len() < MAX_ELEMENTS {
        let ty = u16le(d, p).ok_or("truncated")?;
        let size = u32le(d, p + 4).ok_or("truncated")? as usize;
        if size < 8 {
            return Err("corrupt chunk size".into());
        }
        match ty {
            0x0001 => pool = parse_pool(d, p).ok_or("bad string pool")?,
            0x0102 => {
                out.push(start_element(d, p, &pool, depth).ok_or("bad start element")?);
                depth += 1;
            }
            0x0103 => depth = depth.saturating_sub(1),
            _ => {}
        }
        p = p.saturating_add(size);
    }
    Ok(out)
}

fn start_element(d: &[u8], p: usize, pool: &[String], depth: usize) -> Option<Element> {
    let name = pool.get(u32le(d, p + 20)? as usize)?.clone();
    let astart = u16le(d, p + 24)? as usize;
    let asize = u16le(d, p + 26)? as usize;
    let count = (u16le(d, p + 28)? as usize).min(256);
    let base = p + 16 + astart;
    let mut attrs = Vec::new();
    for i in 0..count {
        let a = base + i * asize.max(20);
        let key = pool
            .get(u32le(d, a + 4)? as usize)
            .cloned()
            .unwrap_or_default();
        let raw = u32le(d, a + 8)?;
        let ty = *d.get(a + 15)?;
        attrs.push((key, value(pool, raw, ty, u32le(d, a + 16)?)));
    }
    Some(Element { name, depth, attrs })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Build a UTF-16 AXML document: elements are (name, [(attr, string value)]),
    /// nested by the `depth` of each tuple.
    pub fn build(elements: &[(usize, &str, &[(&str, &str)])]) -> Vec<u8> {
        let mut strings: Vec<String> = Vec::new();
        let idx = |s: &str, strings: &mut Vec<String>| -> u32 {
            strings.iter().position(|x| x == s).unwrap_or_else(|| {
                strings.push(s.into());
                strings.len() - 1
            }) as u32
        };
        let mut body = Vec::new();
        let mut depth = 0usize;
        for (d, name, attrs) in elements {
            while depth > *d {
                chunk(&mut body, 0x0103, &[0u8; 8 + 8]);
                depth -= 1;
            }
            let mut e = vec![0u8; 8];
            e.extend_from_slice(&NONE.to_le_bytes());
            e.extend_from_slice(&idx(name, &mut strings).to_le_bytes());
            e.extend_from_slice(&[0x14, 0, 0x14, 0]);
            e.extend_from_slice(&(attrs.len() as u16).to_le_bytes());
            e.extend_from_slice(&[0; 6]);
            for (k, v) in *attrs {
                e.extend_from_slice(&NONE.to_le_bytes());
                e.extend_from_slice(&idx(k, &mut strings).to_le_bytes());
                e.extend_from_slice(&idx(v, &mut strings).to_le_bytes());
                e.extend_from_slice(&[8, 0, 0, 0x03]);
                e.extend_from_slice(&idx(v, &mut strings).to_le_bytes());
            }
            chunk(&mut body, 0x0102, &e);
            depth += 1;
        }
        while depth > 0 {
            chunk(&mut body, 0x0103, &[0u8; 16]);
            depth -= 1;
        }
        let mut pool_data = Vec::new();
        let mut offs = Vec::new();
        for s in &strings {
            offs.push(pool_data.len() as u32);
            pool_data.extend_from_slice(&(s.encode_utf16().count() as u16).to_le_bytes());
            for u in s.encode_utf16() {
                pool_data.extend_from_slice(&u.to_le_bytes());
            }
            pool_data.extend_from_slice(&[0, 0]);
        }
        let hdr = 28 + offs.len() * 4;
        let mut pool = Vec::new();
        pool.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        pool.extend_from_slice(&[0; 4]);
        pool.extend_from_slice(&[0; 4]);
        pool.extend_from_slice(&(hdr as u32).to_le_bytes());
        pool.extend_from_slice(&[0; 4]);
        for o in offs {
            pool.extend_from_slice(&o.to_le_bytes());
        }
        pool.extend_from_slice(&pool_data);
        let mut out = Vec::new();
        out.extend_from_slice(&[3, 0, 8, 0]);
        out.extend_from_slice(&0u32.to_le_bytes());
        let mut pc = Vec::new();
        pc.extend_from_slice(&1u16.to_le_bytes());
        pc.extend_from_slice(&28u16.to_le_bytes());
        pc.extend_from_slice(&((8 + pool.len()) as u32).to_le_bytes());
        pc.extend_from_slice(&pool);
        out.extend_from_slice(&pc);
        out.extend_from_slice(&body);
        let n = out.len() as u32;
        out[4..8].copy_from_slice(&n.to_le_bytes());
        out
    }

    fn chunk(out: &mut Vec<u8>, ty: u16, body: &[u8]) {
        out.extend_from_slice(&ty.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
        out.extend_from_slice(body);
    }

    #[test]
    fn decodes_nested_elements() {
        let doc = build(&[
            (0, "manifest", &[("package", "com.x.app")]),
            (
                1,
                "uses-permission",
                &[("name", "android.permission.CAMERA")],
            ),
        ]);
        let els = parse(&doc).unwrap();
        assert_eq!(els[0].attr("package"), Some("com.x.app"));
        assert_eq!(els[1].attr("name"), Some("android.permission.CAMERA"));
        assert_eq!(els[1].depth, 1);
    }
}

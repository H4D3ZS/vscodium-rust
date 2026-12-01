//! Dalvik DEX: class list and string table, bounds-checked and capped.

use crate::util::u32le;

pub struct Dex {
    pub classes: Vec<String>,
    pub strings: Vec<(u64, String)>,
    pub methods: u32,
    pub class_count: u32,
}

fn uleb(d: &[u8], mut p: usize) -> Option<(usize, usize)> {
    let mut v = 0usize;
    for shift in (0..35).step_by(7) {
        let b = *d.get(p)?;
        p += 1;
        v |= usize::from(b & 0x7f) << shift;
        if b & 0x80 == 0 {
            return Some((v, p));
        }
    }
    None
}

/// The string at string-id `idx`, as (file offset of data, text).
fn string_at(d: &[u8], ids: usize, idx: usize) -> Option<(u64, String)> {
    let off = u32le(d, ids.checked_add(idx.checked_mul(4)?)?)? as usize;
    let (_, start) = uleb(d, off)?;
    let rest = d.get(start..)?;
    let end = rest.iter().position(|b| *b == 0)?.min(512);
    Some((
        start as u64,
        String::from_utf8_lossy(&rest[..end]).into_owned(),
    ))
}

pub fn is_dex(d: &[u8]) -> bool {
    d.starts_with(b"dex\n") && d.len() > 0x70
}

pub fn parse(d: &[u8], max_classes: usize, max_strings: usize) -> Result<Dex, String> {
    if !is_dex(d) {
        return Err("not a dex file".into());
    }
    let n_str = u32le(d, 0x38).ok_or("truncated")? as usize;
    let str_ids = u32le(d, 0x3c).ok_or("truncated")? as usize;
    let n_types = u32le(d, 0x40).ok_or("truncated")? as usize;
    let type_ids = u32le(d, 0x44).ok_or("truncated")? as usize;
    let methods = u32le(d, 0x58).ok_or("truncated")?;
    let n_class = u32le(d, 0x60).ok_or("truncated")?;
    let class_defs = u32le(d, 0x64).ok_or("truncated")? as usize;
    let mut classes = Vec::new();
    for i in 0..(n_class as usize).min(max_classes) {
        let Some(t) = u32le(d, class_defs + i * 32) else {
            break;
        };
        if t as usize >= n_types {
            continue;
        }
        let Some(desc_idx) = u32le(d, type_ids + t as usize * 4) else {
            continue;
        };
        if let Some((_, s)) = string_at(d, str_ids, desc_idx as usize) {
            classes.push(
                s.trim_start_matches('L')
                    .trim_end_matches(';')
                    .replace('/', "."),
            );
        }
    }
    let strings = (0..n_str.min(max_strings))
        .filter_map(|i| string_at(d, str_ids, i))
        .filter(|(_, s)| s.len() >= 5 && s.chars().all(|c| !c.is_control()))
        .collect();
    Ok(Dex {
        classes,
        strings,
        methods,
        class_count: n_class,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A tiny valid-enough DEX with the given class descriptors (e.g. "Lcom/a/B;").
    pub fn build(classes: &[&str]) -> Vec<u8> {
        let n = classes.len();
        let mut d = vec![0u8; 0x70];
        d[..8].copy_from_slice(b"dex\n035\0");
        let str_ids = 0x70;
        let type_ids = str_ids + n * 4;
        let class_defs = type_ids + n * 4;
        let data = class_defs + n * 32;
        let put = |d: &mut Vec<u8>, o: usize, v: u32| d[o..o + 4].copy_from_slice(&v.to_le_bytes());
        for (o, v) in [
            (0x38, n),
            (0x3c, str_ids),
            (0x40, n),
            (0x44, type_ids),
            (0x60, n),
            (0x64, class_defs),
        ] {
            put(&mut d, o, v as u32);
        }
        d.resize(data, 0);
        let mut blob = Vec::new();
        for (i, c) in classes.iter().enumerate() {
            put(&mut d, str_ids + i * 4, (data + blob.len()) as u32);
            blob.push(c.len() as u8);
            blob.extend_from_slice(c.as_bytes());
            blob.push(0);
            put(&mut d, type_ids + i * 4, i as u32);
            put(&mut d, class_defs + i * 32, i as u32);
        }
        d.extend_from_slice(&blob);
        d
    }

    #[test]
    fn lists_classes_and_strings() {
        let dex = parse(&build(&["Lcom/evil/Payload;", "Lorg/x/Y;"]), 100, 100).unwrap();
        assert_eq!(dex.classes, ["com.evil.Payload", "org.x.Y"]);
        assert!(dex.strings.iter().any(|(_, s)| s == "Lorg/x/Y;"));
    }
}

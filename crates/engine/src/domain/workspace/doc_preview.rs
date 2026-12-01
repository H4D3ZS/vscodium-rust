//! Previewing files the editor cannot load as text.
//!
//! Ported from upstream's preview pane (`previewPaneOffice*`,
//! `previewPaneImageContent`, …). Opening a `.docx` or a `.png` used to fail
//! with "Cannot open: stream did not contain valid UTF-8", because the shell
//! only ever tried `read_to_string`.
//!
//! Office formats are ZIP containers of XML, so the text comes out with the
//! `zip` crate and a tag stripper — no native Office dependency, nothing to
//! install, and it works the same on every platform. Images are classified
//! here and decoded by the shell (the decoder lives where the GPU types are).
//! PDF is deliberately *not* parsed: a correct text extractor needs a real PDF
//! stack, and a half-working one that silently drops half a contract is worse
//! than an honest "open it externally".

use std::io::Read;
use std::path::Path;

/// Which of the Office containers a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfficeKind {
    Docx,
    Xlsx,
    Pptx,
}

impl OfficeKind {
    pub fn label(self) -> &'static str {
        match self {
            OfficeKind::Docx => "Word document",
            OfficeKind::Xlsx => "Spreadsheet",
            OfficeKind::Pptx => "Presentation",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    /// Load it as text, as before.
    Text,
    Image,
    Office(OfficeKind),
    /// Has a viewer, but not one we can implement honestly in-process.
    External(&'static str),
    Binary,
}

/// Extensions the `image` crate decodes and gpui can blit.
const IMAGE_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "bmp", "ico", "webp", "tiff", "tif", "tga", "ppm", "pgm", "avif",
];

/// Formats with a real viewer elsewhere; the shell offers "open externally".
const EXTERNAL_EXTS: &[(&str, &str)] = &[
    ("pdf", "PDF"),
    ("mp4", "video"),
    ("mov", "video"),
    ("mkv", "video"),
    ("webm", "video"),
    ("mp3", "audio"),
    ("wav", "audio"),
    ("flac", "audio"),
    ("m4a", "audio"),
    ("doc", "legacy Word document"),
    ("xls", "legacy spreadsheet"),
    ("ppt", "legacy presentation"),
];

/// Classify by extension. Extension first because it is what the user sees;
/// [`classify_bytes`] is the fallback when there is no extension or it lies.
pub fn classify(path: &Path) -> PreviewKind {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if IMAGE_EXTS.contains(&ext.as_str()) {
        return PreviewKind::Image;
    }
    if let Some((_, label)) = EXTERNAL_EXTS.iter().find(|(e, _)| *e == ext) {
        return PreviewKind::External(label);
    }
    match ext.as_str() {
        "docx" | "docm" => PreviewKind::Office(OfficeKind::Docx),
        "xlsx" | "xlsm" => PreviewKind::Office(OfficeKind::Xlsx),
        "pptx" | "pptm" => PreviewKind::Office(OfficeKind::Pptx),
        _ => PreviewKind::Text,
    }
}

/// Classify content that failed to load as text. `bytes` only needs to be the
/// first few hundred bytes of the file.
pub fn classify_bytes(bytes: &[u8]) -> PreviewKind {
    const SIGNATURES: &[(&[u8], PreviewKind)] = &[
        (b"\x89PNG\r\n\x1a\n", PreviewKind::Image),
        (b"\xff\xd8\xff", PreviewKind::Image),
        (b"GIF87a", PreviewKind::Image),
        (b"GIF89a", PreviewKind::Image),
        (b"BM", PreviewKind::Image),
        (b"%PDF-", PreviewKind::External("PDF")),
    ];
    for (magic, kind) in SIGNATURES {
        if bytes.starts_with(magic) {
            return kind.clone();
        }
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return PreviewKind::Image;
    }
    PreviewKind::Binary
}

/// Readable text from an Office container.
///
/// Not a faithful renderer — it recovers the words, in order, with paragraph,
/// row and slide boundaries intact. That is what makes a document greppable and
/// reviewable inside the editor, which is the job here.
pub fn extract_office_text(bytes: &[u8], kind: OfficeKind) -> Result<String, String> {
    let reader = std::io::Cursor::new(bytes);
    let mut zip =
        zip::ZipArchive::new(reader).map_err(|e| format!("not a readable container: {e}"))?;

    match kind {
        OfficeKind::Docx => {
            let xml = read_entry(&mut zip, "word/document.xml")?;
            Ok(docx_text(&xml))
        }
        OfficeKind::Xlsx => {
            let shared = read_entry(&mut zip, "xl/sharedStrings.xml").unwrap_or_default();
            let strings = shared_strings(&shared);
            // Sheets are numbered; take them in order and label each one.
            let mut sheets: Vec<String> = (0..zip.len())
                .filter_map(|i| {
                    zip.by_index(i)
                        .ok()
                        .map(|f| f.name().unwrap_or_default().to_string())
                })
                .filter(|n| n.starts_with("xl/worksheets/sheet") && n.ends_with(".xml"))
                .collect();
            sheets.sort();
            let mut out = String::new();
            for name in sheets {
                let xml = read_entry(&mut zip, &name)?;
                let label = name
                    .trim_start_matches("xl/worksheets/")
                    .trim_end_matches(".xml");
                out.push_str(&format!("# {label}\n"));
                out.push_str(&xlsx_text(&xml, &strings));
                out.push('\n');
            }
            Ok(out)
        }
        OfficeKind::Pptx => {
            let mut slides: Vec<String> = (0..zip.len())
                .filter_map(|i| {
                    zip.by_index(i)
                        .ok()
                        .map(|f| f.name().unwrap_or_default().to_string())
                })
                .filter(|n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))
                .collect();
            // "slide2" must not sort after "slide10".
            slides.sort_by_key(|n| slide_number(n));
            let mut out = String::new();
            for (i, name) in slides.iter().enumerate() {
                let xml = read_entry(&mut zip, name)?;
                out.push_str(&format!("# Slide {}\n", i + 1));
                out.push_str(&tag_text(&xml, "a:t", "\n"));
                out.push_str("\n\n");
            }
            Ok(out)
        }
    }
}

fn slide_number(name: &str) -> u32 {
    name.trim_start_matches("ppt/slides/slide")
        .trim_end_matches(".xml")
        .parse()
        .unwrap_or(0)
}

fn read_entry<R: Read + std::io::Seek>(
    zip: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<String, String> {
    let mut entry = zip
        .by_name(name)
        .map_err(|_| format!("container is missing {name}"))?;
    let mut buf = String::new();
    entry
        .read_to_string(&mut buf)
        .map_err(|e| format!("{name}: {e}"))?;
    Ok(buf)
}

/// Paragraph-aware docx text: `w:p` is a paragraph, `w:t` holds its runs.
///
/// Scanned rather than split, because `<w:p>`, `<w:p …>` and `<w:p/>` are all
/// paragraphs while `<w:pPr>` and `<w:pict>` are not — and a split on one
/// spelling silently flattens the document into a single line.
fn docx_text(xml: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    let mut saw_paragraph = false;

    while let Some(i) = rest.find("<w:p") {
        let after = &rest[i + "<w:p".len()..];
        if after.starts_with("/>") {
            // Empty paragraph: a blank line, and nothing to scan inside it.
            saw_paragraph = true;
            out.push('\n');
            rest = &after["/>".len()..];
            continue;
        }
        if !(after.starts_with('>') || after.starts_with(' ')) {
            // `<w:pPr>`, `<w:pict>`, … — not a paragraph.
            rest = after;
            continue;
        }
        saw_paragraph = true;
        let end = after.find("</w:p>").unwrap_or(after.len());
        out.push_str(tag_text(&after[..end], "w:t", "").trim_end());
        out.push('\n');
        rest = &after[end..];
    }

    if !saw_paragraph {
        // An unexpected dialect: recover the runs rather than showing nothing.
        return tag_text(xml, "w:t", "\n");
    }
    out
}

/// `sharedStrings.xml` holds the deduplicated cell strings, indexed by order.
fn shared_strings(xml: &str) -> Vec<String> {
    if xml.is_empty() {
        return Vec::new();
    }
    xml.split("<si>")
        .skip(1)
        .map(|si| tag_text(si, "t", ""))
        .collect()
}

/// One line per row, tab-separated cells. `t="s"` means the value is an index
/// into the shared string table rather than a literal.
fn xlsx_text(xml: &str, strings: &[String]) -> String {
    let mut out = String::new();
    for row in xml.split("<row").skip(1) {
        let mut cells: Vec<String> = Vec::new();
        for cell in row.split("<c ").skip(1) {
            let head = cell.split('>').next().unwrap_or("");
            let shared = head.contains("t=\"s\"");
            let raw = tag_text(cell, "v", "");
            let value = if shared {
                raw.trim()
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| strings.get(i).cloned())
                    .unwrap_or_default()
            } else if raw.trim().is_empty() {
                // Inline strings live in <is><t>…</t></is>.
                tag_text(cell, "t", "")
            } else {
                raw
            };
            cells.push(value.trim().to_string());
        }
        out.push_str(&cells.join("\t"));
        out.push('\n');
    }
    out
}

/// Concatenate the text of every `<tag …>…</tag>`, joined by `sep`.
///
/// A deliberate scanner rather than a parser: these documents are
/// machine-generated and we only need their words, so the dependency and the
/// failure modes of a full XML stack buy nothing here.
fn tag_text(xml: &str, tag: &str, sep: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut parts: Vec<String> = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        rest = &rest[start + open.len()..];
        // Skip the rest of the opening tag; a self-closing tag has no text.
        let Some(gt) = rest.find('>') else { break };
        if rest[..gt].ends_with('/') {
            rest = &rest[gt + 1..];
            continue;
        }
        rest = &rest[gt + 1..];
        let Some(end) = rest.find(&close) else { break };
        parts.push(unescape(&rest[..end]));
        rest = &rest[end + close.len()..];
    }
    parts.join(sep)
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#10;", "\n")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_of(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            for (name, body) in entries {
                w.start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                w.write_all(body.as_bytes()).unwrap();
            }
            w.finish().unwrap();
        }
        buf
    }

    #[test]
    fn classifies_by_extension_then_by_magic() {
        assert_eq!(classify(Path::new("a/b.rs")), PreviewKind::Text);
        assert_eq!(classify(Path::new("a/B.PNG")), PreviewKind::Image);
        assert_eq!(
            classify(Path::new("x.docx")),
            PreviewKind::Office(OfficeKind::Docx)
        );
        assert_eq!(
            classify(Path::new("x.xlsm")),
            PreviewKind::Office(OfficeKind::Xlsx)
        );
        assert_eq!(classify(Path::new("x.pdf")), PreviewKind::External("PDF"));

        // No extension: fall back to the bytes.
        assert_eq!(classify_bytes(b"\x89PNG\r\n\x1a\n...."), PreviewKind::Image);
        assert_eq!(classify_bytes(b"%PDF-1.7"), PreviewKind::External("PDF"));
        assert_eq!(classify_bytes(b"RIFF\0\0\0\0WEBPVP8 "), PreviewKind::Image);
        assert_eq!(classify_bytes(&[0u8, 1, 2, 3]), PreviewKind::Binary);
    }

    #[test]
    fn docx_text_keeps_paragraphs_and_unescapes() {
        let doc = r#"<?xml version="1.0"?><w:document><w:body>
            <w:p><w:r><w:t>Hello</w:t></w:r><w:r><w:t xml:space="preserve"> world</w:t></w:r></w:p>
            <w:p/>
            <w:p><w:r><w:t>a &amp; b &lt;c&gt;</w:t></w:r></w:p>
        </w:body></w:document>"#;
        let bytes = zip_of(&[("word/document.xml", doc)]);
        let text = extract_office_text(&bytes, OfficeKind::Docx).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Hello world");
        assert_eq!(lines[2], "a & b <c>");
    }

    #[test]
    fn xlsx_resolves_shared_strings_into_a_grid() {
        let shared = r#"<sst><si><t>Name</t></si><si><t>Ada</t></si></sst>"#;
        let sheet = r#"<worksheet><sheetData>
            <row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1"><v>42</v></c></row>
            <row r="2"><c r="A2" t="s"><v>1</v></c><c r="B2"><v>7</v></c></row>
        </sheetData></worksheet>"#;
        let bytes = zip_of(&[
            ("xl/sharedStrings.xml", shared),
            ("xl/worksheets/sheet1.xml", sheet),
        ]);
        let text = extract_office_text(&bytes, OfficeKind::Xlsx).unwrap();
        assert!(text.contains("# sheet1"));
        assert!(text.contains("Name\t42"));
        assert!(text.contains("Ada\t7"));
    }

    #[test]
    fn pptx_orders_slides_numerically() {
        let slide = |t: &str| format!("<p:sld><a:t>{t}</a:t></p:sld>");
        let bytes = zip_of(&[
            ("ppt/slides/slide10.xml", &slide("ten")),
            ("ppt/slides/slide2.xml", &slide("two")),
            ("ppt/slides/slide1.xml", &slide("one")),
        ]);
        let text = extract_office_text(&bytes, OfficeKind::Pptx).unwrap();
        let order: Vec<&str> = text
            .lines()
            .filter(|l| ["one", "two", "ten"].contains(l))
            .collect();
        assert_eq!(order, vec!["one", "two", "ten"]);
        assert!(text.contains("# Slide 3"));
    }

    #[test]
    fn a_container_that_is_not_office_fails_loudly() {
        assert!(extract_office_text(b"not a zip", OfficeKind::Docx).is_err());
        let empty = zip_of(&[("unrelated.txt", "x")]);
        let err = extract_office_text(&empty, OfficeKind::Docx).unwrap_err();
        assert!(err.contains("word/document.xml"), "got {err}");
    }

    #[test]
    fn docx_ignores_non_paragraph_tags_that_share_the_prefix() {
        // <w:pPr> is paragraph *properties*; its text must not become a line,
        // and it must not hide the paragraph that follows.
        let doc =
            "<w:body><w:pPr><w:ind/></w:pPr><w:p><w:r><w:t>only line</w:t></w:r></w:p></w:body>";
        let bytes = zip_of(&[("word/document.xml", doc)]);
        let text = extract_office_text(&bytes, OfficeKind::Docx).unwrap();
        assert_eq!(
            text.lines()
                .filter(|l| !l.trim().is_empty())
                .collect::<Vec<_>>(),
            vec!["only line"]
        );
    }

    #[test]
    fn self_closing_tags_contribute_no_text() {
        assert_eq!(tag_text("<w:t/><w:t>x</w:t>", "w:t", ""), "x");
    }
}

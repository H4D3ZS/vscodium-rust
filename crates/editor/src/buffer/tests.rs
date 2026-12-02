#[test]
fn whole_document_rewrites_do_not_retain_old_versions() {
    let mut pt = PieceTable::empty();
    let doc = "let x = 1; // payload\n".repeat(4000); // ~88 KB
    for _ in 0..200 {
        pt.insert(0, &doc);
        let n = pt.len();
        pt.delete(0, n);
    }
    pt.insert(0, &doc);
    assert_eq!(pt.text(), doc);
    // 200 rewrites inserted ~17 MB; compaction keeps the stores near the live size.
    assert!(pt.original.len() + pt.add.len() <= doc.len() * 2 + 64 * 1024);
}

use super::PieceTable;

#[test]
fn cache_matches_string_after_edits_on_each_utf8_boundary() {
    let original = "α\n\n🙂x\n";
    let boundaries: Vec<_> = original
        .char_indices()
        .map(|(byte, _)| byte)
        .chain(std::iter::once(original.len()))
        .collect();
    for &start in &boundaries {
        for &end in boundaries.iter().filter(|&&end| end >= start) {
            let mut buffer = PieceTable::new(original.into());
            buffer.delete(start, end - start);
            buffer.insert(start, "β\n");
            let mut expected = original.to_owned();
            expected.replace_range(start..end, "β\n");
            assert_eq!(buffer.text(), expected);
            for (row, line) in expected.split('\n').enumerate() {
                assert_eq!(buffer.line_slice(row), line);
                let offset = buffer.position_to_offset(row, line.chars().count());
                assert_eq!(
                    buffer.offset_to_position(offset),
                    (row, line.chars().count())
                );
            }
        }
    }
}

#[test]
fn test_piecetable_basic_insert_delete() {
    let mut pt = PieceTable::new("Hello World".into());
    assert_eq!(pt.text(), "Hello World");
    assert_eq!(pt.line_count(), 1);

    // Insert in middle
    pt.insert(5, " Beautiful");
    assert_eq!(pt.text(), "Hello Beautiful World");

    // Delete " Beautiful"
    pt.delete(5, 10);
    assert_eq!(pt.text(), "Hello World");
}

#[test]
fn test_piecetable_multiline() {
    let mut pt = PieceTable::new("line 1\nline 2\nline 3".into());
    assert_eq!(pt.line_count(), 3);
    assert_eq!(pt.line(0), "line 1");
    assert_eq!(pt.line(1), "line 2");
    assert_eq!(pt.line(2), "line 3");

    // Position to offset
    let off = pt.position_to_offset(1, 2);
    assert_eq!(off, 7 + 2); // "line 1\n" is 7 bytes, + 2 = 9

    let (r, c) = pt.offset_to_position(off);
    assert_eq!(r, 1);
    assert_eq!(c, 2);
}

#[test]
fn test_piecetable_line_slice() {
    let pt = PieceTable::new("first line\nsecond line\nthird line".into());
    assert_eq!(pt.line_slice(0), "first line");
    assert_eq!(pt.line_slice(1), "second line");
    assert_eq!(pt.line_slice(2), "third line");
    assert_eq!(pt.line_slice(3), "");
}

#[test]
fn edits_preserve_untouched_lines_and_keep_unicode_offsets_current() {
    let mut buffer = PieceTable::new("first unaffected row\nα🙂\nlast unaffected row\n".into());
    let before = buffer.revision();
    let last = buffer.lines()[2].as_ptr();
    buffer.insert_at(1, 1, "\nβ");
    assert_eq!(
        buffer.text(),
        "first unaffected row\nα\nβ🙂\nlast unaffected row\n"
    );
    assert_eq!(buffer.lines()[3].as_ptr(), last);
    let edit = buffer.line_edit_since(before).unwrap();
    assert_eq!(edit.old_rows, 1..2);
    assert_eq!(edit.new_rows, 1..3);

    let middle = buffer.position_to_offset(2, 1);
    assert_eq!(buffer.offset_to_position(middle), (2, 1));
    buffer.delete_range(1, 1, 2, 1);
    assert_eq!(
        buffer.text(),
        "first unaffected row\nα🙂\nlast unaffected row\n"
    );
    assert_eq!(buffer.lines()[2].as_ptr(), last);
    assert!(buffer.line_edit_since(before).is_none());
}

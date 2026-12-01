//! A minimal ECMA-335 (CLI) metadata reader: just enough of the `#~` table
//! stream to enumerate types, methods, P/Invokes and assembly references.
//! All reads are bounds-checked; malformed input yields `Err`, never a panic.

use crate::util::{u16le, u32le};

#[derive(Clone, Copy)]
enum Col {
    U8,
    U16,
    U32,
    Str,
    Guid,
    Blob,
    Tab(u8),
    Coded(u8),
}
use Col::*;

/// Coded-index sets: (tag bits, member tables; 0xFF = unused tag).
const CODED: [(u32, &[u8]); 13] = [
    (2, &[0x02, 0x01, 0x1B]),                                    // 0 TypeDefOrRef
    (2, &[0x04, 0x08, 0x17]),                                    // 1 HasConstant
    (5, &[0x06, 0x04, 0x01, 0x02, 0x08, 0x09, 0x0A, 0x00, 0x0E, 0x17, 0x14, 0x11, 0x1A, 0x1B, 0x20, 0x23, 0x26, 0x27, 0x28, 0x2A, 0x2C, 0x2B]), // 2 HasCustomAttribute
    (1, &[0x04, 0x08]),                                          // 3 HasFieldMarshal
    (2, &[0x02, 0x06, 0x20]),                                    // 4 HasDeclSecurity
    (3, &[0x02, 0x01, 0x1A, 0x06, 0x1B]),                        // 5 MemberRefParent
    (1, &[0x14, 0x17]),                                          // 6 HasSemantics
    (1, &[0x06, 0x0A]),                                          // 7 MethodDefOrRef
    (1, &[0x04, 0x06]),                                          // 8 MemberForwarded
    (2, &[0x26, 0x23, 0x27]),                                    // 9 Implementation
    (3, &[0xFF, 0xFF, 0x06, 0x0A, 0xFF]),                        // 10 CustomAttributeType
    (2, &[0x00, 0x1A, 0x23, 0x01]),                              // 11 ResolutionScope
    (1, &[0x02, 0x06]),                                          // 12 TypeOrMethodDef
];

const SCHEMA: [&[Col]; 45] = [
    &[U16, Str, Guid, Guid, Guid],                          // 00 Module
    &[Coded(11), Str, Str],                                 // 01 TypeRef
    &[U32, Str, Str, Coded(0), Tab(4), Tab(6)],             // 02 TypeDef
    &[Tab(4)],                                              // 03 FieldPtr
    &[U16, Str, Blob],                                      // 04 Field
    &[Tab(6)],                                              // 05 MethodPtr
    &[U32, U16, U16, Str, Blob, Tab(8)],                    // 06 MethodDef
    &[Tab(8)],                                              // 07 ParamPtr
    &[U16, U16, Str],                                       // 08 Param
    &[Tab(2), Coded(0)],                                    // 09 InterfaceImpl
    &[Coded(5), Str, Blob],                                 // 0A MemberRef
    &[U8, U8, Coded(1), Blob],                              // 0B Constant
    &[Coded(2), Coded(10), Blob],                           // 0C CustomAttribute
    &[Coded(3), Blob],                                      // 0D FieldMarshal
    &[U16, Coded(4), Blob],                                 // 0E DeclSecurity
    &[U16, U32, Tab(2)],                                    // 0F ClassLayout
    &[U32, Tab(4)],                                         // 10 FieldLayout
    &[Blob],                                                // 11 StandAloneSig
    &[Tab(2), Tab(0x14)],                                   // 12 EventMap
    &[Tab(0x14)],                                           // 13 EventPtr
    &[U16, Str, Coded(0)],                                  // 14 Event
    &[Tab(2), Tab(0x17)],                                   // 15 PropertyMap
    &[Tab(0x17)],                                           // 16 PropertyPtr
    &[U16, Str, Blob],                                      // 17 Property
    &[U16, Tab(6), Coded(6)],                               // 18 MethodSemantics
    &[Tab(2), Coded(7), Coded(7)],                          // 19 MethodImpl
    &[Str],                                                 // 1A ModuleRef
    &[Blob],                                                // 1B TypeSpec
    &[U16, Coded(8), Str, Tab(0x1A)],                       // 1C ImplMap
    &[U32, Tab(4)],                                         // 1D FieldRVA
    &[U32, U32],                                            // 1E EncLog
    &[U32],                                                 // 1F EncMap
    &[U32, U16, U16, U16, U16, U32, Blob, Str, Str],        // 20 Assembly
    &[U32],                                                 // 21 AssemblyProcessor
    &[U32, U32, U32],                                       // 22 AssemblyOS
    &[U16, U16, U16, U16, U32, Blob, Str, Str, Blob],       // 23 AssemblyRef
    &[U32, Tab(0x23)],                                      // 24 AssemblyRefProcessor
    &[U32, U32, U32, Tab(0x23)],                            // 25 AssemblyRefOS
    &[U32, Str, Blob],                                      // 26 File
    &[U32, U32, Str, Str, Coded(9)],                        // 27 ExportedType
    &[U32, U32, Str, Coded(9)],                             // 28 ManifestResource
    &[Tab(2), Tab(2)],                                      // 29 NestedClass
    &[U16, U16, Coded(12), Str],                            // 2A GenericParam
    &[Coded(7), Blob],                                      // 2B MethodSpec
    &[Tab(0x2A), Coded(0)],                                 // 2C GenericParamConstraint
];

pub struct Metadata<'a> {
    pub version: String,
    strings: &'a [u8],
    tables: &'a [u8],
    rows: [u32; 45],
    base: [usize; 45],
    wide: [bool; 3], // string, guid, blob heap index width = 4
}

fn stream_name(d: &[u8], mut p: usize) -> Option<(String, usize)> {
    let start = p;
    while *d.get(p)? != 0 {
        p += 1;
    }
    let name = String::from_utf8_lossy(&d[start..p]).into_owned();
    Some((name, (p + 1 + 3) & !3))
}

impl<'a> Metadata<'a> {
    /// `md` is the metadata root (starting at the `BSJB` signature).
    pub fn parse(md: &'a [u8]) -> Result<Self, String> {
        if u32le(md, 0) != Some(0x424A_5342) {
            return Err("bad metadata signature".into());
        }
        let vlen = u32le(md, 12).ok_or("truncated")? as usize;
        let version = String::from_utf8_lossy(md.get(16..16 + vlen.min(256)).ok_or("truncated")?).trim_end_matches('\0').to_string();
        let mut p = 16 + vlen + 2;
        let nstreams = u16le(md, p).ok_or("truncated")? as usize;
        p += 2;
        let (mut strings, mut tables): (&[u8], &[u8]) = (&[], &[]);
        for _ in 0..nstreams.min(16) {
            let off = u32le(md, p).ok_or("truncated")? as usize;
            let size = u32le(md, p + 4).ok_or("truncated")? as usize;
            let (name, next) = stream_name(md, p + 8).ok_or("bad stream name")?;
            p = next;
            let body = md.get(off..off.saturating_add(size)).unwrap_or(&[]);
            match name.as_str() {
                "#Strings" => strings = body,
                "#~" | "#-" => tables = body,
                _ => {}
            }
        }
        if tables.len() < 24 {
            return Err("no #~ table stream".into());
        }
        let mut m = Metadata { version, strings, tables, rows: [0; 45], base: [0; 45], wide: [false; 3] };
        m.layout()?;
        Ok(m)
    }

    fn layout(&mut self) -> Result<(), String> {
        let t = self.tables;
        let heaps = t[6];
        self.wide = [heaps & 1 != 0, heaps & 2 != 0, heaps & 4 != 0];
        let valid = u64::from(u32le(t, 8).unwrap_or(0)) | (u64::from(u32le(t, 12).unwrap_or(0)) << 32);
        let mut p = 24;
        #[allow(clippy::needless_range_loop)] // `i` is also the bit position in `valid`
        for i in 0..64 {
            if valid >> i & 1 == 1 {
                if i >= 45 {
                    return Err(format!("unsupported table {i:#x}"));
                }
                self.rows[i] = u32le(t, p).ok_or("truncated row counts")?;
                p += 4;
            }
        }
        for i in 0..45 {
            self.base[i] = p;
            p = p.saturating_add(self.row_size(i) * self.rows[i] as usize);
        }
        if p > t.len() {
            return Err("table data exceeds stream".into());
        }
        Ok(())
    }

    fn col_size(&self, c: Col) -> usize {
        let w = |b: bool| if b { 4 } else { 2 };
        match c {
            U8 => 1,
            U16 => 2,
            U32 => 4,
            Str => w(self.wide[0]),
            Guid => w(self.wide[1]),
            Blob => w(self.wide[2]),
            Tab(n) => w(self.rows[n as usize] >= 0x1_0000),
            Coded(s) => {
                let (bits, set) = CODED[s as usize];
                let max = set.iter().filter(|t| **t != 0xFF).map(|t| self.rows[*t as usize]).max().unwrap_or(0);
                w(max >= (1 << (16 - bits)))
            }
        }
    }

    fn row_size(&self, table: usize) -> usize {
        SCHEMA[table].iter().map(|c| self.col_size(*c)).sum()
    }

    pub fn rows(&self, table: usize) -> u32 {
        self.rows.get(table).copied().unwrap_or(0)
    }

    /// Raw value of column `col` in 1-based `row` of `table`.
    pub fn cell(&self, table: usize, row: u32, col: usize) -> u32 {
        if row == 0 || row > self.rows(table) {
            return 0;
        }
        let rs = self.row_size(table);
        let mut p = self.base[table] + (row as usize - 1) * rs;
        for (i, c) in SCHEMA[table].iter().enumerate() {
            let sz = self.col_size(*c);
            if i == col {
                return match sz {
                    1 => self.tables.get(p).copied().map_or(0, u32::from),
                    2 => u16le(self.tables, p).map_or(0, u32::from),
                    _ => u32le(self.tables, p).unwrap_or(0),
                };
            }
            p += sz;
        }
        0
    }

    /// `#Strings` heap entry at `idx`.
    pub fn string(&self, idx: u32) -> String {
        let s = self.strings.get(idx as usize..).unwrap_or(&[]);
        let end = s.iter().position(|b| *b == 0).unwrap_or(s.len()).min(256);
        String::from_utf8_lossy(&s[..end]).into_owned()
    }

    pub fn name(&self, table: usize, row: u32, col: usize) -> String {
        self.string(self.cell(table, row, col))
    }
}

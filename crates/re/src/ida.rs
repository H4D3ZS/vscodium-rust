//! IDA Pro backend through `idalib` (IDA 9 headless library, in-process).
//! Compiled only with `--features ida`; needs the IDA SDK, LLVM/Clang and the
//! user's own licensed IDA install (`IDADIR`). IDA is never bundled and the
//! target is only loaded for analysis, never executed.
//!
//! Databases are kept under the OS temp dir, never next to the target, and one
//! operation runs at a time (idalib is process-global).
//!
//! NOTE: this module could not be linked in CI (no SDK); it is written against
//! idalib 0.11.1 and type-checks only where the SDK is available.

use crate::decompiler::{parse_addr, Decompiler, XRef};
use crate::model::Function;
use idalib::idb::{IDBOpenOptions, IDB};
use idalib::xref::XRefQuery;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());
const MAX_LINES: usize = 4000;

pub struct IdaLib {
    dir: PathBuf,
}

impl IdaLib {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn db_path(target: &Path) -> PathBuf {
        let canon = std::fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
        let tag = crate::util::sha256_hex(canon.to_string_lossy().as_bytes());
        std::env::temp_dir()
            .join("re-ida")
            .join(format!("{}.i64", &tag[..16]))
    }

    /// Open (or create, then reuse) the analysis database for `target`.
    fn open(&self, target: &Path, save: bool) -> Result<IDB, String> {
        let db = Self::db_path(target);
        std::fs::create_dir_all(db.parent().ok_or("bad db path")?).map_err(|e| e.to_string())?;
        let opened = if db.is_file() {
            IDB::open_with(&db, false, save)
        } else {
            IDBOpenOptions::new().idb(&db).save(true).open(target)
        };
        opened.map_err(|e| {
            format!(
                "IDA (IDADIR={}) could not open the target: {e}",
                self.dir.display()
            )
        })
    }

    fn with<T>(
        &self,
        target: &Path,
        save: bool,
        f: impl FnOnce(&IDB) -> Result<T, String>,
    ) -> Result<T, String> {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let idb = self.open(target, save)?;
        f(&idb)
    }
}

/// Start/end of the function named or addressed by `q`.
fn locate(idb: &IDB, q: &str) -> Option<(u64, u64)> {
    if let Some(f) = parse_addr(q).and_then(|a| idb.function_at(a)) {
        return Some((f.start_address(), f.end_address()));
    }
    idb.functions()
        .map(|(_, f)| f)
        .find(|f| f.name().as_deref() == Some(q))
        .map(|f| (f.start_address(), f.end_address()))
}

impl Decompiler for IdaLib {
    fn name(&self) -> &'static str {
        "ida"
    }

    fn functions(&self, target: &Path, filter: &str, max: usize) -> Result<Vec<Function>, String> {
        let f = filter.to_lowercase();
        self.with(target, false, |idb| {
            Ok(idb
                .functions()
                .filter_map(|(_, func)| {
                    let name = func.name()?;
                    name.to_lowercase().contains(&f).then(|| Function {
                        name,
                        address: func.start_address(),
                        size: func.len() as u64,
                    })
                })
                .take(max)
                .collect())
        })
    }

    fn decompile(&self, target: &Path, function: &str) -> Result<String, String> {
        self.with(target, false, |idb| {
            if !idb.decompiler_available() {
                return Err(
                    "the Hex-Rays decompiler is not available in this IDA install/license".into(),
                );
            }
            let (start, _) =
                locate(idb, function).ok_or_else(|| format!("function not found: {function}"))?;
            let f = idb.function_at(start).ok_or("function vanished")?;
            idb.decompile(&f)
                .map(|c| c.pseudocode())
                .map_err(|e| e.to_string())
        })
    }

    fn disassemble(&self, target: &Path, function: &str) -> Result<String, String> {
        self.with(target, false, |idb| {
            let (start, end) =
                locate(idb, function).ok_or_else(|| format!("function not found: {function}"))?;
            let mut out = String::new();
            let mut ea = start;
            for _ in 0..MAX_LINES {
                if ea >= end {
                    break;
                }
                let m = idb
                    .insn_at(ea)
                    .and_then(|i| i.mnemonic())
                    .unwrap_or_else(|| "?".into());
                out.push_str(&format!("{ea:#x}: {m}\n"));
                match idb.next_head(ea) {
                    Some(n) => ea = n,
                    None => break,
                }
            }
            out.push_str("(mnemonics only; operands are not rendered by this backend)\n");
            Ok(out)
        })
    }

    fn xrefs(&self, target: &Path, addr: u64) -> Result<Vec<XRef>, String> {
        self.with(target, false, |idb| {
            let mut out = Vec::new();
            let mut cur = idb.first_xref_to(addr, XRefQuery::ALL);
            while let Some(x) = cur {
                out.push(XRef {
                    from: x.from(),
                    to: x.to(),
                    kind: format!("{:?}", x.type_()),
                });
                if out.len() >= 200 {
                    break;
                }
                cur = x.next_to();
            }
            Ok(out)
        })
    }

    fn rename(&self, _t: &Path, _a: u64, _n: &str) -> Result<(), String> {
        Err("idalib 0.11 exposes no rename API; rename in the IDA GUI".into())
    }

    fn comment(&self, target: &Path, addr: u64, text: &str) -> Result<(), String> {
        self.with(target, true, |idb| {
            idb.set_cmt(addr, text).map_err(|e| e.to_string())
        })
    }
}

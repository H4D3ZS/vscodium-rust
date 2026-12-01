//! Ghidra backend: `analyzeHeadless` with an ephemeral project and a small
//! post-script generated at run time (no script file is shipped in the repo).
//! The target is imported read-only into a throw-away project and never run;
//! Ghidra itself is user-supplied and never bundled.

use crate::decompiler::{check_arg, Decompiler, XRef};
use crate::model::Function;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const SCRIPT_NAME: &str = "ReaOps.java";
const TIMEOUT: Duration = Duration::from_secs(900);
const MAX_OUT: usize = 400_000;

/// Java post-script: `ReaOps.java <out> <op> [arg]`. Ops: functions, decompile,
/// disasm, xrefs. The result is written to `<out>`.
const SCRIPT: &str = r#"import ghidra.app.script.GhidraScript;
import ghidra.app.decompiler.*;
import ghidra.program.model.listing.*;
import ghidra.program.model.address.*;
import ghidra.program.model.symbol.*;
import java.io.*;

public class ReaOps extends GhidraScript {
  Function find(String q) {
    FunctionManager fm = currentProgram.getFunctionManager();
    try {
      Address a = toAddr(q);
      Function f = a == null ? null : fm.getFunctionContaining(a);
      if (f != null) return f;
    } catch (Exception e) { }
    for (Function f : fm.getFunctions(true)) if (f.getName().equals(q)) return f;
    return null;
  }
  public void run() throws Exception {
    String[] a = getScriptArgs();
    String op = a[1];
    String arg = a.length > 2 ? a[2] : "";
    StringBuilder sb = new StringBuilder();
    if (op.equals("functions")) {
      int n = 0;
      for (Function f : currentProgram.getFunctionManager().getFunctions(true)) {
        if (n++ >= 5000) break;
        sb.append(f.getName()).append('\t').append(f.getEntryPoint()).append('\t').append(f.getBody().getNumAddresses()).append('\n');
      }
    } else if (op.equals("xrefs")) {
      for (Reference r : getReferencesTo(toAddr(arg))) {
        sb.append(r.getFromAddress()).append('\t').append(r.getToAddress()).append('\t').append(r.getReferenceType()).append('\n');
      }
    } else {
      Function f = find(arg);
      if (f == null) { sb.append("ERROR: function not found: ").append(arg); }
      else if (op.equals("decompile")) {
        DecompInterface ifc = new DecompInterface();
        ifc.openProgram(currentProgram);
        DecompileResults res = ifc.decompileFunction(f, 120, monitor);
        sb.append(res.decompileCompleted() ? res.getDecompiledFunction().getC() : "ERROR: decompile failed: " + res.getErrorMessage());
        ifc.dispose();
      } else {
        for (Instruction i : currentProgram.getListing().getInstructions(f.getBody(), true)) {
          sb.append(i.getAddress()).append(": ").append(i.toString()).append('\n');
        }
      }
    }
    try (PrintWriter w = new PrintWriter(a[0], "UTF-8")) { w.print(sb); }
  }
}
"#;

pub struct GhidraHeadless {
    headless: PathBuf,
}

impl GhidraHeadless {
    pub fn new(headless: PathBuf) -> Self {
        Self { headless }
    }

    fn run(&self, target: &Path, op: &str, arg: &str) -> Result<String, String> {
        if !target.is_file() {
            return Err(format!("{} is not a file", target.display()));
        }
        if !arg.is_empty() {
            check_arg(arg)?;
        }
        let work = tempfile::tempdir().map_err(|e| e.to_string())?;
        let scripts = work.path().join("scripts");
        let proj = work.path().join("proj");
        std::fs::create_dir_all(&scripts)
            .and_then(|_| std::fs::create_dir_all(&proj))
            .map_err(|e| e.to_string())?;
        std::fs::write(scripts.join(SCRIPT_NAME), SCRIPT).map_err(|e| e.to_string())?;
        let out = work.path().join("out.txt");
        let log = work.path().join("ghidra.log");
        let logf = std::fs::File::create(&log).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(&self.headless);
        cmd.arg(&proj).arg("rea").arg("-import").arg(target).args([
            "-readOnly",
            "-deleteProject",
            "-analysisTimeoutPerFile",
            "300",
        ]);
        cmd.arg("-scriptPath")
            .arg(&scripts)
            .args(["-postScript", SCRIPT_NAME])
            .arg(&out)
            .arg(op);
        if !arg.is_empty() {
            cmd.arg(arg);
        }
        cmd.stdin(Stdio::null())
            .stdout(logf.try_clone().map_err(|e| e.to_string())?)
            .stderr(logf);
        wait(
            cmd.spawn()
                .map_err(|e| format!("cannot start analyzeHeadless: {e}"))?,
        )?;
        match std::fs::read_to_string(&out) {
            Ok(s) => Ok(core_kit::clip(&s, MAX_OUT).to_string()),
            Err(_) => {
                let tail = std::fs::read_to_string(&log).unwrap_or_default();
                let tail: Vec<&str> = tail.lines().rev().take(8).collect();
                Err(format!(
                    "Ghidra produced no result: {}",
                    tail.into_iter().rev().collect::<Vec<_>>().join(" | ")
                ))
            }
        }
    }
}

fn wait(mut child: std::process::Child) -> Result<(), String> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return Ok(()),
            Ok(None) if start.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Ghidra timed out after 15 minutes".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(200)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn parse_hex(s: &str) -> u64 {
    u64::from_str_radix(s.trim_start_matches("0x"), 16).unwrap_or(0)
}

impl Decompiler for GhidraHeadless {
    fn name(&self) -> &'static str {
        "ghidra"
    }
    fn functions(&self, target: &Path, filter: &str, max: usize) -> Result<Vec<Function>, String> {
        let raw = self.run(target, "functions", "")?;
        let f = filter.to_lowercase();
        Ok(raw
            .lines()
            .filter_map(|l| {
                let mut p = l.split('\t');
                let (name, addr, size) = (p.next()?, p.next()?, p.next()?);
                name.to_lowercase().contains(&f).then(|| Function {
                    name: name.into(),
                    address: parse_hex(addr),
                    size: size.parse().unwrap_or(0),
                })
            })
            .take(max)
            .collect())
    }
    fn decompile(&self, target: &Path, function: &str) -> Result<String, String> {
        self.run(target, "decompile", function)
    }
    fn disassemble(&self, target: &Path, function: &str) -> Result<String, String> {
        self.run(target, "disasm", function)
    }
    fn xrefs(&self, target: &Path, addr: u64) -> Result<Vec<XRef>, String> {
        let raw = self.run(target, "xrefs", &format!("{addr:#x}"))?;
        Ok(raw
            .lines()
            .take(200)
            .filter_map(|l| {
                let mut p = l.split('\t');
                Some(XRef {
                    from: parse_hex(p.next()?),
                    to: parse_hex(p.next()?),
                    kind: p.next()?.into(),
                })
            })
            .collect())
    }
    fn rename(&self, _t: &Path, _a: u64, _n: &str) -> Result<(), String> {
        Err("ghidra backend uses ephemeral read-only projects: renames cannot be saved (use IDA, or rename in the Ghidra GUI)".into())
    }
    fn comment(&self, _t: &Path, _a: u64, _x: &str) -> Result<(), String> {
        Err("ghidra backend uses ephemeral read-only projects: comments cannot be saved (use IDA, or comment in the Ghidra GUI)".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_target_and_bad_args_fail_before_spawning() {
        let g = GhidraHeadless::new(PathBuf::from("/nonexistent/analyzeHeadless"));
        assert!(g.decompile(Path::new("/nonexistent/file"), "main").is_err());
        let me = std::env::current_exe().unwrap();
        assert!(g.decompile(&me, "--evil").unwrap_err().contains("invalid"));
        assert!(g
            .decompile(&me, "main")
            .unwrap_err()
            .contains("cannot start"));
    }

    #[test]
    fn annotations_are_refused_honestly() {
        let g = GhidraHeadless::new(PathBuf::new());
        assert!(g
            .rename(Path::new("x"), 0, "n")
            .unwrap_err()
            .contains("ephemeral"));
    }
}

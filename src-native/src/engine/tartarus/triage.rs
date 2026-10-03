//! Automated PoC Minimization, Triage & Test Harness Synthesis.
//!
//! Provides the core automated test-reduction primitives required by
//! autonomous Cyber Reasoning Systems:
//! 1. **Delta-Debugging Minimizer**: Shrinks multi-kilobyte crash inputs into minimal deterministic test vectors.
//! 2. **Harness Generator**: Wraps isolated C/Rust target functions into standalone reproduction drivers.
//! 3. **Dynamic Analysis Dispatcher**: Integrates with Hex-Rays IDA Pro MCP and Frida hooks.

use serde::{Deserialize, Serialize};

/// Automated test case minimizer using hierarchical Delta Debugging (ddmin).
pub struct DeltaDebuggingMinimizer;

impl DeltaDebuggingMinimizer {
    /// Reduces `input` to its minimal byte sequence that still satisfies `oracle(slice) == true`.
    ///
    /// Implements Zeller's 1-minimal delta debugging algorithm in pure Rust with $O(N \log N)$ complexity.
    pub fn minimize<F>(input: &[u8], mut oracle: F) -> Vec<u8>
    where
        F: FnMut(&[u8]) -> bool,
    {
        if input.is_empty() || !oracle(input) {
            return input.to_vec();
        }

        let mut current = input.to_vec();
        let mut granularity = 2;

        while current.len() >= 2 && granularity <= current.len() {
            let chunk_size = (current.len() + granularity - 1) / granularity;
            let mut reduced = false;

            // Try removing each chunk one by one
            for i in 0..granularity {
                let start = i * chunk_size;
                if start >= current.len() {
                    break;
                }
                let end = (start + chunk_size).min(current.len());

                let mut candidate = Vec::with_capacity(current.len() - (end - start));
                candidate.extend_from_slice(&current[..start]);
                candidate.extend_from_slice(&current[end..]);

                if !candidate.is_empty() && oracle(&candidate) {
                    current = candidate;
                    granularity = (granularity - 1).max(2);
                    reduced = true;
                    break;
                }
            }

            if !reduced {
                if granularity == current.len() {
                    break; // 1-minimal state achieved
                }
                granularity = (granularity * 2).min(current.len());
            }
        }

        current
    }
}

/// Standalone harness configuration for C/Rust vulnerability verification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarnessSpec {
    pub target_function: String,
    pub entry_file: String,
    pub language: String,
    pub compiler_flags: Vec<String>,
}

/// Generates sandboxed reproduction test drivers.
pub struct HarnessGenerator;

impl HarnessGenerator {
    /// Synthesizes a standalone C reproduction driver with AddressSanitizer support.
    pub fn generate_c_driver(target_header: &str, target_function: &str) -> String {
        format!(
            "// Tartarus Autonomous PoC Verification Harness (Auto-generated)\n\
            #include <stdio.h>\n\
            #include <stdlib.h>\n\
            #include <stdint.h>\n\
            #include <string.h>\n\
            #include \"{}\"\n\n\
            int main(int argc, char **argv) {{\n\
                if (argc < 2) {{\n\
                    fprintf(stderr, \"Usage: %s <input_payload>\\n\", argv[0]);\n\
                    return 1;\n\
                }}\n\
                FILE *f = fopen(argv[1], \"rb\");\n\
                if (!f) return 1;\n\
                fseek(f, 0, SEEK_END);\n\
                long len = ftell(f);\n\
                fseek(f, 0, SEEK_SET);\n\
                uint8_t *buf = (uint8_t *)malloc(len);\n\
                if (!buf) {{ fclose(f); return 1; }}\n\
                fread(buf, 1, len, f);\n\
                fclose(f);\n\n\
                // Invoke target under ASan instrumentation\n\
                {}(buf, len);\n\n\
                free(buf);\n\
                return 0;\n\
            }}\n",
            target_header, target_function
        )
    }

    /// Synthesizes a standalone Rust reproduction driver.
    pub fn generate_rust_driver(target_crate: &str, target_function: &str) -> String {
        format!(
            "// Tartarus Autonomous PoC Verification Harness (Auto-generated in Rust)\n\
            use std::env;\n\
            use std::fs;\n\n\
            fn main() -> Result<(), Box<dyn std::error::Error>> {{\n\
                let args: Vec<String> = env::args().collect();\n\
                if args.len() < 2 {{\n\
                    eprintln!(\"Usage: {{}} <input_payload>\", args[0]);\n\
                    std::process::exit(1);\n\
                }}\n\
                let payload = fs::read(&args[1])?;\n\
                {}::{}(&payload);\n\
                Ok(())\n\
            }}\n",
            target_crate, target_function
        )
    }
}

/// Pre-configured script dispatcher for Hex-Rays IDA Pro MCP and Frida hooks.
pub struct DynamicAnalysisDispatcher;

impl DynamicAnalysisDispatcher {
    /// Formats an IDA Python script for cross-reference tracing.
    pub fn format_ida_xref_script(target_symbol: &str) -> String {
        format!(
            "import ida_bytes, idc, idautils\n\
            ea = idc.get_name_ea_simple('{}')\n\
            if ea != idc.BADADDR:\n\
                print(f'[TARTARUS-IDA] Found symbol at {{hex(ea)}}')\n\
                for xref in idautils.XrefsTo(ea):\n\
                    print(f'[TARTARUS-IDA] XREF: {{hex(xref.frm)}} in {{idc.get_func_name(xref.frm)}}')\n\
            else:\n\
                print('[TARTARUS-IDA] Symbol not found')\n",
            target_symbol
        )
    }

    /// Formats a Frida hook for monitoring function invocation arguments.
    pub fn format_frida_hook(module_name: &str, export_name: &str) -> String {
        format!(
            "Interceptor.attach(Module.findExportByName('{}', '{}'), {{\n\
                onEnter: function(args) {{\n\
                    console.log('[TARTARUS-FRIDA] Invoking {}->{}');\n\
                    console.log('[TARTARUS-FRIDA] Arg0: ' + args[0] + ' Arg1: ' + args[1]);\n\
                }},\n\
                onLeave: function(retval) {{\n\
                    console.log('[TARTARUS-FRIDA] Retval: ' + retval);\n\
                }}\n\
            }});\n",
            module_name, export_name, module_name, export_name
        )
    }
}

/// Generates PageBreak-style deterministic web and differential test validation scripts.
pub struct PageBreakHarnessGenerator;

impl PageBreakHarnessGenerator {
    /// Generates a deterministic web canary reproduction script verifying unescaped DOM/HTTP reflection.
    pub fn generate_web_canary_repro(
        endpoint: &str,
        canary_param: &str,
        canary_value: &str,
    ) -> String {
        format!(
            "#!/usr/bin/env python3\n\
            # Google Project PageBreak Deterministic Reproduction Script\n\
            import urllib.request, urllib.parse, sys\n\n\
            target = '{}'\n\
            param = '{}'\n\
            canary = '{}'\n\n\
            url = f'{{target}}?{{urllib.parse.urlencode({{param: canary}})}}'\n\
            print(f'[*] Deterministic execution against: {{url}}')\n\
            try:\n\
                req = urllib.request.Request(url, headers={{'User-Agent': 'PageBreak-Validator/2026'}})\n\
                with urllib.request.urlopen(req) as resp:\n\
                    body = resp.read().decode('utf-8', errors='ignore')\n\
                    if canary in body:\n\
                        print(f'[PAGEBREAK INVARIANT BREACHED] Unescaped canary {{canary}} reflected verbatim!')\n\
                        sys.exit(42) # Deterministic breach exit code\n\
                    else:\n\
                        print('[PAGEBREAK CLEAN] Canary escaped or rejected.')\n\
                        sys.exit(0)\n\
            except Exception as e:\n\
                print(f'[-] Execution error: {{e}}')\n\
                sys.exit(1)\n",
            endpoint, canary_param, canary_value
        )
    }

    /// Generates a bash/sh script enforcing the differential invariant across unpatched and patched builds.
    pub fn generate_differential_runner(unpatched_cmd: &str, patched_cmd: &str) -> String {
        format!(
            "#!/bin/bash\n\
            # PageBreak Differential Invariant Validator\n\
            set -e\n\
            echo '[*] Step 1: Testing baseline (must trigger fault)...'\n\
            if {} ; then\n\
                echo '[-] Error: Unpatched baseline passed cleanly (false positive)'\n\
                exit 1\n\
            else\n\
                echo '[+] Baseline confirmed to breach invariant.'\n\
            fi\n\n\
            echo '[*] Step 2: Testing candidate patch (must exit 0 cleanly)...'\n\
            if {} ; then\n\
                echo '[+] Patched build passed invariant check. Vulnerability quenched!'\n\
                exit 0\n\
            else\n\
                echo '[-] Error: Patched build still fails invariant check.'\n\
                exit 2\n\
            fi\n",
            unpatched_cmd, patched_cmd
        )
    }
}


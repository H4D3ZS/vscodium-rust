//! Dynamic web-application security audit of a live URL via the stealth browser.
//! Scope-guarded to an authorized, operator-approved engagement (see
//! `domain::security::scope::web_target`).
use super::registry::{AiTools, ToolDefinition};
use super::schemas::{obj_schema, str_prop, td};
use anyhow::{anyhow, Result};
use serde_json::{json, Value};
use std::fs;

impl AiTools {
    /// DYNAMIC web-app audit against a live URL via the stealth browser. Audits
    /// headers, cookie flags, forms, and mixed content into CWE-tagged findings +
    /// a Markdown report. Authorized pentest / bug-bounty use only.
    pub(crate) async fn web_security_audit(&self, args: Value) -> Result<Value> {
        let url = args
            .get("url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("Missing url"))?
            .to_string();
        // Scope gate: only audit hosts inside an authorized, approved engagement.
        crate::domain::security::scope::web_target::authorize_url(
            &self.mcp_registry.guard,
            &self.get_root_path(),
            "web_security_audit",
            &url,
        )
        .map_err(|e| anyhow!(e))?;
        let write_report = args
            .get("write_report")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        // Severity ordering for sort (CRITICAL highest).
        fn rank(s: &str) -> u8 {
            match s.to_uppercase().as_str() {
                "CRITICAL" => 0,
                "HIGH" => 1,
                "MEDIUM" => 2,
                "LOW" => 3,
                _ => 4,
            }
        }
        let mut findings: Vec<Value> = Vec::new();
        let mut n = 0u32;
        let mut add = |findings: &mut Vec<Value>,
                       sev: &str,
                       cwe: &str,
                       cat: &str,
                       title: &str,
                       evidence: String,
                       remediation: &str,
                       confidence: &str| {
            n += 1;
            findings.push(json!({
                "id": format!("WEB-{:03}", n),
                "title": title,
                "severity": sev,
                "cwe": cwe,
                "category": cat,
                "path": url,
                "line": 0,
                "evidence": evidence.chars().take(300).collect::<String>(),
                "remediation": remediation,
                "confidence": confidence,
            }));
        };

        // ── Fetch the target ─────────────────────────────────────────────────
        self.browser_state
            .ensure_started()
            .await
            .map_err(|e| anyhow!("browser start failed: {e}"))?;
        let nav = self
            .browser_state
            .cmd("navigate", json!({ "url": url }), 60)
            .await
            .map_err(|e| anyhow!("navigate failed: {e}"))?;
        self.browser_state.refresh_cache(&url).await;

        let final_url = nav
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or(&url)
            .to_string();
        let is_https = final_url.starts_with("https://");
        let http_status = nav.get("status").cloned().unwrap_or(json!(null));
        let headers = nav.get("headers").cloned().unwrap_or_else(|| json!({}));
        let hget = |name: &str| {
            headers
                .get(name)
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
        };

        // ── Pass 1: response security headers (table-driven) ───────────────
        struct HeaderCheck {
            name: &'static str,
            severity: &'static str,
            cwe: &'static str,
            title: &'static str,
            evidence: &'static str,
            remediation: &'static str,
            https_only: bool,
            condition: fn(&str, bool) -> bool, // (csp_value, is_https) -> should_check
        }

        static HEADER_CHECKS: &[HeaderCheck] = &[
            HeaderCheck {
                name: "content-security-policy", severity: "MEDIUM", cwe: "CWE-693",
                title: "Missing Content-Security-Policy",
                evidence: "No `content-security-policy` response header",
                remediation: "Define a restrictive CSP (default-src 'self'; …) to mitigate XSS/data injection.",
                https_only: false, condition: |_csp, _| true,
            },
            HeaderCheck {
                name: "strict-transport-security", severity: "MEDIUM", cwe: "CWE-319",
                title: "Missing HSTS (Strict-Transport-Security)",
                evidence: "HTTPS page without `strict-transport-security`",
                remediation: "Send `Strict-Transport-Security: max-age=63072000; includeSubDomains; preload`.",
                https_only: true, condition: |_csp, _| true,
            },
            HeaderCheck {
                name: "x-frame-options", severity: "MEDIUM", cwe: "CWE-1021",
                title: "Clickjacking: no X-Frame-Options / frame-ancestors",
                evidence: "Neither `x-frame-options` nor CSP `frame-ancestors` present",
                remediation: "Add `X-Frame-Options: DENY` or CSP `frame-ancestors 'none'`.",
                https_only: false, condition: |csp, _| !csp.to_lowercase().contains("frame-ancestors"),
            },
            HeaderCheck {
                name: "x-content-type-options", severity: "LOW", cwe: "CWE-693",
                title: "Missing X-Content-Type-Options",
                evidence: "No `x-content-type-options: nosniff`",
                remediation: "Add `X-Content-Type-Options: nosniff` to stop MIME sniffing.",
                https_only: false, condition: |_csp, _| true,
            },
            HeaderCheck {
                name: "referrer-policy", severity: "LOW", cwe: "CWE-200",
                title: "Missing Referrer-Policy",
                evidence: "No `referrer-policy` header",
                remediation: "Add `Referrer-Policy: strict-origin-when-cross-origin`.",
                https_only: false, condition: |_csp, _| true,
            },
            HeaderCheck {
                name: "permissions-policy", severity: "INFO", cwe: "CWE-693",
                title: "Missing Permissions-Policy",
                evidence: "No `permissions-policy` header",
                remediation: "Restrict powerful features via `Permissions-Policy`.",
                https_only: false, condition: |_csp, _| true,
            },
        ];

        let csp = hget("content-security-policy").unwrap_or_default();
        for check in HEADER_CHECKS {
            if check.https_only && !is_https {
                continue;
            }
            if !(check.condition)(&csp, is_https) {
                continue;
            }
            if hget(check.name).is_none() {
                add(
                    &mut findings,
                    check.severity,
                    check.cwe,
                    "headers",
                    check.title,
                    check.evidence.to_string(),
                    check.remediation,
                    "high",
                );
            }
        }
        // Information-disclosure banners.
        for (h, label) in [
            ("server", "Server"),
            ("x-powered-by", "X-Powered-By"),
            ("x-aspnet-version", "X-AspNet-Version"),
            ("x-aspnetmvc-version", "X-AspNetMvc-Version"),
        ] {
            if let Some(v) = hget(h) {
                if !v.trim().is_empty() {
                    add(
                        &mut findings,
                        "LOW",
                        "CWE-200",
                        "info-disclosure",
                        &format!("Version/tech disclosure via {} header", label),
                        format!("{}: {}", label, v),
                        "Suppress or genericize version banners to slow fingerprinting.",
                        "high",
                    );
                }
            }
        }

        // ── Pass 2: cookie flags (table-driven) ────────────────────────────
        struct CookieCheck {
            condition: fn(bool, bool, &str) -> bool, // (secure, http_only, same_site) -> should_flag
            severity: &'static str,
            cwe: &'static str,
            title: &'static str,
            evidence_fn: fn(&str) -> String, // cookie_name -> evidence
            remediation: &'static str,
            confidence: &'static str,
        }

        static COOKIE_CHECKS: &[CookieCheck] = &[
            CookieCheck {
                condition: |secure, _, _| !secure,
                severity: "MEDIUM",
                cwe: "CWE-614",
                title: "Cookie without Secure flag",
                evidence_fn: |name| format!("Cookie `{}` lacks Secure on an HTTPS site", name),
                remediation: "Set the `Secure` attribute so cookies are only sent over TLS.",
                confidence: "high",
            },
            CookieCheck {
                condition: |_, http_only, _| !http_only,
                severity: "MEDIUM",
                cwe: "CWE-1004",
                title: "Cookie without HttpOnly flag",
                evidence_fn: |name| {
                    format!(
                        "Cookie `{}` is readable from JavaScript (no HttpOnly)",
                        name
                    )
                },
                remediation: "Set `HttpOnly` to block script access (XSS token theft).",
                confidence: "medium",
            },
            CookieCheck {
                condition: |_, _, same_site| {
                    same_site.is_empty() || same_site.eq_ignore_ascii_case("none")
                },
                severity: "LOW",
                cwe: "CWE-1275",
                title: "Cookie with weak SameSite policy",
                evidence_fn: |name| format!("Cookie `{}` SameSite='(weak)'", name),
                remediation: "Set `SameSite=Lax` or `Strict` to reduce CSRF exposure.",
                confidence: "medium",
            },
        ];

        if let Ok(ck) = self.browser_state.cmd("cookies", json!({}), 15).await {
            if let Some(cookies) = ck.get("cookies").and_then(|v| v.as_array()) {
                for c in cookies {
                    let name = c.get("name").and_then(|v| v.as_str()).unwrap_or("?");
                    let secure = c.get("secure").and_then(|v| v.as_bool()).unwrap_or(false);
                    let http_only = c.get("httpOnly").and_then(|v| v.as_bool()).unwrap_or(false);
                    let same_site = c.get("sameSite").and_then(|v| v.as_str()).unwrap_or("");
                    for check in COOKIE_CHECKS {
                        if (check.condition)(secure, http_only, same_site) {
                            add(
                                &mut findings,
                                check.severity,
                                check.cwe,
                                "cookies",
                                check.title,
                                (check.evidence_fn)(name),
                                check.remediation,
                                check.confidence,
                            );
                        }
                    }
                }
            }
        }

        // ── Pass 3: forms (injection / auth surface) ─────────────────────────
        if let Ok(fm) = self.browser_state.cmd("forms", json!({}), 15).await {
            if let Some(forms) = fm.get("forms").and_then(|v| v.as_array()) {
                for f in forms {
                    let action = f.get("action").and_then(|v| v.as_str()).unwrap_or("");
                    let method = f
                        .get("method")
                        .and_then(|v| v.as_str())
                        .unwrap_or("get")
                        .to_lowercase();
                    let inputs = f
                        .get("inputs")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let has_password = inputs
                        .iter()
                        .any(|i| i.get("type").and_then(|v| v.as_str()) == Some("password"));
                    let has_csrf = inputs.iter().any(|i| {
                        let nm = i
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_lowercase();
                        nm.contains("csrf")
                            || nm.contains("xsrf")
                            || nm.contains("authenticity")
                            || nm.contains("requestverificationtoken")
                            || nm == "_token"
                    });
                    if has_password && !is_https {
                        add(
                            &mut findings,
                            "HIGH",
                            "CWE-319",
                            "forms",
                            "Password form served over HTTP",
                            format!("Form action=`{}` collects a password without TLS", action),
                            "Serve the page and submit credentials only over HTTPS.",
                            "high",
                        );
                    }
                    if has_password && action.starts_with("http://") {
                        add(
                            &mut findings,
                            "HIGH",
                            "CWE-319",
                            "forms",
                            "Credentials submitted to an insecure (http://) endpoint",
                            format!("Form action=`{}`", action),
                            "Point the form action at an https:// endpoint.",
                            "high",
                        );
                    }
                    if has_password && method == "get" {
                        add(
                            &mut findings,
                            "MEDIUM",
                            "CWE-598",
                            "forms",
                            "Credentials sent via GET (logged in URLs)",
                            format!("Form method=GET action=`{}` with a password field", action),
                            "Use POST for credential submission.",
                            "high",
                        );
                    }
                    if method == "post" && !has_csrf {
                        add(
                            &mut findings,
                            "MEDIUM",
                            "CWE-352",
                            "forms",
                            "POST form without an apparent CSRF token",
                            format!(
                                "Form action=`{}` (POST) has no hidden csrf/token field",
                                action
                            ),
                            "Add a per-request anti-CSRF token and verify it server-side.",
                            "low",
                        );
                    }
                }
            }
        }

        // ── Pass 4: mixed content ────────────────────────────────────────────
        if is_https {
            if let Ok(ct) = self.browser_state.cmd("content", json!({}), 20).await {
                let html = ct.get("html").and_then(|v| v.as_str()).unwrap_or("");
                let mut samples: Vec<String> = Vec::new();
                for attr in [
                    "src=\"http://",
                    "href=\"http://",
                    "src='http://",
                    "href='http://",
                ] {
                    let mut idx = 0;
                    while let Some(pos) = html[idx..].find(attr) {
                        let start = idx + pos + attr.len();
                        let end = html[start..]
                            .find(['"', '\''])
                            .map(|e| start + e)
                            .unwrap_or(start);
                        let u = &html[start..end.min(start + 120)];
                        if !u.is_empty() && samples.len() < 5 && !samples.iter().any(|s| s == u) {
                            samples.push(u.to_string());
                        }
                        idx = start;
                        if samples.len() >= 5 {
                            break;
                        }
                    }
                }
                if !samples.is_empty() {
                    add(&mut findings, "MEDIUM", "CWE-319", "mixed-content",
                        "Mixed content: insecure resources on an HTTPS page",
                        format!("http:// resources: {}", samples.join(", ")),
                        "Load all sub-resources over HTTPS (or protocol-relative) to prevent MITM tampering.", "high");
                }
            }
        }

        // ── Consolidate + sort ───────────────────────────────────────────────
        findings
            .sort_by_key(|f| rank(f.get("severity").and_then(|v| v.as_str()).unwrap_or("INFO")));
        let mut by_sev: std::collections::BTreeMap<String, u64> = std::collections::BTreeMap::new();
        for f in &findings {
            let s = f
                .get("severity")
                .and_then(|v| v.as_str())
                .unwrap_or("INFO")
                .to_uppercase();
            *by_sev.entry(s).or_insert(0) += 1;
        }

        // ── Write Markdown report ────────────────────────────────────────────
        let mut report_path = String::new();
        if write_report {
            let root = self.root_path.lock().await.clone();
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let slug = crate::pentest_report::slugify_host(&url);
            let reports_dir = root.join("reports").join(&slug);
            let _ = fs::create_dir_all(&reports_dir);
            let file = reports_dir.join(format!("PENTEST-REPORT-{}.md", ts));
            let md = crate::pentest_report::render_web_pentest_report(
                crate::pentest_report::ReportMeta {
                    target: &url,
                    final_url: &final_url,
                    http_status: &http_status.to_string(),
                    assessment_type: "External Web Application (Automated)",
                    in_scope: &format!("- `{}`\n- Final resolved URL: `{}`", url, final_url),
                    out_of_scope: "- localhost / 127.0.0.1 / LAN\n- Unrelated domain spellings\n- Third-party assets unless explicitly scoped",
                },
                &findings,
            );
            if fs::write(&file, md).is_ok() {
                report_path = file
                    .strip_prefix(&root)
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .to_string();
            }
        }

        Ok(json!({
            "status": "success",
            "target": url,
            "final_url": final_url,
            "http_status": http_status,
            "total_findings": findings.len(),
            "by_severity": by_sev,
            "report_path": report_path,
            "findings": findings,
            "summary": format!("Web audit of {}: {} finding(s). Report: {}",
                final_url, findings.len(),
                if report_path.is_empty() { "(not written)".to_string() } else { report_path.clone() }),
            "open_preview_hint": if report_path.is_empty() { Value::Null } else {
                json!({ "path": report_path, "preview": true })
            },
        }))
    }
}

/// Tool schema for `web_security_audit`, chained into the global tool set.
pub fn defs() -> Vec<ToolDefinition> {
    vec![td(
        "web_security_audit",
        "Perform a web application security audit.",
        obj_schema(&["url"], json!({ "url": str_prop("Target URL") })),
    )]
}

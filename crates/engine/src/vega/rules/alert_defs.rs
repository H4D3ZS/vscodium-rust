//! Alert catalogue: title, class and severity for every finding type the rules raise.
//!
//! The alert keys follow Subgraph Vega's naming (they appear in reports and
//! dedupe keys), but the wording here is our own.

use crate::vega::model::Severity::{self, High, Info, Low, Medium};

/// `(type_key, class, severity, title)`
pub const ALERTS: &[(&str, &str, Severity, &str)] = &[
    (
        "xs-script-include",
        "Environment",
        High,
        "Script loaded from another registrable domain",
    ),
    (
        "insecure-script-include",
        "Environment",
        High,
        "Plain-HTTP script included by an HTTPS page",
    ),
    (
        "vauthhttp",
        "Environment",
        High,
        "Password form submitted without TLS",
    ),
    (
        "vautocomplete",
        "Environment",
        Low,
        "Password field allows browser autocomplete",
    ),
    (
        "vdirlist",
        "Configuration Error",
        Low,
        "Directory index exposed",
    ),
    (
        "vfileupload",
        "Environment",
        Info,
        "File upload form present",
    ),
    (
        "vhttpauth",
        "Configuration Error",
        High,
        "HTTP authentication challenge over cleartext",
    ),
    (
        "vinfo-1918",
        "Information",
        Low,
        "Private network addresses disclosed",
    ),
    (
        "vinfo-ajax",
        "Information",
        Info,
        "Client-side AJAX code present",
    ),
    (
        "vinfo-bash-inject",
        "Information",
        High,
        "Bash environment-variable command execution",
    ),
    ("vinfo-blank", "Information", Info, "Empty response body"),
    (
        "vinfo-code-inject",
        "Information",
        High,
        "Server-side code evaluation of input",
    ),
    (
        "vinfo-comments",
        "Information",
        Info,
        "Revealing HTML comments",
    ),
    (
        "vinfo-cookie-httponly",
        "Information",
        Info,
        "Cookie lacks the HttpOnly attribute",
    ),
    (
        "vinfo-cookie-scope",
        "Information",
        Info,
        "Cookie domain broader than the host",
    ),
    (
        "vinfo-cookie-secure",
        "Information",
        Info,
        "Cookie lacks the Secure attribute",
    ),
    (
        "vinfo-crossdomain-aafd-domain-wildcard",
        "Information",
        High,
        "Cross-domain policy allows access from any domain",
    ),
    (
        "vinfo-crossdomain-aafd-domain-wildcardtld",
        "Information",
        Low,
        "Cross-domain policy allows access from a whole TLD",
    ),
    (
        "vinfo-crossdomain-aafd-secure-false",
        "Information",
        Low,
        "Cross-domain policy access not restricted to HTTPS",
    ),
    (
        "vinfo-crossdomain-ahrf-domain-wildcard",
        "Information",
        Info,
        "Cross-domain header policy allows any domain",
    ),
    (
        "vinfo-crossdomain-ahrf-domain-wildcardtld",
        "Information",
        Info,
        "Cross-domain header policy allows a whole TLD",
    ),
    (
        "vinfo-crossdomain-ahrf-headers-wildcard",
        "Information",
        Info,
        "Cross-domain policy allows any request header",
    ),
    (
        "vinfo-crossdomain-ahrf-secure-false",
        "Information",
        Low,
        "Cross-domain header policy not restricted to HTTPS",
    ),
    (
        "vinfo-crossdomain-sc-policies-all",
        "Information",
        Info,
        "Cross-domain site-control permits all policies",
    ),
    (
        "vinfo-differential-lfi",
        "Error Message",
        High,
        "Response changed when a path probe was sent (possible file include)",
    ),
    (
        "vinfo-differential-xpath",
        "Error Message",
        High,
        "Response changed under XPath probes (possible XPath injection)",
    ),
    (
        "vinfo-emails",
        "Information",
        Low,
        "Email addresses exposed",
    ),
    (
        "vinfo-errorpages-asp",
        "Information",
        Low,
        "ASP.NET error page",
    ),
    (
        "vinfo-errorpages-cf",
        "Information",
        Medium,
        "ColdFusion error output",
    ),
    (
        "vinfo-errorpages-django",
        "Information",
        Medium,
        "Django debug output",
    ),
    (
        "vinfo-errorpages-http",
        "Information",
        Info,
        "Web server error page",
    ),
    (
        "vinfo-errorpages-java",
        "Information",
        Medium,
        "Java error output",
    ),
    (
        "vinfo-errorpages-php",
        "Information",
        Medium,
        "PHP error output",
    ),
    (
        "vinfo-errorpages-ruby",
        "Information",
        Medium,
        "Ruby on Rails error page",
    ),
    (
        "vinfo-feeds",
        "Information",
        Info,
        "Syndication feed advertised",
    ),
    (
        "vinfo-format-string",
        "Input Validation Error",
        High,
        "Format string specifiers change the response",
    ),
    (
        "vinfo-header-inject",
        "Input Validation Error",
        Medium,
        "Response header injection",
    ),
    (
        "vinfo-http-trace",
        "Configuration Error",
        Medium,
        "HTTP TRACE method enabled",
    ),
    (
        "vinfo-insecure-cors-ac",
        "Information",
        High,
        "CORS policy allows every origin",
    ),
    (
        "vinfo-integer-overflow",
        "Boundary Condition Error",
        High,
        "Boundary integers change the response",
    ),
    (
        "vinfo-lfi",
        "Access Validation Error",
        High,
        "Local file inclusion",
    ),
    ("vinfo-metatags", "Information", Info, "Revealing meta tags"),
    (
        "vinfo-missing-charset",
        "Information",
        Info,
        "No character set declared",
    ),
    (
        "vinfo-oracle",
        "Information",
        Info,
        "Oracle application server signature",
    ),
    (
        "vinfo-paths",
        "Information",
        Medium,
        "Server filesystem paths disclosed",
    ),
    (
        "vinfo-rfi",
        "Input Validation Error",
        High,
        "Remote file inclusion",
    ),
    (
        "vinfo-securecookie-insecurechannel",
        "Information",
        Info,
        "Secure cookie set over plain HTTP",
    ),
    (
        "vinfo-sessioncookie-httponly",
        "Information",
        High,
        "Session cookie lacks the HttpOnly attribute",
    ),
    (
        "vinfo-sessioncookie-secure",
        "Information",
        High,
        "Session cookie lacks the Secure attribute",
    ),
    (
        "vinfo-shell-inject",
        "Information",
        High,
        "Operating-system command injection",
    ),
    (
        "vinfo-source",
        "Information",
        Medium,
        "Server-side source code in the response",
    ),
    (
        "vinfo-sql-error",
        "Error Message",
        High,
        "Database error text (possible SQL injection)",
    ),
    (
        "vinfo-sql-inject",
        "Input Validation Error",
        High,
        "SQL injection",
    ),
    (
        "vinfo-ssrf-metadata-leak",
        "Input Validation Error",
        High,
        "Cloud metadata or local file content in response (possible SSRF)",
    ),
    (
        "vinfo-unsafe-charset-body",
        "Information",
        Info,
        "Unusual character set in the HTML body",
    ),
    (
        "vinfo-unsafe-charset-header",
        "Information",
        Info,
        "Unusual character set in the Content-Type header",
    ),
    (
        "vinfo-url-inject",
        "Input Validation Error",
        Medium,
        "Attacker-controlled redirect target",
    ),
    ("vinfo-wsdl", "Information", Info, "WSDL document exposed"),
    (
        "vinfo-xframeoptions",
        "Information",
        Info,
        "Missing or invalid X-Frame-Options header",
    ),
    (
        "vinfo-xml-inject",
        "Input Validation Error",
        Medium,
        "Possible XML injection",
    ),
    (
        "vinfo-xss",
        "Input Validation Error",
        High,
        "Injected marker reflected in the response",
    ),
    (
        "vinfo-xss-filter-disabled",
        "Information",
        Info,
        "Browser XSS filter switched off by header",
    ),
    (
        "vpii-cc",
        "Personally Identifiable Information (PII)",
        High,
        "Payment card numbers in the response",
    ),
    (
        "vpii-ssnsin-sin",
        "Information",
        High,
        "Canadian social insurance numbers in the response",
    ),
    (
        "vpii-ssnsin-ssn",
        "Information",
        High,
        "US social security numbers in the response",
    ),
    (
        "vvcs-users",
        "Information",
        Info,
        "Version-control keyword string",
    ),
];

/// Resolved `(title, severity)`; unknown keys fall back to the key at `Info`.
pub fn lookup(type_key: &str) -> (String, Severity) {
    ALERTS
        .iter()
        .find(|a| a.0 == type_key)
        .map_or_else(|| (type_key.to_string(), Info), |a| (a.3.to_string(), a.2))
}

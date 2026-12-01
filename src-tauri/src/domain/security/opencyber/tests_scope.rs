use super::scope::Scope;
use super::target::{Host, Target};

fn scope(include: &[&str], exclude: &[&str]) -> Scope {
    let own = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    Scope::new(&own(include), &own(exclude)).expect("valid scope")
}

fn assert_in(scope: &Scope, targets: &[&str]) {
    for t in targets {
        assert!(
            scope.check(t).is_ok(),
            "{t} should be in scope: {:?}",
            scope.check(t).err()
        );
    }
}

fn assert_out(scope: &Scope, targets: &[&str]) {
    for t in targets {
        assert!(scope.check(t).is_err(), "{t} must be refused");
    }
}

#[test]
fn exact_host_does_not_include_subdomains() {
    let s = scope(&["example.com"], &[]);
    assert_in(
        &s,
        &[
            "example.com",
            "EXAMPLE.com.",
            "example.com:8443",
            "https://example.com/a",
        ],
    );
    assert_out(&s, &["api.example.com", "example.org", "notexample.com"]);
}

#[test]
fn wildcard_matches_subdomains_but_not_apex_or_lookalikes() {
    let s = scope(&["*.example.com"], &[]);
    assert_in(
        &s,
        &[
            "api.example.com",
            "a.b.example.com",
            "https://x.example.com:444/p?q=1",
        ],
    );
    assert_out(
        &s,
        &[
            "example.com",
            "evilexample.com",
            "api.example.com.evil.net",
            "*.example.com",
        ],
    );
}

#[test]
fn cidr_requires_full_containment() {
    let s = scope(&["10.20.0.0/16", "2001:db8::/48", "192.0.2.7"], &[]);
    assert_in(
        &s,
        &[
            "10.20.3.4",
            "10.20.3.0/24",
            "10.20.0.0/16",
            "10.20.3.4:22",
            "2001:db8::1",
        ],
    );
    assert_in(
        &s,
        &[
            "[2001:db8::1]:443",
            "http://10.20.0.1/",
            "::ffff:10.20.0.1",
            "192.0.2.7",
        ],
    );
    assert_out(
        &s,
        &[
            "10.21.0.1",
            "10.20.0.0/15",
            "0.0.0.0/0",
            "2001:db9::1",
            "192.0.2.8",
        ],
    );
}

#[test]
fn ip_spellings_are_canonicalised_or_refused() {
    let s = scope(&["10.20.0.0/16"], &[]);
    // 169090561 == 10.20.0.1, 134744072 == 8.8.8.8; URL parsing resolves both.
    assert_in(&s, &["http://169090561/"]);
    assert_out(
        &s,
        &[
            "http://134744072/",
            "169090561",
            "0x0a140001",
            "10.20.0.1-9",
        ],
    );
    assert_out(&s, &["10.20.0.*", "10.20.0.1,2", "10.20.0.1 8.8.8.8"]);
}

#[test]
fn url_host_extraction_refuses_confusable_authorities() {
    let s = scope(&["good.com"], &[]);
    assert_in(
        &s,
        &[
            "https://good.com/redirect?to=https://evil.com",
            "https://good.com#@evil.com",
        ],
    );
    assert_out(
        &s,
        &[
            "https://good.com@evil.com/",
            "https://evil.com@good.com/",
            "https://evil.com\\@good.com/",
            "https://good.com%2eevil.com/",
            "https://{good.com,evil.com}/",
            "https://evil.com/https://good.com",
            "https://gооd.com/",
            "file://good.com/etc/passwd",
            "gopher://good.com/",
            "https:///good",
            "-oX",
            "@targets.txt",
            "good.com/path",
        ],
    );
    let Ok(Target::Url { host, .. }) = s.check("HTTPS://Good.COM:8080/x") else {
        panic!("expected a URL target")
    };
    assert_eq!(host, Host::Name("good.com".into()));
}

#[test]
fn exclusions_win_over_inclusions() {
    let s = scope(
        &["*.example.com", "10.0.0.0/8"],
        &["admin.example.com", "10.9.0.0/16"],
    );
    assert_in(&s, &["www.example.com", "10.1.0.1", "10.1.0.0/16"]);
    // A network that merely overlaps an exclusion is refused too.
    assert_out(
        &s,
        &[
            "admin.example.com",
            "https://admin.example.com/",
            "10.9.1.1",
            "10.0.0.0/8",
        ],
    );
}

#[test]
fn url_scope_is_origin_and_path_prefix() {
    let s = scope(&["https://api.example.com/v1/"], &[]);
    assert_in(
        &s,
        &[
            "https://api.example.com/v1",
            "https://api.example.com/v1/users?id=1",
        ],
    );
    assert_out(
        &s,
        &[
            "https://api.example.com/",
            "https://api.example.com/v10",
            "https://api.example.com/v1/../admin",
            "https://api.example.com/v1/%2e%2e/admin",
            "https://api.example.com/v1/..%2fadmin",
            "http://api.example.com/v1/",
            "https://api.example.com:8443/v1/",
            "api.example.com",
        ],
    );
}

#[test]
fn excluded_paths_resist_encoding_scheme_and_port_changes() {
    let s = scope(&["example.com"], &["https://example.com/admin"]);
    assert_in(
        &s,
        &[
            "example.com",
            "https://example.com/",
            "https://example.com/administrator",
        ],
    );
    assert_out(
        &s,
        &[
            "https://example.com/admin",
            "http://example.com:8080/Admin/x",
            "https://example.com/%61dmin",
            "https://example.com//admin",
            "https://example.com/a/..%2fadmin",
        ],
    );
    assert!(s.has_path_exclusions(&Host::Name("example.com".into())));
}

#[test]
fn whole_host_url_exclusion_also_blocks_bare_host() {
    let s = scope(&["*.example.com"], &["https://legacy.example.com"]);
    assert_out(&s, &["legacy.example.com"]);
}

#[test]
fn enumeration_needs_an_in_scope_domain() {
    let s = scope(&["*.example.com", "single.test"], &["*.corp.example.com"]);
    assert!(s.check_enumeration("example.com").is_ok());
    assert!(s.check_enumeration("dev.example.com").is_ok());
    assert!(s.check_enumeration("single.test").is_ok());
    assert!(s.check_enumeration("a.corp.example.com").is_err());
    assert!(s.check_enumeration("other.com").is_err());
    assert!(s.check_enumeration("com").is_err());
    assert!(s.check_enumeration("https://example.com").is_err());
}

#[test]
fn overly_broad_or_malformed_entries_are_rejected() {
    for entry in [
        "*",
        "*.com",
        "0.0.0.0/0",
        "10.0.0.0/7",
        "::/0",
        "ex ample.com",
        "a.com:80",
    ] {
        assert!(
            Scope::new(&[entry.to_string()], &[]).is_err(),
            "{entry} must be rejected"
        );
    }
    // A bad exclusion must not be silently dropped.
    assert!(Scope::new(&["a.com".into()], &["bad entry".into()]).is_err());
}

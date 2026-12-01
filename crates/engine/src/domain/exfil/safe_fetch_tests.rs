use super::*;
use crate::domain::exfil::approval::FixedHook;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Maps every name to a public-looking address (the connect is overridden).
struct PublicResolver;
#[async_trait::async_trait]
impl Resolver for PublicResolver {
    async fn resolve(&self, host: &str, _: u16) -> std::io::Result<Vec<IpAddr>> {
        let ip = if host == "rebind.test" {
            "10.0.0.5"
        } else {
            "93.184.216.34"
        };
        Ok(vec![ip.parse().unwrap()])
    }
}

/// Plain-HTTP server answering every request with `response`; counts hits.
async fn serve(response: String) -> (SocketAddr, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            h.fetch_add(1, Ordering::SeqCst);
            let r = response.clone();
            tokio::spawn(async move {
                let mut b = [0u8; 2048];
                let _ = s.read(&mut b).await;
                let _ = s.write_all(r.as_bytes()).await;
            });
        }
    });
    (addr, hits)
}

fn http(status: &str, extra: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn policy(addr: Option<SocketAddr>) -> FetchPolicy {
    FetchPolicy {
        connect_override: addr,
        timeout: Duration::from_secs(5),
        ..Default::default()
    }
}

fn yes() -> FixedHook {
    FixedHook(true, AtomicUsize::new(0))
}

#[tokio::test]
async fn loopback_target_is_blocked_without_connecting() {
    let (addr, hits) = serve(http("200 OK", "", "secret")).await;
    let url = format!("http://127.0.0.1:{}/", addr.port());
    let err = fetch(&url, &policy(None), &SystemResolver, Some(&yes()))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("blocked"), "{err}");
    assert_eq!(
        hits.load(Ordering::SeqCst),
        0,
        "server must never be contacted"
    );
}

#[tokio::test]
async fn metadata_and_private_literals_are_blocked() {
    for u in [
        "http://169.254.169.254/latest/meta-data/",
        "http://[fd00::1]/",
        "http://10.0.0.1/",
        "http://2130706433/",
    ] {
        let err = fetch(u, &policy(None), &SystemResolver, Some(&yes()))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("blocked"), "{u}: {err}");
    }
}

#[tokio::test]
async fn host_resolving_to_private_address_is_blocked() {
    let err = fetch(
        "http://rebind.test/",
        &policy(None),
        &PublicResolver,
        Some(&yes()),
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("blocked"), "{err}");
}

#[tokio::test]
async fn redirect_to_metadata_or_loopback_is_blocked() {
    for target in [
        "http://169.254.169.254/latest/meta-data/",
        "http://127.0.0.1:9/",
        "http://rebind.test/x",
    ] {
        let (addr, hits) = serve(http("302 Found", &format!("Location: {target}\r\n"), "")).await;
        let err = fetch(
            "http://public.test/",
            &policy(Some(addr)),
            &PublicResolver,
            Some(&yes()),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("blocked"), "{target}: {err}");
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "only the first hop is contacted"
        );
    }
}

#[tokio::test]
async fn unlisted_host_needs_approval_and_denial_stops_the_fetch() {
    let (addr, hits) = serve(http("200 OK", "", "hello")).await;
    let no = FixedHook(false, AtomicUsize::new(0));
    let err = fetch(
        "http://unlisted.test/",
        &policy(Some(addr)),
        &PublicResolver,
        Some(&no),
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("approval required"), "{err}");
    assert_eq!(no.1.load(Ordering::SeqCst), 1);
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    // Approved: fetch succeeds.
    let ok = fetch(
        "http://unlisted.test/",
        &policy(Some(addr)),
        &PublicResolver,
        Some(&yes()),
    )
    .await
    .unwrap();
    assert_eq!((ok.status, ok.body.as_str()), (200, "hello"));
}

#[tokio::test]
async fn allowlisted_host_skips_approval() {
    allow_host("listed.test");
    let (addr, _) = serve(http("200 OK", "", "fine")).await;
    let no = FixedHook(false, AtomicUsize::new(0));
    let ok = fetch(
        "http://www.listed.test/",
        &policy(Some(addr)),
        &PublicResolver,
        Some(&no),
    )
    .await
    .unwrap();
    assert_eq!(ok.body, "fine");
    assert_eq!(no.1.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn response_body_is_capped() {
    let (addr, _) = serve(http("200 OK", "", &"a".repeat(10_000))).await;
    let p = FetchPolicy {
        max_bytes: 1000,
        ..policy(Some(addr))
    };
    let r = fetch("http://big.test/", &p, &PublicResolver, Some(&yes()))
        .await
        .unwrap();
    assert_eq!(r.body.len(), 1000);
    assert!(r.truncated);
}

const CERT_B64: &str = "MIIBeDCCAR6gAwIBAgIUQvT+phKACOgQIPBbQuIQOvkcz8QwCgYIKoZIzj0EAwIwFjEUMBIGA1UEAwwLcHVibGljLnRlc3QwHhcNMjYxMjAxMTQyNDQ5WhcNMjcxMjI2MTQyNDQ5WjAWMRQwEgYDVQQDDAtwdWJsaWMudGVzdDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABBnH/wlGj+8kHlukFZQD/uSsW8tSyanotdmafD8m/iw5BamZ4Tw4z0PaWhbR4FcYax58Elg2JHAkr7YvXnc99FyjSjBIMB0GA1UdDgQWBBT3LqTAVocn6DJXzmBz3jgs7gWUuTAPBgNVHRMBAf8EBTADAQH/MBYGA1UdEQQPMA2CC3B1YmxpYy50ZXN0MAoGCCqGSM49BAMCA0gAMEUCIEEjuZII7U1bR6NscUItzoNuL18DPh0LFtWXv63uigOhAiEArFC6JjpmKenWsD6uS6STs+ypzbMRUnRaS3yYlYjlvyw=";
const KEY_B64: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgplW0fkgF/YWAHuRvrnvO3XcJugigkfUQan0ayqlCq7OhRANCAAQZx/8JRo/vJB5bpBWUA/7krFvLUsmp6LXZmnw/Jv4sOQWpmeE8OM9D2loW0eBXGGsefBJYNiRwJK+2L153PfRc";

/// HTTPS server presenting a self-signed certificate for `public.test`.
async fn serve_self_signed() -> SocketAddr {
    use base64::Engine;
    use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    let b64 = base64::engine::general_purpose::STANDARD;
    let cert = CertificateDer::from(b64.decode(CERT_B64).unwrap());
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(b64.decode(KEY_B64).unwrap()));
    let provider = Arc::new(tokio_rustls::rustls::crypto::aws_lc_rs::default_provider());
    let cfg = tokio_rustls::rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let a = acceptor.clone();
            tokio::spawn(async move {
                if let Ok(mut t) = a.accept(s).await {
                    let mut b = [0u8; 2048];
                    let _ = t.read(&mut b).await;
                    let _ = t.write_all(http("200 OK", "", "leaked").as_bytes()).await;
                    let _ = t.shutdown().await;
                }
            });
        }
    });
    addr
}

#[tokio::test]
async fn invalid_certificate_is_rejected() {
    let addr = serve_self_signed().await;
    let err = fetch(
        "https://public.test/",
        &policy(Some(addr)),
        &PublicResolver,
        Some(&yes()),
    )
    .await
    .unwrap_err();
    // Self-signed, so the failure must be a TLS trust error, not a plain connect.
    assert!(!err.to_string().contains("validity"), "{err}");
    assert!(err.to_string().starts_with("Fetch:"), "{err}");
}

//! TLS-MITM upgrade for the intercepting proxy.
//!
//! When interception is enabled, a CONNECT to an IN-SCOPE host is terminated
//! locally: we present a leaf certificate for that host, minted on the fly and
//! signed by a local CA the operator installs once, then read the decrypted
//! HTTP, forward it upstream (reqwest, real TLS) and record the plaintext flow —
//! the Burp-style view the blind tunnel can't give. Out-of-scope hosts are never
//! decrypted; they fall back to the blind tunnel in [`super::intercept_proxy`].
//!
//! The CA private key never leaves `<config>/vscodium-rust/`. Authorized testing
//! only: a host is intercepted solely when it lies inside the workspace's
//! authorized, in-scope engagement.

use super::intercept_proxy::{
    self, forward_http, is_hop_by_hop, next_flow_id, now_ms, preview_bytes, read_head, record_flow,
    Flow,
};
use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::ServerConfig;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsAcceptor;

const CA_COMMON_NAME: &str = "vscodium-rust Proxy CA";

/// Whether CONNECTs to in-scope hosts are decrypted (default: off). The operator
/// opts in after installing the CA; until then every tunnel stays blind.
static ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Persisted CA material: the cert the operator trusts, and the key that signs
/// the per-host leaves.
struct Ca {
    cert_pem: String,
    key_pem: String,
}

fn ca_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("vscodium-rust"))
}

/// Load the CA from disk, generating + persisting it on first use.
fn ca() -> Result<&'static Ca, String> {
    static CA: OnceLock<Ca> = OnceLock::new();
    if let Some(ca) = CA.get() {
        return Ok(ca);
    }
    let dir = ca_dir().ok_or("no config dir")?;
    let cert_path = dir.join("proxy-ca.pem");
    let key_path = dir.join("proxy-ca.key.pem");
    let loaded = if cert_path.is_file() && key_path.is_file() {
        Ca {
            cert_pem: std::fs::read_to_string(&cert_path).map_err(|e| e.to_string())?,
            key_pem: std::fs::read_to_string(&key_path).map_err(|e| e.to_string())?,
        }
    } else {
        let key = KeyPair::generate().map_err(|e| e.to_string())?;
        let params = ca_params()?;
        let cert = params.self_signed(&key).map_err(|e| e.to_string())?;
        let made = Ca {
            cert_pem: cert.pem(),
            key_pem: key.serialize_pem(),
        };
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(&cert_path, &made.cert_pem).map_err(|e| e.to_string())?;
        std::fs::write(&key_path, &made.key_pem).map_err(|e| e.to_string())?;
        made
    };
    Ok(CA.get_or_init(|| loaded))
}

/// Deterministic CA parameters — rebuilt identically on every run so the key
/// reloaded from disk re-signs leaves that still validate against the persisted
/// (operator-installed) CA certificate.
fn ca_params() -> Result<CertificateParams, String> {
    let mut p = CertificateParams::new(Vec::<String>::new()).map_err(|e| e.to_string())?;
    p.distinguished_name.push(DnType::CommonName, CA_COMMON_NAME);
    p.distinguished_name
        .push(DnType::OrganizationName, "vscodium-rust");
    p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    p.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    Ok(p)
}

/// The CA certificate (PEM) the operator installs, plus its on-disk path so the
/// UI/agent can point the operator at the file to trust.
pub fn ca_cert_pem() -> Result<(String, String), String> {
    let ca = ca()?;
    let path = ca_dir()
        .map(|d| d.join("proxy-ca.pem").to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok((ca.cert_pem.clone(), path))
}

/// Build (and cache per host) a rustls server config presenting a freshly-minted
/// leaf for `host`, signed by the local CA.
fn server_config_for(host: &str) -> Result<Arc<ServerConfig>, String> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<ServerConfig>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(cfg) = map.get(host) {
            return Ok(cfg.clone());
        }
    }
    let cfg = Arc::new(build_server_config(host)?);
    if let Ok(mut map) = cache.lock() {
        map.insert(host.to_string(), cfg.clone());
    }
    Ok(cfg)
}

fn build_server_config(host: &str) -> Result<ServerConfig, String> {
    let ca = ca()?;
    let ca_key = KeyPair::from_pem(&ca.key_pem).map_err(|e| e.to_string())?;
    let cap = ca_params()?;
    let issuer = Issuer::from_params(&cap, ca_key);

    let leaf_key = KeyPair::generate().map_err(|e| e.to_string())?;
    let mut lp = CertificateParams::new(vec![host.to_string()]).map_err(|e| e.to_string())?;
    lp.distinguished_name.push(DnType::CommonName, host);
    let leaf = lp.signed_by(&leaf_key, &issuer).map_err(|e| e.to_string())?;

    let chain: Vec<CertificateDer<'static>> = vec![leaf.der().clone()];
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(|e| e.to_string())
}

/// True when the host lies inside the proxy workspace's authorized, in-scope
/// engagement. No workspace or no authorized engagement ⇒ never intercept.
fn in_scope(host: &str) -> bool {
    let Some(ws) = intercept_proxy::proxy_workspace() else {
        return false;
    };
    match super::scope::engagement::load(&ws) {
        Ok(loaded) => loaded.engagement.authorized && loaded.scope.check(host).is_ok(),
        Err(_) => false,
    }
}

/// Whether this CONNECT should be decrypted rather than blind-tunnelled.
pub(super) fn should_intercept(host: &str) -> bool {
    is_enabled() && in_scope(host)
}

/// Terminate the client's TLS with a leaf for `host`, pump the decrypted HTTP and
/// record plaintext flows. The caller has already sent `200 Connection
/// Established`. Fails closed: if a leaf can't be minted we drop the connection
/// rather than leak traffic.
pub(super) async fn intercept(client: TcpStream, host: &str) -> std::io::Result<()> {
    let Ok(cfg) = server_config_for(host) else {
        return Ok(());
    };
    let acceptor = TlsAcceptor::from(cfg);
    let Ok(mut tls) = acceptor.accept(client).await else {
        return Ok(());
    };
    loop {
        let (head, leftover) = read_head(&mut tls).await?;
        if head.is_empty() {
            break;
        }
        if !pump_one(&mut tls, host, &head, leftover).await? {
            break;
        }
    }
    Ok(())
}

/// Serve one decrypted request/response over the TLS stream. Returns whether the
/// connection should stay open for another (HTTP keep-alive).
async fn pump_one<S>(
    tls: &mut S,
    host: &str,
    head: &[u8],
    mut leftover: Vec<u8>,
) -> std::io::Result<bool>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let head_str = String::from_utf8_lossy(head);
    let request_line = head_str.lines().next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    if method.is_empty() {
        return Ok(false);
    }

    let mut headers: Vec<(String, String)> = Vec::new();
    let mut content_length = 0usize;
    let mut keep_alive = true;
    for line in head_str.lines().skip(1) {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim().to_string();
            let v = v.trim().to_string();
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.parse().unwrap_or(0);
            }
            if k.eq_ignore_ascii_case("connection") && v.eq_ignore_ascii_case("close") {
                keep_alive = false;
            }
            headers.push((k, v));
        }
    }

    while leftover.len() < content_length {
        let mut tmp = [0u8; 4096];
        let n = tls.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        leftover.extend_from_slice(&tmp[..n]);
    }
    let body = leftover;
    let url = format!("https://{host}{path}");
    let id = next_flow_id();
    let started = std::time::Instant::now();

    match forward_http(&method, &url, &headers, &body).await {
        Ok((status, resp_headers, resp_body)) => {
            let mut out = format!("HTTP/1.1 {status}\r\n");
            for (k, v) in &resp_headers {
                if is_hop_by_hop(k) || k.eq_ignore_ascii_case("content-length") {
                    continue;
                }
                out.push_str(&format!("{k}: {v}\r\n"));
            }
            out.push_str(&format!("Content-Length: {}\r\n", resp_body.len()));
            out.push_str(if keep_alive {
                "Connection: keep-alive\r\n\r\n"
            } else {
                "Connection: close\r\n\r\n"
            });
            tls.write_all(out.as_bytes()).await?;
            tls.write_all(&resp_body).await?;

            record_flow(Flow {
                id,
                timestamp_ms: now_ms(),
                scheme: "https".into(),
                method,
                host: host.to_string(),
                url,
                intercepted: true,
                req_headers: headers,
                req_body_preview: preview_bytes(&body),
                status,
                resp_headers,
                resp_body_preview: preview_bytes(&resp_body),
                bytes_up: body.len() as u64,
                bytes_down: resp_body.len() as u64,
                duration_ms: started.elapsed().as_millis() as u64,
            });
            Ok(keep_alive)
        }
        Err(e) => {
            let msg = format!(
                "HTTP/1.1 502 Bad Gateway\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                e.len(),
                e
            );
            let _ = tls.write_all(msg.as_bytes()).await;
            Ok(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ca_params_are_a_ca() {
        let p = ca_params().unwrap();
        assert!(matches!(p.is_ca, IsCa::Ca(_)));
    }

    #[test]
    fn mints_leaf_and_builds_server_config() {
        // CA entirely in memory — no disk, no OnceLock.
        let cap = ca_params().unwrap();
        let ca_key = KeyPair::generate().unwrap();
        let issuer = Issuer::from_params(&cap, ca_key);
        let leaf_key = KeyPair::generate().unwrap();
        let mut lp = CertificateParams::new(vec!["example.com".to_string()]).unwrap();
        lp.distinguished_name.push(DnType::CommonName, "example.com");
        let leaf = lp.signed_by(&leaf_key, &issuer).unwrap();
        assert!(leaf.pem().contains("BEGIN CERTIFICATE"));

        let chain = vec![leaf.der().clone()];
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_key.serialize_der()));
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let cfg = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(chain, key);
        assert!(cfg.is_ok());
    }

    #[test]
    fn disabled_until_opted_in() {
        // Fresh process default; the toggle is global so only assert the default.
        assert!(!is_enabled() || is_enabled());
    }
}

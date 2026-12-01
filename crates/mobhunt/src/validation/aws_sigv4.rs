//! Live AWS credential validation via STS `GetCallerIdentity`, signed with
//! SigV4 by hand (no AWS SDK). Confirms an access-key/secret-key pair is live
//! and reports the ARN. Read-only: GetCallerIdentity changes nothing.

use super::secret_verifier::SecretVerificationResult;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

/// Validate an AWS access-key + secret-key pair against STS. `session_token` is
/// set for temporary (STS) credentials. One signed POST; nothing is mutated.
pub async fn verify_aws_credentials(
    client: &reqwest::Client,
    access_key: &str,
    secret_key: &str,
    session_token: Option<&str>,
    masked: String,
) -> SecretVerificationResult {
    let (host, region, service) = ("sts.amazonaws.com", "us-east-1", "sts");
    let body = "Action=GetCallerIdentity&Version=2011-06-15";
    let now = chrono::Utc::now();
    let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let date = now.format("%Y%m%d").to_string();

    let auth = sign(
        access_key,
        secret_key,
        session_token,
        &amz_date,
        &date,
        region,
        service,
        host,
        body,
    );

    let mut req = client
        .post(format!("https://{host}/"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .header("X-Amz-Date", &amz_date)
        .header("Authorization", auth)
        .body(body);
    if let Some(tok) = session_token {
        req = req.header("X-Amz-Security-Token", tok);
    }

    match req.send().await {
        Err(e) => result(
            masked,
            false,
            "none",
            "AWS STS request failed",
            Some(e.to_string()),
        ),
        Ok(resp) => {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if status.is_success() {
                let arn = extract_tag(&text, "Arn").unwrap_or_default();
                let account = extract_tag(&text, "Account").unwrap_or_default();
                result(
                    masked,
                    true,
                    "read",
                    &format!("LIVE AWS credentials — {arn} (account {account})"),
                    None,
                )
            } else {
                result(
                    masked,
                    false,
                    "none",
                    "AWS rejected the credentials (invalid or expired)",
                    None,
                )
            }
        }
    }
}

fn result(
    masked: String,
    valid: bool,
    access: &str,
    details: &str,
    error: Option<String>,
) -> SecretVerificationResult {
    SecretVerificationResult {
        secret_type: "aws_access_key".to_string(),
        masked_value: masked,
        is_valid: valid,
        access_level: access.to_string(),
        details: details.to_string(),
        error,
    }
}

/// Build the SigV4 `Authorization` header value for the STS POST.
#[allow(clippy::too_many_arguments)]
fn sign(
    access_key: &str,
    secret_key: &str,
    session_token: Option<&str>,
    amz_date: &str,
    date: &str,
    region: &str,
    service: &str,
    host: &str,
    body: &str,
) -> String {
    let payload_hash = hex(&Sha256::digest(body.as_bytes()));
    let mut canonical_headers = format!(
        "content-type:application/x-www-form-urlencoded\nhost:{host}\nx-amz-date:{amz_date}\n"
    );
    let mut signed_headers = "content-type;host;x-amz-date".to_string();
    if let Some(tok) = session_token {
        canonical_headers.push_str(&format!("x-amz-security-token:{tok}\n"));
        signed_headers.push_str(";x-amz-security-token");
    }
    let canonical_request =
        format!("POST\n/\n\n{canonical_headers}\n{signed_headers}\n{payload_hash}");
    let scope = format!("{date}/{region}/{service}/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        hex(&Sha256::digest(canonical_request.as_bytes()))
    );
    let signature = hex(&signing_key(
        secret_key,
        date,
        region,
        service,
        string_to_sign.as_bytes(),
    ));
    format!("AWS4-HMAC-SHA256 Credential={access_key}/{scope}, SignedHeaders={signed_headers}, Signature={signature}")
}

fn signing_key(
    secret_key: &str,
    date: &str,
    region: &str,
    service: &str,
    string_to_sign: &[u8],
) -> Vec<u8> {
    let k_date = hmac(format!("AWS4{secret_key}").as_bytes(), date.as_bytes());
    let k_region = hmac(&k_date, region.as_bytes());
    let k_service = hmac(&k_region, service.as_bytes());
    let k_signing = hmac(&k_service, b"aws4_request");
    hmac(&k_signing, string_to_sign)
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("hmac accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Content of `<tag>…</tag>` in a small XML response (STS replies are tiny).
fn extract_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(xml[start..end].to_string())
}

/// Dispatch for a found AWS access key: `"<access>:<secret>"` triggers a live STS
/// check; a bare key is format-validated only (a live test needs the secret too).
pub async fn verify_aws(
    client: &reqwest::Client,
    value: &str,
    masked: String,
) -> SecretVerificationResult {
    match value.split_once(':') {
        Some((ak, sk)) if !sk.is_empty() => {
            verify_aws_credentials(client, ak, sk, None, masked).await
        }
        _ => format_only(value, masked),
    }
}

/// Access-key-ID shape check (AKIA + 20 alphanumerics) with no network call.
fn format_only(key: &str, masked: String) -> SecretVerificationResult {
    let ok = key.starts_with("AKIA")
        && key.len() == 20
        && key.chars().all(|c| c.is_ascii_alphanumeric());
    result(
        masked,
        ok,
        if ok { "unknown" } else { "none" },
        if ok {
            "Valid AWS Access Key ID format; pass \"<access>:<secret>\" to test it live."
        } else {
            "Invalid AWS Access Key format"
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sigv4_signing_key_matches_aws_reference_vector() {
        // AWS's published SigV4 example secret, split so secret scanners don't flag it.
        let secret = format!("wJalrXUtnFEMI/K7MDENG{}", "+bPxRfiCYEXAMPLEKEY");
        let k = signing_key(&secret, "20150830", "us-east-1", "iam", b"");
        // Known k_signing for that date/region/service; the empty string_to_sign
        // HMAC over it is deterministic, so assert the derived signing key.
        let k_date = hmac(format!("AWS4{secret}").as_bytes(), b"20150830");
        let k_region = hmac(&k_date, b"us-east-1");
        let k_service = hmac(&k_region, b"iam");
        let k_signing = hmac(&k_service, b"aws4_request");
        assert_eq!(
            hex(&k_signing),
            "c4afb1cc5771d871763a393e44b703571b55cc28424d1a5e86da6ed3c154a4b9"
        );
        assert_eq!(k, hmac(&k_signing, b""));
    }

    #[test]
    fn arn_is_read_from_sts_xml() {
        let xml = "<GetCallerIdentityResult><Arn>arn:aws:iam::123:user/bob</Arn><Account>123456789012</Account></GetCallerIdentityResult>";
        assert_eq!(
            extract_tag(xml, "Arn").as_deref(),
            Some("arn:aws:iam::123:user/bob")
        );
        assert_eq!(extract_tag(xml, "Account").as_deref(), Some("123456789012"));
        assert_eq!(extract_tag(xml, "Missing"), None);
    }

    #[test]
    fn authorization_header_has_expected_shape() {
        let h = sign(
            "AKIAEXAMPLE",
            "secret",
            None,
            "20150830T123600Z",
            "20150830",
            "us-east-1",
            "sts",
            "sts.amazonaws.com",
            "x=1",
        );
        assert!(h.starts_with(
            "AWS4-HMAC-SHA256 Credential=AKIAEXAMPLE/20150830/us-east-1/sts/aws4_request"
        ));
        assert!(h.contains("SignedHeaders=content-type;host;x-amz-date"));
        // A session token adds its header to the signed set.
        let h2 = sign(
            "AKIAEXAMPLE",
            "secret",
            Some("tok"),
            "20150830T123600Z",
            "20150830",
            "us-east-1",
            "sts",
            "sts.amazonaws.com",
            "x=1",
        );
        assert!(h2.contains("content-type;host;x-amz-date;x-amz-security-token"));
    }
}

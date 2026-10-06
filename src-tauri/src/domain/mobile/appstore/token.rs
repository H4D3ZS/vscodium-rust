//! App Store Connect API JWT (ES256) generation — pure Rust, no Mac, no Go.
//!
//! The App Store Connect API authenticates with a short-lived ES256 JWT signed
//! by an API key: an issuer id, a key id, and the PEM body of the downloaded
//! `AuthKey_<KEYID>.p8` (a PKCS#8 EC P-256 private key). Apple rejects tokens
//! whose lifetime exceeds 20 minutes and requires the fixed audience below.
//!
//! This replaces ios-builder's Go token minting; the behaviour is defined by
//! Apple's public spec, so it is a clean reimplementation.

use anyhow::{Context, Result};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde::Serialize;

/// The audience every App Store Connect token must carry.
const ASC_AUDIENCE: &str = "appstoreconnect-v1";
/// Apple rejects tokens whose lifetime exceeds 20 minutes.
pub const MAX_TOKEN_LIFETIME_SECS: i64 = 20 * 60;

/// App Store Connect API credentials.
///
/// `private_key_pem` is the full contents of `AuthKey_<KEYID>.p8`, including the
/// `-----BEGIN PRIVATE KEY-----` armor.
#[derive(Clone)]
pub struct AscApiKey {
    pub issuer_id: String,
    pub key_id: String,
    pub private_key_pem: String,
}

#[derive(Debug, Serialize)]
struct Claims<'a> {
    iss: &'a str,
    iat: i64,
    exp: i64,
    aud: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope: Option<Vec<String>>,
}

impl AscApiKey {
    pub fn new(
        issuer_id: impl Into<String>,
        key_id: impl Into<String>,
        private_key_pem: impl Into<String>,
    ) -> Self {
        Self {
            issuer_id: issuer_id.into(),
            key_id: key_id.into(),
            private_key_pem: private_key_pem.into(),
        }
    }

    /// Mint a bearer token valid for `lifetime_secs` (clamped to Apple's 20-minute
    /// maximum). `scope`, when set, restricts the token to specific endpoints,
    /// each entry formatted as `"<METHOD> <path>"`, e.g. `"GET /v1/apps"`.
    pub fn bearer_token(&self, lifetime_secs: i64, scope: Option<Vec<String>>) -> Result<String> {
        let now = chrono::Utc::now().timestamp();
        let exp = now + lifetime_secs.clamp(1, MAX_TOKEN_LIFETIME_SECS);
        let claims = Claims {
            iss: &self.issuer_id,
            iat: now,
            exp,
            aud: ASC_AUDIENCE,
            scope,
        };

        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(self.key_id.clone());

        let key = EncodingKey::from_ec_pem(self.private_key_pem.as_bytes())
            .context("App Store Connect key is not a valid PKCS#8 EC private key (.p8)")?;
        encode(&header, &claims, &key).context("failed to sign App Store Connect JWT")
    }

    /// A token with Apple's maximum lifetime and no scope restriction.
    pub fn bearer_token_default(&self) -> Result<String> {
        self.bearer_token(MAX_TOKEN_LIFETIME_SECS, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use serde_json::Value;

    /// A throwaway P-256 key in Apple `.p8` (PKCS#8) shape. NOT a real credential.
    const TEST_P8: &str = "-----BEGIN PRIVATE KEY-----\n\
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQg5zRhXVqSijiWQHAw\n\
NtZz5s6B4f1qESsEUZWagDl+ecChRANCAARoh11/7A3pQ47S6rEwTyuoe8VsOETl\n\
K/UzMPRxwRs9xKoYOf3eW082tdfQCjt8jmtzTiX/JXp+zIh7ujvm+JWI\n\
-----END PRIVATE KEY-----\n";

    fn decode_segment(seg: &str) -> Value {
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(seg)
            .expect("valid base64url segment");
        serde_json::from_slice(&bytes).expect("valid JSON segment")
    }

    #[test]
    fn mints_a_well_formed_es256_token() {
        let key = AscApiKey::new("69a6de70-ISSUER", "ABC123KEYID", TEST_P8);
        let token = key.bearer_token_default().expect("token mints");

        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 3, "a JWT has header.payload.signature");

        let header = decode_segment(parts[0]);
        assert_eq!(header["alg"], "ES256");
        assert_eq!(header["kid"], "ABC123KEYID");
        assert_eq!(header["typ"], "JWT");

        let claims = decode_segment(parts[1]);
        assert_eq!(claims["iss"], "69a6de70-ISSUER");
        assert_eq!(claims["aud"], "appstoreconnect-v1");
        let iat = claims["iat"].as_i64().unwrap();
        let exp = claims["exp"].as_i64().unwrap();
        assert_eq!(exp - iat, MAX_TOKEN_LIFETIME_SECS);
        assert!(claims.get("scope").is_none(), "no scope when none requested");
    }

    #[test]
    fn clamps_lifetime_to_apple_maximum() {
        let key = AscApiKey::new("ISS", "KID", TEST_P8);
        let token = key.bearer_token(60 * 60, None).expect("token mints");
        let claims = decode_segment(token.split('.').nth(1).unwrap());
        let span = claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap();
        assert_eq!(span, MAX_TOKEN_LIFETIME_SECS, "one hour clamps to 20 minutes");
    }

    #[test]
    fn carries_scope_when_requested() {
        let key = AscApiKey::new("ISS", "KID", TEST_P8);
        let token = key
            .bearer_token(600, Some(vec!["GET /v1/apps".to_string()]))
            .expect("token mints");
        let claims = decode_segment(token.split('.').nth(1).unwrap());
        assert_eq!(claims["scope"][0], "GET /v1/apps");
    }

    #[test]
    fn rejects_a_bogus_key() {
        let key = AscApiKey::new("ISS", "KID", "not a pem");
        assert!(key.bearer_token_default().is_err());
    }
}

//! Google service account sign-in (OAuth 2.0 JWT bearer flow) for the
//! analytics job. The key comes from `GOOGLE_SERVICE_ACCOUNT_JSON`: the JSON
//! key file Google Cloud gives you, either as is on one line or base64
//! encoded. The private key never appears in logs or error messages.

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::sign::Signer;
use serde::Deserialize;

const DEFAULT_TOKEN_URI: &str = "https://oauth2.googleapis.com/token";

pub const SCOPE_ANALYTICS: &str = "https://www.googleapis.com/auth/analytics.readonly";
pub const SCOPE_SEARCH_CONSOLE: &str = "https://www.googleapis.com/auth/webmasters.readonly";

#[derive(Deserialize)]
struct KeyFile {
    #[serde(default, rename = "type")]
    kind: String,
    client_email: String,
    private_key: String,
    #[serde(default)]
    token_uri: String,
}

pub struct ServiceAccount {
    pub client_email: String,
    token_uri: String,
    key: PKey<Private>,
}

impl std::fmt::Debug for ServiceAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServiceAccount").field("client_email", &self.client_email).finish_non_exhaustive()
    }
}

impl ServiceAccount {
    /// Parse the env value: raw JSON, or base64 of it. Errors are generic
    /// on purpose so they can be shown on the dashboard.
    pub fn from_env_value(value: &str) -> Result<Self, String> {
        let value = value.trim();
        if value.is_empty() {
            return Err("GOOGLE_SERVICE_ACCOUNT_JSON이 설정되지 않았습니다.".into());
        }
        let json = if value.starts_with('{') {
            value.to_string()
        } else {
            let compact: String = value.chars().filter(|c| !c.is_whitespace()).collect();
            let bytes =
                STANDARD.decode(compact.as_bytes()).map_err(|_| "GOOGLE_SERVICE_ACCOUNT_JSON이 JSON도 base64도 아닙니다.".to_string())?;
            String::from_utf8(bytes).map_err(|_| "GOOGLE_SERVICE_ACCOUNT_JSON을 읽을 수 없습니다.".to_string())?
        };
        let file: KeyFile = serde_json::from_str(&json)
            .map_err(|_| "서비스 계정 JSON 형식이 올바르지 않습니다(client_email, private_key 필요).".to_string())?;
        if !file.kind.is_empty() && file.kind != "service_account" {
            return Err("서비스 계정 키(JSON)가 아닙니다. 서비스 계정에서 만든 키를 넣어 주세요.".into());
        }
        let key = PKey::private_key_from_pem(file.private_key.as_bytes())
            .map_err(|_| "서비스 계정 JSON의 private_key를 읽을 수 없습니다.".to_string())?;
        let token_uri = if file.token_uri.is_empty() { DEFAULT_TOKEN_URI.to_string() } else { file.token_uri };
        Ok(ServiceAccount { client_email: file.client_email, token_uri, key })
    }

    /// Signed RS256 JWT asking for `scopes`, valid for one hour from `now`.
    pub fn assertion(&self, scopes: &[&str], now: i64) -> Result<String, String> {
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
        let claims = serde_json::json!({
            "iss": self.client_email,
            "scope": scopes.join(" "),
            "aud": self.token_uri,
            "iat": now,
            "exp": now + 3600,
        });
        let claims = URL_SAFE_NO_PAD.encode(claims.to_string());
        let input = format!("{header}.{claims}");
        let sign = || -> Result<Vec<u8>, openssl::error::ErrorStack> {
            let mut signer = Signer::new(MessageDigest::sha256(), &self.key)?;
            signer.update(input.as_bytes())?;
            signer.sign_to_vec()
        };
        let signature = sign().map_err(|_| "서비스 계정 키로 서명하지 못했습니다.".to_string())?;
        Ok(format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }

    /// Exchange a signed assertion for an access token.
    pub async fn access_token(&self, http: &reqwest::Client, scopes: &[&str]) -> Result<String, String> {
        let assertion = self.assertion(scopes, chrono::Utc::now().timestamp())?;
        let response = http
            .post(&self.token_uri)
            .form(&[("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", assertion.as_str())])
            .send()
            .await
            .map_err(|e| {
                tracing::warn!("Google token request failed: {}", super::describe_error(e));
                "Google 인증 서버에 연결하지 못했습니다.".to_string()
            })?;
        let status = response.status();
        let body: serde_json::Value = response.json().await.unwrap_or_default();
        if !status.is_success() {
            // error / error_description are short codes like invalid_grant.
            let code = body.get("error").and_then(|v| v.as_str()).unwrap_or("");
            return Err(format!(
                "Google 인증 실패(HTTP {}{}). 키가 삭제됐거나 시계가 맞지 않을 수 있습니다.",
                status.as_u16(),
                if code.is_empty() { String::new() } else { format!(", {code}") }
            ));
        }
        body.get("access_token")
            .and_then(|v| v.as_str())
            .map(String::from)
            .ok_or_else(|| "Google 인증 응답에 access_token이 없습니다.".to_string())
    }
}

/// Short error text from a Google API error body
/// (`{"error": {"code": 403, "status": "PERMISSION_DENIED", "message": ...}}`).
pub fn api_error(http_status: u16, body: &serde_json::Value) -> String {
    let error = body.get("error");
    let status = error.and_then(|e| e.get("status")).and_then(|v| v.as_str()).unwrap_or("");
    let message = error.and_then(|e| e.get("message")).and_then(|v| v.as_str()).unwrap_or("");
    let message: String = message.chars().take(300).collect();
    let mut text = format!("HTTP {http_status}");
    if !status.is_empty() {
        text.push_str(&format!(" {status}"));
    }
    if !message.is_empty() {
        text.push_str(&format!(": {message}"));
    }
    text
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use openssl::rsa::Rsa;
    use openssl::sign::Verifier;

    pub fn test_key_json() -> (String, PKey<Private>) {
        let rsa = Rsa::generate(2048).unwrap();
        let key = PKey::from_rsa(rsa).unwrap();
        let pem = String::from_utf8(key.private_key_to_pem_pkcs8().unwrap()).unwrap();
        let json = serde_json::json!({
            "type": "service_account",
            "project_id": "x",
            "private_key_id": "abc",
            "private_key": pem,
            "client_email": "reader@x.iam.gserviceaccount.com",
            "token_uri": "https://oauth2.googleapis.com/token",
        });
        (serde_json::to_string_pretty(&json).unwrap(), key)
    }

    #[test]
    fn reads_raw_and_base64_keys() {
        let (json, _) = test_key_json();
        let raw = ServiceAccount::from_env_value(&json).unwrap();
        assert_eq!(raw.client_email, "reader@x.iam.gserviceaccount.com");
        // base64 with line breaks, like `base64 key.json` prints it.
        let b64 = STANDARD.encode(json.as_bytes());
        let wrapped: String = b64.as_bytes().chunks(76).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("\n");
        assert_eq!(ServiceAccount::from_env_value(&wrapped).unwrap().client_email, raw.client_email);
        assert!(ServiceAccount::from_env_value("").unwrap_err().contains("설정되지"));
        assert!(ServiceAccount::from_env_value("{\"client_email\": \"a\"}").is_err());
        let bad = ServiceAccount::from_env_value("{\"type\": \"service_account\", \"client_email\": \"a\", \"private_key\": \"nope\"}");
        assert!(bad.unwrap_err().contains("private_key"));
    }

    #[test]
    fn signs_verifiable_assertion() {
        let (json, key) = test_key_json();
        let account = ServiceAccount::from_env_value(&json).unwrap();
        let jwt = account.assertion(&[SCOPE_ANALYTICS, SCOPE_SEARCH_CONSOLE], 1_700_000_000).unwrap();
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        let claims: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(claims["iss"], "reader@x.iam.gserviceaccount.com");
        assert_eq!(claims["aud"], "https://oauth2.googleapis.com/token");
        assert_eq!(claims["exp"], 1_700_003_600);
        assert_eq!(claims["scope"], format!("{SCOPE_ANALYTICS} {SCOPE_SEARCH_CONSOLE}"));
        let mut verifier = Verifier::new(MessageDigest::sha256(), &key).unwrap();
        verifier.update(format!("{}.{}", parts[0], parts[1]).as_bytes()).unwrap();
        assert!(verifier.verify(&URL_SAFE_NO_PAD.decode(parts[2]).unwrap()).unwrap());
    }

    #[test]
    fn formats_api_errors() {
        let body = serde_json::json!({"error": {"code": 403, "status": "PERMISSION_DENIED", "message": "User does not have sufficient permissions"}});
        assert_eq!(api_error(403, &body), "HTTP 403 PERMISSION_DENIED: User does not have sufficient permissions");
        assert_eq!(api_error(500, &serde_json::Value::Null), "HTTP 500");
    }
}

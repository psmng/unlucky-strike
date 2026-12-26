//! Runtime settings read from the environment.
//!
//! Variable names match the old Django `.env.prod` file (SQL_*, SECRET_KEY,
//! DART_API_KEY, ...) so the production env file keeps working unchanged.

use std::collections::BTreeMap;
use std::env;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Config {
    pub database_url: String,
    pub secret_key: String,
    pub site_url: String,
    pub debug: bool,
    pub bind: String,
    pub template_dir: PathBuf,
    pub static_dir: PathBuf,
    pub media_dir: PathBuf,
    /// Serve /static/ and /media/ from this process (local development).
    /// In production Nginx serves both directories directly.
    pub serve_files: bool,
    pub dart_api_key: String,
    pub ecos_api_key: String,
    /// 한국수출입은행 환율 API key (oapi.koreaexim.go.kr), expires after 2 years.
    pub koreaexim_api_key: String,
    /// US Energy Information Administration API key (oil and gas prices).
    pub eia_api_key: String,
    /// US Bureau of Economic Analysis API key (PCE prices).
    pub bea_api_key: String,
    /// 금융감독원 '금융상품 한눈에' open API key.
    pub finlife_api_key: String,
    /// 공공데이터포털(data.go.kr) 일반 인증키: 청약홈 분양정보·경쟁률,
    /// 국토교통부 아파트 매매 실거래가, 행정안전부 법정동코드,
    /// 금융위원회 금융투자협회종합통계정보·일반상품시세정보(금)·지수시세정보,
    /// 관세청 관세환율정보.
    pub data_go_kr_api_key: String,
    /// 한국부동산원 R-ONE Open API key (reb.or.kr, not the data.go.kr one).
    pub reb_api_key: String,
    pub discord_webhook_url: String,
    /// Discord webhook for server alerts (jobs/alerts.rs):
    /// DISCORD_SERVER_WEBHOOK_URL, else DISCORD_WEBHOOK_URL.
    pub server_alert_webhook_url: String,
    /// GA4 property id (digits, not the G-... measurement id).
    pub ga4_property_id: String,
    /// Google service account key file content (JSON, or base64 of it).
    pub google_service_account_json: String,
    /// Search Console property (`sc-domain:...` or URL prefix); empty = pick
    /// the one matching SITE_URL.
    pub search_console_site: String,
    /// IndexNow key, served at /<key>.txt and sent by the IndexNow job.
    /// INDEXNOW_KEY, or derived from SECRET_KEY and SITE_URL when unset.
    pub indexnow_key: String,
    /// Where the host's database dumps (src/backups, written by backup.sh)
    /// are mounted read-only, for the admin server page.
    pub backup_dir: PathBuf,
    /// AdSense ad unit (data-ad-slot) per placement, see [`AD_PLACEMENTS`].
    pub ad_slots: BTreeMap<String, String>,
}

/// The AdSense unit used where no placement-specific unit is configured.
pub const DEFAULT_AD_SLOT: &str = "9805113227";

/// Ad placements in the templates (`ad_place` passed to `ad_unit.html`) and the
/// environment variable that holds each placement's AdSense ad unit id.
pub const AD_PLACEMENTS: &[(&str, &str)] = &[
    ("content", "ADSENSE_SLOT_CONTENT"),
    ("side", "ADSENSE_SLOT_SIDE"),
    ("side_tall", "ADSENSE_SLOT_SIDE_TALL"),
    ("blog", "ADSENSE_SLOT_BLOG"),
    ("home_content", "ADSENSE_SLOT_HOME_CONTENT"),
    ("home_side", "ADSENSE_SLOT_HOME_SIDE"),
    ("mobile_mid", "ADSENSE_SLOT_MOBILE_MID"),
];

/// Ad unit per placement: the placement's variable, else `ADSENSE_SLOT_DEFAULT`,
/// else [`DEFAULT_AD_SLOT`]. Values that are not plain digits are ignored.
pub fn ad_slots_from(get: impl Fn(&str) -> String) -> BTreeMap<String, String> {
    let valid = |v: String| {
        let v = v.trim().to_string();
        (!v.is_empty() && v.chars().all(|c| c.is_ascii_digit())).then_some(v)
    };
    let default = valid(get("ADSENSE_SLOT_DEFAULT")).unwrap_or_else(|| DEFAULT_AD_SLOT.to_string());
    let mut slots: BTreeMap<String, String> =
        AD_PLACEMENTS.iter().map(|(place, var)| (place.to_string(), valid(get(var)).unwrap_or_else(|| default.clone()))).collect();
    slots.insert("default".to_string(), default);
    slots
}

/// The configured IndexNow key if it is valid (8-128 of a-z, A-Z, 0-9, '-'),
/// else 32 hex digits of SHA-256 over the secret key and site URL: stable
/// across restarts and the same in the web and scheduler processes (same env
/// file), without revealing the secret.
pub fn indexnow_key(configured: &str, secret_key: &str, site_url: &str) -> String {
    let valid = (8..=128).contains(&configured.len()) && configured.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if valid {
        return configured.to_string();
    }
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(format!("indexnow\n{secret_key}\n{site_url}").as_bytes());
    digest.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

fn var(name: &str) -> String {
    env::var(name).unwrap_or_default().trim().to_string()
}

fn var_or(name: &str, default: &str) -> String {
    let value = var(name);
    if value.is_empty() { default.to_string() } else { value }
}

impl Config {
    pub fn from_env() -> Self {
        let database_url = {
            let url = var("DATABASE_URL");
            if !url.is_empty() {
                url
            } else {
                let enc = |s: String| percent_encoding::utf8_percent_encode(&s, percent_encoding::NON_ALPHANUMERIC).to_string();
                format!(
                    "postgres://{}:{}@{}:{}/{}",
                    enc(var_or("SQL_USER", "postgres")),
                    enc(var("SQL_PASSWORD")),
                    var_or("SQL_HOST", "localhost"),
                    var_or("SQL_PORT", "5432"),
                    enc(var_or("SQL_DATABASE", "unluckystrike")),
                )
            }
        };
        let debug = matches!(var_or("DEBUG", "0").as_str(), "1" | "true" | "True");
        let secret_key = var_or("SECRET_KEY", "dev");
        let site_url = var_or("SITE_URL", "https://unluckystrike.com").trim_end_matches('/').to_string();
        let indexnow_key = indexnow_key(&var("INDEXNOW_KEY"), &secret_key, &site_url);
        Config {
            database_url,
            secret_key,
            site_url,
            debug,
            bind: var_or("BIND", "0.0.0.0:8000"),
            template_dir: PathBuf::from(var_or("TEMPLATE_DIR", "templates")),
            static_dir: PathBuf::from(var_or("STATIC_DIR", "static")),
            media_dir: PathBuf::from(var_or("MEDIA_DIR", "media")),
            serve_files: matches!(var_or("SERVE_FILES", if debug { "1" } else { "0" }).as_str(), "1" | "true"),
            dart_api_key: var("DART_API_KEY"),
            ecos_api_key: var("ECOS_API_KEY"),
            koreaexim_api_key: var("KOREAEXIM_API_KEY"),
            eia_api_key: var("EIA_API_KEY"),
            bea_api_key: var("BEA_API_KEY"),
            finlife_api_key: var("FINLIFE_API_KEY"),
            data_go_kr_api_key: var("DATA_GO_KR_API_KEY"),
            reb_api_key: var("REB_API_KEY"),
            discord_webhook_url: var("DISCORD_WEBHOOK_URL"),
            server_alert_webhook_url: Some(var("DISCORD_SERVER_WEBHOOK_URL"))
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| var("DISCORD_WEBHOOK_URL")),
            ga4_property_id: var("GA4_PROPERTY_ID"),
            google_service_account_json: var("GOOGLE_SERVICE_ACCOUNT_JSON"),
            search_console_site: var("SEARCH_CONSOLE_SITE"),
            indexnow_key,
            backup_dir: PathBuf::from(var_or("BACKUP_DIR", "/srv/backups")),
            ad_slots: ad_slots_from(var),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexnow_key_is_configured_or_derived() {
        assert_eq!(indexnow_key("abcd-1234", "s", "https://x"), "abcd-1234");
        let derived = indexnow_key("", "s", "https://x");
        assert_eq!(derived.len(), 32);
        assert!(derived.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(derived, indexnow_key("bad key!", "s", "https://x"));
        assert_ne!(derived, indexnow_key("", "other", "https://x"));
    }

    #[test]
    fn ad_slots_fall_back_to_default() {
        let slots = ad_slots_from(|_| String::new());
        assert!(AD_PLACEMENTS.iter().all(|(place, _)| slots[*place] == DEFAULT_AD_SLOT));
        assert_eq!(slots["default"], DEFAULT_AD_SLOT);

        let slots = ad_slots_from(|name| match name {
            "ADSENSE_SLOT_DEFAULT" => "111".into(),
            "ADSENSE_SLOT_SIDE" => " 222 ".into(),
            "ADSENSE_SLOT_CONTENT" => "12ab".into(),
            _ => String::new(),
        });
        assert_eq!(slots["side"], "222");
        assert_eq!(slots["content"], "111", "invalid value ignored");
        assert_eq!(slots["home_side"], "111");
    }
}

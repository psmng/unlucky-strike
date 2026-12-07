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
    pub fred_api_key: String,
    /// 금융감독원 '금융상품 한눈에' open API key.
    pub finlife_api_key: String,
    pub discord_webhook_url: String,
    /// GA4 property id (digits, not the G-... measurement id).
    pub ga4_property_id: String,
    /// Google service account key file content (JSON, or base64 of it).
    pub google_service_account_json: String,
    /// Search Console property (`sc-domain:...` or URL prefix); empty = pick
    /// the one matching SITE_URL.
    pub search_console_site: String,
    pub vmstat_log: PathBuf,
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
        Config {
            database_url,
            secret_key: var_or("SECRET_KEY", "dev"),
            site_url: var_or("SITE_URL", "https://unluckystrike.com").trim_end_matches('/').to_string(),
            debug,
            bind: var_or("BIND", "0.0.0.0:8000"),
            template_dir: PathBuf::from(var_or("TEMPLATE_DIR", "templates")),
            static_dir: PathBuf::from(var_or("STATIC_DIR", "static")),
            media_dir: PathBuf::from(var_or("MEDIA_DIR", "media")),
            serve_files: matches!(var_or("SERVE_FILES", if debug { "1" } else { "0" }).as_str(), "1" | "true"),
            dart_api_key: var("DART_API_KEY"),
            ecos_api_key: var("ECOS_API_KEY"),
            fred_api_key: var("FRED_API_KEY"),
            finlife_api_key: var("FINLIFE_API_KEY"),
            discord_webhook_url: var("DISCORD_WEBHOOK_URL"),
            ga4_property_id: var("GA4_PROPERTY_ID"),
            google_service_account_json: var("GOOGLE_SERVICE_ACCOUNT_JSON"),
            search_console_site: var("SEARCH_CONSOLE_SITE"),
            vmstat_log: PathBuf::from(var_or("VMSTAT_LOG", "/JLOG/vmstat.log")),
            ad_slots: ad_slots_from(var),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

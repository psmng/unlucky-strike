//! Runtime settings read from the environment.
//!
//! Variable names match the old Django `.env.prod` file (SQL_*, SECRET_KEY,
//! DART_API_KEY, ...) so the production env file keeps working unchanged.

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
    pub discord_webhook_url: String,
    pub vmstat_log: PathBuf,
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
            discord_webhook_url: var("DISCORD_WEBHOOK_URL"),
            vmstat_log: PathBuf::from(var_or("VMSTAT_LOG", "/JLOG/vmstat.log")),
        }
    }
}

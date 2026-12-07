//! IndexNow: tells Bing, Naver and the other IndexNow search engines about
//! new and changed sitemap URLs, so they crawl them without waiting for the
//! sitemap. The key is served at /<key>.txt by the web process
//! ([`Config::indexnow_key`]). New URLs are sent once; a URL whose sitemap
//! lastmod changed is sent again at most once a week (exchange rate pages
//! change daily). Sent URLs are kept in `indexnow_submission`.

use chrono::{Duration, Utc};
use sqlx::PgPool;

use crate::config::Config;
use crate::handlers::sitemap;

/// The shared IndexNow endpoint (forwards to every participating engine) and
/// Naver's own endpoint. Only the first one decides success.
const ENDPOINTS: &[&str] = &["https://api.indexnow.org/indexnow", "https://searchadvisor.naver.com/indexnow"];
/// Protocol limit per request.
const BATCH: usize = 10_000;
const RESEND_AFTER_DAYS: i64 = 7;

/// URLs to send: never sent, or lastmod changed and last sent long enough ago.
pub fn pending<'a>(
    entries: &'a [sitemap::Entry],
    sent: &[(String, String, chrono::DateTime<Utc>)],
    now: chrono::DateTime<Utc>,
) -> Vec<(&'a str, &'a str)> {
    let cutoff = now - Duration::days(RESEND_AFTER_DAYS);
    let mut seen = std::collections::HashSet::new();
    entries
        .iter()
        .map(|e| (e.loc.as_str(), e.lastmod.as_deref().unwrap_or("")))
        .filter(|(loc, _)| seen.insert(*loc))
        .filter(|(loc, lastmod)| match sent.iter().find(|(u, _, _)| u == loc) {
            None => true,
            Some((_, sent_lastmod, at)) => sent_lastmod != lastmod && *at < cutoff,
        })
        .collect()
}

pub async fn sync(db: &PgPool, http: &reqwest::Client, config: &Config) -> anyhow::Result<()> {
    let site = &config.site_url;
    let Some(host) = site.strip_prefix("https://").map(|h| h.split('/').next().unwrap_or(h)) else {
        println!("IndexNow skipped: SITE_URL {site} is not https.");
        return Ok(());
    };
    if config.debug || host.starts_with("localhost") || host.starts_with("127.") {
        println!("IndexNow skipped for a development site ({host}).");
        return Ok(());
    }
    let entries = sitemap::collect(db, site).await?;
    let sent: Vec<(String, String, chrono::DateTime<Utc>)> =
        sqlx::query_as("SELECT url, lastmod, submitted_at FROM indexnow_submission").fetch_all(db).await?;
    let now = Utc::now();
    let todo = pending(&entries, &sent, now);
    if todo.is_empty() {
        println!("IndexNow: nothing new to submit ({} sitemap URLs).", entries.len());
        return Ok(());
    }
    let key = &config.indexnow_key;
    let key_location = format!("{site}/{key}.txt");
    let mut submitted = 0;
    for batch in todo.chunks(BATCH) {
        let body = serde_json::json!({
            "host": host,
            "key": key,
            "keyLocation": key_location,
            "urlList": batch.iter().map(|(loc, _)| *loc).collect::<Vec<_>>(),
        });
        for (i, endpoint) in ENDPOINTS.iter().enumerate() {
            let result = http.post(*endpoint).json(&body).send().await;
            let status = match result {
                Ok(response) => response.status(),
                Err(e) if i == 0 => anyhow::bail!("IndexNow request failed: {}", super::describe_error(e)),
                Err(e) => {
                    eprintln!("IndexNow {endpoint} failed: {}", super::describe_error(e));
                    continue;
                }
            };
            println!("IndexNow {endpoint}: HTTP {} for {} URL(s).", status.as_u16(), batch.len());
            if i > 0 || status.is_success() {
                continue;
            }
            // 429 and server errors are worth the scheduler's hourly retry;
            // 400/403/422 (bad key or URLs) would only fail again.
            if status.as_u16() == 429 || status.is_server_error() {
                anyhow::bail!("IndexNow returned HTTP {}", status.as_u16());
            }
            eprintln!("IndexNow rejected the submission (HTTP {}); check that {key_location} is reachable.", status.as_u16());
            return Ok(());
        }
        let urls: Vec<&str> = batch.iter().map(|(loc, _)| *loc).collect();
        let lastmods: Vec<&str> = batch.iter().map(|(_, lastmod)| *lastmod).collect();
        sqlx::query(
            "INSERT INTO indexnow_submission (url, lastmod, submitted_at)
             SELECT u, l, $3 FROM unnest($1::text[], $2::text[]) AS t(u, l)
             ON CONFLICT (url) DO UPDATE SET lastmod = EXCLUDED.lastmod, submitted_at = EXCLUDED.submitted_at",
        )
        .bind(&urls)
        .bind(&lastmods)
        .bind(now)
        .execute(db)
        .await?;
        submitted += batch.len();
    }
    println!("IndexNow: submitted {submitted} URL(s).");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(loc: &str, lastmod: Option<&str>) -> sitemap::Entry {
        sitemap::Entry::new("pages", loc.to_string(), lastmod.map(str::to_string))
    }

    #[test]
    fn sends_new_and_week_old_changed_urls() {
        let now = Utc::now();
        let entries = vec![
            entry("https://x/new", None),
            entry("https://x/same", Some("2026-12-01")),
            entry("https://x/changed-recent", Some("2026-12-07")),
            entry("https://x/changed-old", Some("2026-12-07")),
            entry("https://x/new", None),
        ];
        let sent = vec![
            ("https://x/same".to_string(), "2026-12-01".to_string(), now - Duration::days(30)),
            ("https://x/changed-recent".to_string(), "2026-12-06".to_string(), now - Duration::days(1)),
            ("https://x/changed-old".to_string(), "2026-11-20".to_string(), now - Duration::days(8)),
        ];
        assert_eq!(pending(&entries, &sent, now), vec![("https://x/new", ""), ("https://x/changed-old", "2026-12-07")]);
    }
}

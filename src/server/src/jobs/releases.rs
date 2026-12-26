//! Releases of our own programs, copied from the public GitHub releases API
//! into `projects_softwarerelease` so their pages follow a new release
//! without a change to the site.
//!
//! No key is needed: GitHub allows 60 unauthenticated requests an hour per
//! IP address, and a run makes one. The packages of a release are attached by
//! a workflow some minutes after it is published, so a release without files
//! is stored as it is and completed by the next run.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use sqlx::types::Json;

use super::{RETRY, request_text};

const API: &str = "https://api.github.com";
const SOURCE: &str = "GitHub";
/// Most releases GitHub returns at once. Newest first.
const PAGE: usize = 100;

/// `project` in the table, and its repository.
pub const INCOMING: (&str, &str) = ("incoming", "week-end-manufacture/incoming");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    pub size: i64,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub published_at: DateTime<Utc>,
    pub notes: String,
    pub assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    published_at: Option<DateTime<Utc>>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    body: Option<String>,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    size: i64,
    #[serde(default)]
    state: String,
    browser_download_url: String,
}

/// Published releases in an answer, and whether it lists every release.
/// Drafts, pre-releases, files still uploading and links that do not lead to
/// the repository are left out. An answer without any release is an error, so
/// a broken one never empties the page.
pub fn parse(body: &str, repo: &str) -> Result<(Vec<Release>, bool), String> {
    let rows: Vec<ApiRelease> = serde_json::from_str(body).map_err(|e| format!("{SOURCE} returned an unexpected answer ({e})."))?;
    let complete = rows.len() < PAGE;
    let prefix = format!("https://github.com/{repo}/releases/download/");
    let releases: Vec<Release> = rows
        .into_iter()
        .filter(|r| !r.draft && !r.prerelease)
        .filter_map(|r| {
            let assets = r.assets.into_iter().filter(|a| a.state == "uploaded" && a.browser_download_url.starts_with(&prefix));
            Some(Release {
                tag: r.tag_name,
                published_at: r.published_at?,
                notes: r.body.unwrap_or_default(),
                assets: assets.map(|a| Asset { name: a.name, size: a.size, url: a.browser_download_url }).collect(),
            })
        })
        .collect();
    if releases.is_empty() {
        return Err(format!("{SOURCE} lists no release of {repo}."));
    }
    Ok((releases, complete))
}

/// Store `releases`; with `complete`, also forget those deleted on GitHub.
async fn save(db: &PgPool, project: &str, releases: &[Release], complete: bool) -> anyhow::Result<()> {
    let mut tx = db.begin().await?;
    if complete {
        let tags: Vec<&str> = releases.iter().map(|r| r.tag.as_str()).collect();
        sqlx::query("DELETE FROM projects_softwarerelease WHERE project = $1 AND tag <> ALL($2)")
            .bind(project)
            .bind(tags)
            .execute(&mut *tx)
            .await?;
    }
    for r in releases {
        sqlx::query(
            "INSERT INTO projects_softwarerelease (project, tag, published_at, notes, assets) VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (project, tag) DO UPDATE SET published_at = EXCLUDED.published_at, notes = EXCLUDED.notes,
               assets = EXCLUDED.assets, fetched_at = now()",
        )
        .bind(project)
        .bind(&r.tag)
        .bind(r.published_at)
        .bind(&r.notes)
        .bind(Json(&r.assets))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// sync_releases.
pub async fn sync(db: &PgPool, http: &reqwest::Client) -> anyhow::Result<()> {
    sync_from(API, db, http).await
}

/// [`sync`] against another server (tests).
pub async fn sync_from(api: &str, db: &PgPool, http: &reqwest::Client) -> anyhow::Result<()> {
    let (project, repo) = INCOMING;
    let url = format!("{api}/repos/{repo}/releases");
    let body = request_text(
        || {
            http.get(&url)
                .query(&[("per_page", PAGE)])
                .header(reqwest::header::ACCEPT, "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
        },
        SOURCE,
        RETRY,
    )
    .await
    .map_err(anyhow::Error::msg)?;
    let (releases, complete) = parse(&body, repo).map_err(anyhow::Error::msg)?;
    save(db, project, &releases, complete).await?;
    println!("Releases: {project} has {} release(s), newest {}.", releases.len(), releases[0].tag);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_published_releases() {
        let body = r#"[
            {"tag_name":"1.3.0","published_at":null,"draft":true,"prerelease":false,"body":"","assets":[]},
            {"tag_name":"1.3.0-rc1","published_at":"2026-12-27T00:00:00Z","draft":false,"prerelease":true,"body":"","assets":[]},
            {"tag_name":"1.2.1","published_at":"2026-12-26T00:21:17Z","draft":false,"prerelease":false,"body":"notes","assets":[
                {"name":"a.deb","size":10,"state":"uploaded","browser_download_url":"https://github.com/o/r/releases/download/1.2.1/a.deb"},
                {"name":"b.deb","size":0,"state":"starter","browser_download_url":"https://github.com/o/r/releases/download/1.2.1/b.deb"},
                {"name":"c.deb","size":10,"state":"uploaded","browser_download_url":"https://example.com/c.deb"}]},
            {"tag_name":"1.0.9","published_at":"2026-12-08T13:41:09Z","body":null}]"#;
        let (releases, complete) = parse(body, "o/r").unwrap();
        assert!(complete);
        assert_eq!(releases.iter().map(|r| r.tag.as_str()).collect::<Vec<_>>(), ["1.2.1", "1.0.9"]);
        assert_eq!(releases[0].assets.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["a.deb"]);
        assert_eq!((releases[0].notes.as_str(), releases[1].notes.as_str()), ("notes", ""));
    }

    #[test]
    fn broken_answers_are_errors() {
        assert!(parse("[]", "o/r").unwrap_err().contains("no release"));
        assert!(parse(r#"{"message":"Not Found"}"#, "o/r").unwrap_err().contains("unexpected answer"));
        assert!(parse("<html>", "o/r").is_err());
    }
}

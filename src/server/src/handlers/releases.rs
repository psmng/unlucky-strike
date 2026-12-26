//! incoming (/projects/incoming/), our own command line program. The text is
//! the project's English README, kept in the template by Jo's choice
//! (2026-12-26); the version, changes and downloads come from
//! `projects_softwarerelease`, which `jobs::releases` fills once a day, so a
//! new release needs no change here.

use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use regex::Regex;
use serde_json::{Value, json};
use sqlx::types::Json;

use crate::app::{HandlerResult, Req, Shared, render};
use crate::jobs::releases::{Asset, INCOMING};
use crate::util::{KST, truncate_chars};

/// Releases listed under 변경 내역.
const SHOWN: usize = 5;
/// Lines shown of one release; the rest is on GitHub.
const MAX_NOTES: usize = 12;
const NOTE_CHARS: usize = 200;

/// Package files by ending, with the distributions they are for.
const PACKAGES: &[(&str, &str, &str)] = &[
    (".deb", "Debian, Ubuntu", "deb"),
    (".rpm", "Fedora, Rocky Linux, openSUSE", "rpm"),
    (".pkg.tar.zst", "Arch Linux", "pkg"),
    (".apk", "Alpine", "apk"),
    (".tar.gz", "그 밖의 리눅스", "tar.gz"),
];
const CHECKSUMS: &str = "SHA256SUMS";

/// A line GitHub writes for a merged pull request:
/// `* Title by @someone in https://github.com/o/r/pull/12`.
static PULL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[*-]\s+(.+) by @(\S+) in https://github\.com/\S+/pull/\d+$").unwrap());
static BULLET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[*+-]|\d+\.)\s+(.+)$").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\([^)]*\)").unwrap());

/// Release notes as plain lines, and whether some were left out. Notes made
/// by GitHub give the pull request titles (without dependency updates by
/// bots); notes written by hand give their list items, or else their text.
pub fn note_lines(notes: &str) -> (Vec<String>, bool) {
    let lines: Vec<&str> = notes.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let pulls: Vec<regex::Captures> = lines.iter().filter_map(|l| PULL.captures(l)).collect();
    let mut found: Vec<&str> = if !pulls.is_empty() {
        pulls.iter().filter(|c| !c[2].ends_with("[bot]")).map(|c| c.get(1).unwrap().as_str()).collect()
    } else {
        lines.iter().filter_map(|l| BULLET.captures(l)).map(|c| c.get(1).unwrap().as_str()).collect()
    };
    if found.is_empty() && pulls.is_empty() {
        found = lines.into_iter().filter(|l| !l.starts_with(['#', '`', '|', '<']) && !l.starts_with("**Full Changelog**")).collect();
    }
    let more = found.len() > MAX_NOTES;
    let clean = |l: &str| truncate_chars(&LINK.replace_all(l, "$1").replace("**", "").replace('`', ""), NOTE_CHARS);
    (found.into_iter().take(MAX_NOTES).map(clean).collect(), more)
}

fn file(a: &Asset) -> Value {
    let size = if a.size >= 1024 * 1024 {
        format!("{:.1} MB", a.size as f64 / 1_048_576.0)
    } else {
        format!("{} KB", (a.size as f64 / 1024.0).ceil())
    };
    json!({"name": a.name, "url": a.url, "size": size})
}

/// The files of a release as a table of packages by CPU, the checksums, and
/// anything of a kind this page does not know yet.
pub fn downloads(assets: &[Asset]) -> Value {
    let has = |a: &Asset, names: [&str; 2]| names.iter().any(|n| a.name.contains(n));
    let mut used: Vec<&str> = vec![CHECKSUMS];
    let mut rows = Vec::new();
    for (ending, distributions, kind) in PACKAGES {
        let files: Vec<&Asset> = assets.iter().filter(|a| a.name.ends_with(ending)).collect();
        let x86 = files.iter().find(|a| has(a, ["amd64", "x86_64"]));
        let arm = files.iter().find(|a| has(a, ["arm64", "aarch64"]));
        if x86.is_some() || arm.is_some() {
            used.extend([x86, arm].into_iter().flatten().map(|a| a.name.as_str()));
            rows.push(json!({"distributions": distributions, "kind": kind, "x86": x86.map(|a| file(a)), "arm": arm.map(|a| file(a))}));
        }
    }
    let others: Vec<Value> = assets.iter().filter(|a| !used.contains(&a.name.as_str())).map(file).collect();
    json!({"rows": rows, "others": others, "checksums": assets.iter().find(|a| a.name == CHECKSUMS).map(|a| a.url.as_str())})
}

type Row = (String, DateTime<Utc>, String, Json<Vec<Asset>>, DateTime<Utc>);

pub async fn incoming(app: &Shared, req: Req) -> HandlerResult {
    let (project, repo) = INCOMING;
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT tag, published_at, notes, assets, fetched_at FROM projects_softwarerelease
         WHERE project = $1 ORDER BY published_at DESC LIMIT 30",
    )
    .bind(project)
    .fetch_all(&app.db)
    .await?;
    let repo_url = format!("https://github.com/{repo}");
    let release = |r: &Row| {
        let (notes, more) = note_lines(&r.2);
        json!({
            "tag": r.0,
            "date": r.1.with_timezone(&*KST).format("%Y-%m-%d").to_string(),
            "url": format!("{repo_url}/releases/tag/{}", crate::routes::encode_path(&r.0)),
            "notes": notes,
            "more": more,
        })
    };
    // Right after a release its files are still being built: offer the
    // newest version that has them.
    let packaged = rows.iter().find(|r| !r.3.is_empty());
    let ctx = json!({
        "repo_url": repo_url,
        "latest": rows.first().map(release),
        "releases": rows.iter().take(SHOWN).map(release).collect::<Vec<_>>(),
        "packages": packaged.map(|r| json!({"tag": r.0, "files": downloads(&r.3)})),
        "checked_at": rows.iter().map(|r| r.4).max().map(|t| t.with_timezone(&*KST).format("%Y-%m-%d %H:%M").to_string()),
    });
    render(app, &req, "incoming.html", ctx).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_made_by_github() {
        let notes = "## What's Changed\r\n* 성능: 이미지 병렬 변환(약 7배) by @psmng in https://github.com/o/r/pull/92\r\n\
            * chore(deps): bump actions/checkout by @dependabot[bot] in https://github.com/o/r/pull/95\r\n\r\n\
            ## New Contributors\r\n* @dependabot[bot] made their first contribution in https://github.com/o/r/pull/94\r\n\r\n\
            **Full Changelog**: https://github.com/o/r/compare/1.0.10...1.1.0";
        assert_eq!(note_lines(notes), (vec!["성능: 이미지 병렬 변환(약 7배)".to_string()], false));
        assert_eq!(note_lines("**Full Changelog**: https://github.com/o/r/compare/1.0.8...1.0.9"), (vec![], false));
        assert_eq!(note_lines(""), (vec![], false));
    }

    #[test]
    fn notes_written_by_hand() {
        let (lines, more) = note_lines("# Big\n\nIntro.\n\n- **Faster** `zip`, see [docs](https://x.y/z)\n  - nested");
        assert_eq!((lines, more), (vec!["Faster zip, see docs".to_string(), "nested".to_string()], false));
        assert_eq!(note_lines("# Fix\nOne line of text.").0, ["One line of text."]);
        let long = "- item\n".repeat(MAX_NOTES + 1);
        assert_eq!((note_lines(&long).0.len(), note_lines(&long).1), (MAX_NOTES, true));
    }

    #[test]
    fn sorts_files_into_a_table() {
        let assets: Vec<Asset> = [
            "incoming_2.0.0-1_amd64.deb",
            "incoming_2.0.0-1_arm64.deb",
            "incoming-2.0.0-1.x86_64.rpm",
            "incoming-2.0.0-linux-arm64.tar.gz",
            "incoming-2.0.0.dmg",
            "SHA256SUMS",
        ]
        .map(|name| Asset { name: name.into(), size: 133_838, url: format!("https://github.com/{name}") })
        .into();
        let d = downloads(&assets);
        assert_eq!(d["rows"].as_array().unwrap().len(), 3);
        assert_eq!(
            d["rows"][0]["arm"],
            json!({"name": "incoming_2.0.0-1_arm64.deb", "url": "https://github.com/incoming_2.0.0-1_arm64.deb", "size": "131 KB"})
        );
        assert_eq!((&d["rows"][1]["kind"], &d["rows"][1]["arm"]), (&json!("rpm"), &Value::Null));
        assert_eq!(d["others"][0]["name"], "incoming-2.0.0.dmg", "a new kind of file still shows");
        assert_eq!(d["checksums"], "https://github.com/SHA256SUMS");
    }
}

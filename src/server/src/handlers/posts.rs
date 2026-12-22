//! /admin/posts/ extras: trash (restore, delete for good) and edit history
//! (view, compare, go back). The list and the edit form are the generic ones
//! in `admin.rs`; they call [`snapshot`] and [`keep_if_changed`] on save.
//!
//! Blog posts bring most of the search traffic, so a wrong delete or save
//! must be undoable without a database backup.

use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use regex::Regex;
use serde_json::{Value as Json, json};
use sqlx::PgConnection;

use crate::app::{AppError, HandlerResult, Req, Shared, redirect, render};
use crate::util::kst;

pub const PUBLISHED: i32 = 1;
/// `blog_post.status` of a post in the trash (0 draft, 1 published).
pub const TRASHED: i32 = 2;
/// Versions kept per post.
const KEEP_VERSIONS: i64 = 50;
/// Above this many line pairs the comparison is left out (Raspberry Pi).
const MAX_DIFF_CELLS: usize = 4_000_000;

pub fn status_label(status: i32) -> &'static str {
    match status {
        PUBLISHED => "공개",
        TRASHED => "휴지통",
        _ => "임시저장",
    }
}

fn pk(req: &Req, key: &str) -> Result<i64, AppError> {
    req.route.param(key).parse().map_err(|_| AppError::NotFound)
}

fn resource() -> Json {
    json!({"slug": "posts", "title": "블로그 글", "group": "블로그"})
}

/// Store the post as it is now, before a change in the same transaction.
/// Locks the row. None when the post is gone or in the trash.
pub async fn snapshot(tx: &mut PgConnection, post_id: i64) -> Result<Option<i64>, sqlx::Error> {
    let locked: Option<(i64,)> = sqlx::query_as("SELECT id::int8 FROM blog_post WHERE id = $1 AND status <> $2 FOR UPDATE")
        .bind(post_id)
        .bind(TRASHED)
        .fetch_optional(&mut *tx)
        .await?;
    if locked.is_none() {
        return Ok(None);
    }
    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO blog_post_revision (post_id, version_at, title, slug, author_id, status, body, upload_file, categories)
         SELECT p.id, p.last_modified, p.title, p.slug, p.author_id, p.status, coalesce(p.body, ''), coalesce(p.upload_file, ''),
                ARRAY(SELECT category_id::int8 FROM blog_post_categories WHERE post_id = p.id ORDER BY 1)
         FROM blog_post p WHERE p.id = $1 RETURNING id",
    )
    .bind(post_id)
    .fetch_one(&mut *tx)
    .await?;
    Ok(Some(id))
}

/// After the change: true when the post differs from its snapshot. False
/// means nothing changed and the caller should roll back, so saving without
/// edits adds no version and does not move the sitemap's lastmod.
pub async fn keep_if_changed(tx: &mut PgConnection, post_id: i64, revision: i64) -> Result<bool, sqlx::Error> {
    // Forms send line breaks as CRLF.
    let (same,): (bool,) = sqlx::query_as(
        r"SELECT (p.title, p.slug, p.author_id, p.status, coalesce(p.upload_file, ''), replace(coalesce(p.body, ''), E'\r\n', E'\n'),
                  ARRAY(SELECT category_id::int8 FROM blog_post_categories WHERE post_id = p.id ORDER BY 1))
               = (r.title, r.slug, r.author_id, r.status, r.upload_file, replace(r.body, E'\r\n', E'\n'), r.categories)
          FROM blog_post p JOIN blog_post_revision r ON r.id = $2 WHERE p.id = $1",
    )
    .bind(post_id)
    .bind(revision)
    .fetch_one(&mut *tx)
    .await?;
    if same {
        return Ok(false);
    }
    sqlx::query(
        "DELETE FROM blog_post_revision WHERE post_id = $1
         AND id NOT IN (SELECT id FROM blog_post_revision WHERE post_id = $1 ORDER BY id DESC LIMIT $2)",
    )
    .bind(post_id)
    .bind(KEEP_VERSIONS)
    .execute(&mut *tx)
    .await?;
    Ok(true)
}

/// The delete button: the post leaves the site but can be restored.
pub async fn move_to_trash(app: &Shared, post_id: i64) -> Result<(), AppError> {
    let done =
        sqlx::query("UPDATE blog_post SET status_before_trash = status, trashed_at = now(), status = $2 WHERE id = $1 AND status <> $2")
            .bind(post_id)
            .bind(TRASHED)
            .execute(&app.db)
            .await?;
    if done.rows_affected() == 0 { Err(AppError::NotFound) } else { Ok(()) }
}

pub async fn is_trashed(app: &Shared, post_id: i64) -> Result<bool, AppError> {
    let row: Option<(i32,)> =
        sqlx::query_as("SELECT status::int4 FROM blog_post WHERE id = $1").bind(post_id).fetch_optional(&app.db).await?;
    Ok(row.is_some_and(|r| r.0 == TRASHED))
}

pub async fn trash_count(app: &Shared) -> Result<i64, AppError> {
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM blog_post WHERE status = $1").bind(TRASHED).fetch_one(&app.db).await?;
    Ok(n)
}

/// /admin/posts/trash/
pub async fn trash(app: &Shared, req: Req) -> HandlerResult {
    let rows: Vec<(i64, String, i32, Option<DateTime<Utc>>, i64)> = sqlx::query_as(
        "SELECT p.id::int8, p.title, coalesce(p.status_before_trash, 0)::int4, p.trashed_at,
                (SELECT count(*) FROM blog_comment c WHERE c.post_id = p.id)
         FROM blog_post p WHERE p.status = $1 ORDER BY p.trashed_at DESC NULLS LAST, p.id DESC",
    )
    .bind(TRASHED)
    .fetch_all(&app.db)
    .await?;
    let rows: Vec<Json> = rows
        .into_iter()
        .map(|(id, title, before, at, comments)| {
            json!({"id": id, "title": title, "public": before == PUBLISHED, "before": status_label(before),
                   "at": at.as_ref().map(kst), "comments": comments})
        })
        .collect();
    let flash = if req.get("purged").is_some() { "완전히 삭제했습니다." } else { "" };
    render(app, &req, "admin/post_trash.html", json!({"resource": resource(), "rows": rows, "flash": flash})).await
}

/// POST /admin/posts/<pk>/restore/: back to the state before the trash.
pub async fn restore(app: &Shared, mut req: Req) -> HandlerResult {
    let id = pk(&req, "pk")?;
    if !req.is_post() {
        return Ok(redirect("/admin/posts/trash/", false));
    }
    req.form().await?;
    let done = sqlx::query(
        "UPDATE blog_post SET status = coalesce(status_before_trash, 0), trashed_at = NULL, status_before_trash = NULL
         WHERE id = $1 AND status = $2",
    )
    .bind(id)
    .bind(TRASHED)
    .execute(&app.db)
    .await?;
    if done.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(redirect("/admin/posts/?restored=1", false))
}

/// /admin/posts/<pk>/purge/: confirm, then delete for good. Trash only.
pub async fn purge(app: &Shared, mut req: Req) -> HandlerResult {
    let id = pk(&req, "pk")?;
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT p.title, (SELECT count(*) FROM blog_comment c WHERE c.post_id = p.id) FROM blog_post p WHERE p.id = $1 AND p.status = $2",
    )
    .bind(id)
    .bind(TRASHED)
    .fetch_optional(&app.db)
    .await?;
    let (title, comments) = row.ok_or(AppError::NotFound)?;
    if req.is_post() {
        req.form().await?;
        let mut tx = app.db.begin().await?;
        // Checked again under a lock: it may have been restored meanwhile.
        let locked: Option<(i64,)> = sqlx::query_as("SELECT id::int8 FROM blog_post WHERE id = $1 AND status = $2 FOR UPDATE")
            .bind(id)
            .bind(TRASHED)
            .fetch_optional(&mut *tx)
            .await?;
        if locked.is_none() {
            return Err(AppError::NotFound);
        }
        for stmt in [
            "DELETE FROM blog_comment WHERE post_id = $1",
            "DELETE FROM blog_post_categories WHERE post_id = $1",
            "DELETE FROM blog_post WHERE id = $1",
        ] {
            sqlx::query(stmt).bind(id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        return Ok(redirect("/admin/posts/trash/?purged=1", false));
    }
    render(app, &req, "admin/post_purge.html", json!({"resource": resource(), "pk": id, "title": title, "comments": comments})).await
}

async fn current(app: &Shared, id: i64) -> Result<(String, i32, DateTime<Utc>, String), AppError> {
    sqlx::query_as("SELECT title, status::int4, last_modified, coalesce(body, '') FROM blog_post WHERE id = $1 AND status <> $2")
        .bind(id)
        .bind(TRASHED)
        .fetch_optional(&app.db)
        .await?
        .ok_or(AppError::NotFound)
}

/// /admin/posts/<pk>/history/
pub async fn history(app: &Shared, req: Req) -> HandlerResult {
    let id = pk(&req, "pk")?;
    let (title, status, modified, body) = current(app, id).await?;
    let rows: Vec<(i64, DateTime<Utc>, String, i32, i64)> = sqlx::query_as(
        "SELECT id, version_at, title, status::int4, char_length(body)::int8 FROM blog_post_revision WHERE post_id = $1 ORDER BY id DESC",
    )
    .bind(id)
    .fetch_all(&app.db)
    .await?;
    let versions: Vec<Json> = rows
        .into_iter()
        .map(|(rev, at, title, status, chars)| {
            json!({"id": rev, "at": kst(&at), "title": title, "public": status == PUBLISHED, "status": status_label(status),
                   "chars": crate::handlers::analytics::group(chars)})
        })
        .collect();
    render(
        app,
        &req,
        "admin/post_history.html",
        json!({
            "resource": resource(), "pk": id, "title": title, "public": status == PUBLISHED, "status": status_label(status),
            "modified": kst(&modified), "chars": crate::handlers::analytics::group(body.chars().count() as i64),
            "versions": versions, "keep": KEEP_VERSIONS,
        }),
    )
    .await
}

/// /admin/posts/<pk>/history/<rev>/: one version next to the current one.
pub async fn version(app: &Shared, req: Req) -> HandlerResult {
    let (id, rev) = (pk(&req, "pk")?, pk(&req, "rev")?);
    let (now_title, _, _, now_body) = current(app, id).await?;
    let (at, title, status, body): (DateTime<Utc>, String, i32, String) =
        sqlx::query_as("SELECT version_at, title, status::int4, body FROM blog_post_revision WHERE id = $1 AND post_id = $2")
            .bind(rev)
            .bind(id)
            .fetch_optional(&app.db)
            .await?
            .ok_or(AppError::NotFound)?;
    let lines = diff(&text_lines(&body), &text_lines(&now_body));
    let changed = lines.as_ref().map(|l| l.iter().any(|(k, _)| *k != Change::Same));
    let lines = lines.map(|l| hunks(&l, 2));
    render(
        app,
        &req,
        "admin/post_version.html",
        json!({
            "resource": resource(), "pk": id, "rev": rev, "at": kst(&at), "title": title, "now_title": now_title,
            "status": status_label(status), "body": body, "diff": lines, "text_changed": changed,
            "body_changed": body.replace("\r\n", "\n") != now_body.replace("\r\n", "\n"),
            "conflict": req.get("conflict").is_some(),
        }),
    )
    .await
}

/// POST /admin/posts/<pk>/history/<rev>/revert/: put that version's content
/// back. The current content becomes a version itself; whether the post is
/// public does not change.
pub async fn revert(app: &Shared, mut req: Req) -> HandlerResult {
    let (id, rev) = (pk(&req, "pk")?, pk(&req, "rev")?);
    let page = format!("/admin/posts/{id}/history/{rev}/");
    if !req.is_post() {
        return Ok(redirect(&page, false));
    }
    req.form().await?;
    let mut tx = app.db.begin().await?;
    let before = snapshot(&mut tx, id).await?.ok_or(AppError::NotFound)?;
    let updated = sqlx::query(
        "UPDATE blog_post p SET title = r.title, slug = r.slug, body = r.body, upload_file = nullif(r.upload_file, ''),
                author_id = coalesce((SELECT u.id FROM auth_user u WHERE u.id = r.author_id), p.author_id), last_modified = now()
         FROM blog_post_revision r WHERE p.id = $1 AND r.id = $2 AND r.post_id = p.id",
    )
    .bind(id)
    .bind(rev)
    .execute(&mut *tx)
    .await;
    match updated {
        Ok(done) if done.rows_affected() == 0 => return Err(AppError::NotFound),
        Ok(_) => {}
        // Another post took the title or slug since.
        Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23505") => {
            tx.rollback().await?;
            return Ok(redirect(&format!("{page}?conflict=1"), false));
        }
        Err(e) => return Err(e.into()),
    }
    sqlx::query("DELETE FROM blog_post_categories WHERE post_id = $1").bind(id).execute(&mut *tx).await?;
    sqlx::query(
        "INSERT INTO blog_post_categories (post_id, category_id)
         SELECT $1, c.id FROM blog_category c JOIN blog_post_revision r ON r.id = $2 AND c.id = ANY(r.categories)",
    )
    .bind(id)
    .bind(rev)
    .execute(&mut *tx)
    .await?;
    if keep_if_changed(&mut tx, id, before).await? {
        tx.commit().await?;
    } else {
        tx.rollback().await?;
    }
    Ok(redirect(&format!("/admin/posts/{id}/change/?reverted=1"), false))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    Same,
    /// Only in the old version.
    Old,
    /// Only in the current one.
    New,
}

/// The text a reader sees, one entry per block or line.
fn text_lines(html: &str) -> Vec<String> {
    static BREAK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>|</(p|div|li|h[1-6]|tr|pre|blockquote|figure|table|ul|ol)>").unwrap());
    static IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)<img\b[^>]*?\bsrc="([^"]*)"[^>]*>"#).unwrap());
    let html = IMAGE.replace_all(html, "\n[이미지 $1]\n");
    let html = BREAK.replace_all(&html, "\n");
    let text = crate::util::strip_tags(&html);
    html_escape::decode_html_entities(&text)
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect()
}

/// Line comparison (longest common subsequence). None when too long.
fn diff(old: &[String], new: &[String]) -> Option<Vec<(Change, String)>> {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (a, b) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);
    let (n, m) = (a.len(), b.len());
    if (n + 1).saturating_mul(m + 1) > MAX_DIFF_CELLS {
        return None;
    }
    let mut lcs = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[at(i, j)] = if a[i] == b[j] { lcs[at(i + 1, j + 1)] + 1 } else { lcs[at(i + 1, j)].max(lcs[at(i, j + 1)]) };
        }
    }
    let same = |l: &String| (Change::Same, l.clone());
    let mut out: Vec<(Change, String)> = old[..head].iter().map(same).collect();
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            out.push(same(&a[i]));
            i += 1;
            j += 1;
        } else if j == m || (i < n && lcs[at(i + 1, j)] >= lcs[at(i, j + 1)]) {
            out.push((Change::Old, a[i].clone()));
            i += 1;
        } else {
            out.push((Change::New, b[j].clone()));
            j += 1;
        }
    }
    out.extend(old[old.len() - tail..].iter().map(same));
    Some(out)
}

/// Changed lines with `context` unchanged ones around them; longer
/// unchanged stretches become one "gap" entry with their line count.
fn hunks(lines: &[(Change, String)], context: usize) -> Vec<Json> {
    let mut near = vec![false; lines.len()];
    for (i, _) in lines.iter().enumerate().filter(|(_, (k, _))| *k != Change::Same) {
        near[i.saturating_sub(context)..(i + context + 1).min(lines.len())].fill(true);
    }
    let mut out = Vec::new();
    let mut skipped = 0;
    for (keep, (kind, text)) in near.iter().zip(lines) {
        if !keep {
            skipped += 1;
            continue;
        }
        if skipped > 0 {
            out.push(json!({"kind": "gap", "lines": skipped}));
            skipped = 0;
        }
        let kind = match kind {
            Change::Same => "same",
            Change::Old => "old",
            Change::New => "new",
        };
        out.push(json!({"kind": kind, "text": text}));
    }
    if skipped > 0 {
        out.push(json!({"kind": "gap", "lines": skipped}));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.split(' ').filter(|l| !l.is_empty()).map(String::from).collect()
    }

    #[test]
    fn reads_text_from_html() {
        let html =
            "<h2>제목</h2>\r\n<p>첫&nbsp;줄<br>둘째 &amp; <b>줄</b></p><p></p><img alt=\"x\" src=\"/media/a.png\"><ul><li>하나</li></ul>";
        assert_eq!(text_lines(html), ["제목", "첫 줄", "둘째 & 줄", "[이미지 /media/a.png]", "하나"]);
    }

    #[test]
    fn compares_lines() {
        let kinds = |a: &str, b: &str| {
            diff(&lines(a), &lines(b))
                .unwrap()
                .iter()
                .map(|(k, l)| {
                    format!(
                        "{}{l}",
                        if *k == Change::Same {
                            ""
                        } else if *k == Change::Old {
                            "-"
                        } else {
                            "+"
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(kinds("a b c d", "a x c d"), "a -b +x c d");
        assert_eq!(kinds("a b", "a b"), "a b");
        assert_eq!(kinds("", "a b"), "+a +b");
        assert_eq!(kinds("a a", "a"), "a -a");
        assert_eq!(kinds("a b c", "c a b"), "+c a b -c");
        let long: Vec<String> = (0..3000).map(|n| n.to_string()).collect();
        let other: Vec<String> = (0..3000).map(|n| format!("x{n}")).collect();
        assert!(diff(&long, &other).is_none(), "too long to compare");
    }

    #[test]
    fn folds_unchanged_lines() {
        let d = diff(&lines("a b c d e f g"), &lines("a b c d e f x")).unwrap();
        let h = hunks(&d, 2);
        assert_eq!(h[0], json!({"kind": "gap", "lines": 4}));
        assert_eq!(h.len(), 5, "gap, e, f, -g, +x");
        assert!(hunks(&diff(&lines("a"), &lines("a")).unwrap(), 2).len() == 1);
    }
}

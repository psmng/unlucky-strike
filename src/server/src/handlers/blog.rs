use axum::http::{HeaderValue, header};
use chrono::{DateTime, Utc};
use rand::Rng;
use serde::Serialize;
use serde_json::json;
use sqlx::AssertSqlSafe;
use sqlx::PgPool;

use crate::app::{AppError, HandlerResult, Req, Shared, redirect, render};
use crate::catalog;
use crate::handlers::{posts, strict_page};
use crate::jobs::notices;
use crate::post_html;
use crate::util::{kst, like_contains, py_isoformat_utc};

const PER_PAGE: i64 = 15;

#[derive(Serialize, Clone, Debug)]
pub struct CategoryRef {
    pub id: i64,
    /// As in the URL (/blog/<name>).
    pub name: String,
    /// As shown on pages.
    pub label: String,
}

/// What readers see for a category. The travel categories are named
/// "<code>:<name>" and stay so in their (indexed) URLs.
pub fn category_label(name: &str) -> String {
    match name {
        "euro-vision:노랑풍선" => "동유럽 여행",
        "comiket-trip:코미케" => "도쿄 여행",
        "bg-okinawa:오키나와" => "오키나와 여행",
        _ => name.split_once(':').map(|(_, label)| label).filter(|label| !label.is_empty()).unwrap_or(name),
    }
    .to_string()
}

#[derive(Serialize, Clone, Debug)]
pub struct PostItem {
    pub pk: i64,
    pub title: String,
    pub created_on: String,
    pub categories: Vec<CategoryRef>,
}

/// Posts by id (keeping the given order) with their categories.
pub async fn load_post_items(db: &PgPool, ids: &[i64]) -> anyhow::Result<Vec<PostItem>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<(i64, String, DateTime<Utc>)> =
        sqlx::query_as("SELECT id::int8, title, created_on FROM blog_post WHERE id = ANY($1)").bind(ids).fetch_all(db).await?;
    let cats = categories_for(db, ids).await?;
    let mut items = Vec::new();
    for id in ids {
        if let Some((pk, title, created_on)) = rows.iter().find(|r| r.0 == *id) {
            items.push(PostItem {
                pk: *pk,
                title: title.clone(),
                created_on: kst(created_on),
                categories: cats.iter().filter(|c| c.0 == *id).map(|c| c.1.clone()).collect(),
            });
        }
    }
    Ok(items)
}

async fn categories_for(db: &PgPool, ids: &[i64]) -> anyhow::Result<Vec<(i64, CategoryRef)>> {
    let rows: Vec<(i64, i64, String)> = sqlx::query_as(
        "SELECT pc.post_id::int8, c.id::int8, c.name FROM blog_post_categories pc
         JOIN blog_category c ON c.id = pc.category_id WHERE pc.post_id = ANY($1) ORDER BY pc.post_id, c.id",
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(post, id, name)| (post, CategoryRef { id, label: category_label(&name), name })).collect())
}

/// /blog/ and /blog/<category>: published posts, newest first, with the
/// old search (q + type=all|title|content; q needs two or more characters).
pub async fn list(app: &Shared, req: Req, category: Option<String>) -> HandlerResult {
    let q = req.get("q").unwrap_or("").to_string();
    let search_type = req.get("type").unwrap_or("").to_string();

    let mut sql = String::from("FROM blog_post p WHERE p.status = 1");
    let mut binds: Vec<String> = Vec::new();
    if let Some(category) = &category {
        binds.push(like_contains(category));
        sql.push_str(&format!(
            " AND EXISTS (SELECT 1 FROM blog_post_categories pc JOIN blog_category c ON c.id = pc.category_id
               WHERE pc.post_id = p.id AND c.name LIKE ${})",
            binds.len()
        ));
    }
    if q.chars().count() > 1 {
        let column_filter = match search_type.as_str() {
            "all" => Some("(p.title ILIKE $N OR p.body ILIKE $N)"),
            "title" => Some("p.title ILIKE $N"),
            "content" => Some("p.body ILIKE $N"),
            _ => None,
        };
        if let Some(filter) = column_filter {
            binds.push(like_contains(&q));
            sql.push_str(" AND ");
            sql.push_str(&filter.replace("$N", &format!("${}", binds.len())));
        }
    }

    let count_sql = format!("SELECT count(*) {sql}");
    let mut count_query = sqlx::query_as::<_, (i64,)>(AssertSqlSafe(count_sql.as_str()));
    for b in &binds {
        count_query = count_query.bind(b);
    }
    let (count,) = count_query.fetch_one(&app.db).await?;
    let page = strict_page(req.get("page"), count, PER_PAGE)?;

    let list_sql =
        format!("SELECT p.id::int8 {sql} ORDER BY p.created_on DESC, p.id DESC LIMIT {PER_PAGE} OFFSET {}", page.offset(PER_PAGE));
    let mut list_query = sqlx::query_as::<_, (i64,)>(AssertSqlSafe(list_sql.as_str()));
    for b in &binds {
        list_query = list_query.bind(b);
    }
    let ids: Vec<i64> = list_query.fetch_all(&app.db).await?.into_iter().map(|r| r.0).collect();
    let posts = load_post_items(&app.db, &ids).await?;

    // Five page links around the current page, as before.
    let cur = req.get("page").and_then(|p| p.parse::<i64>().ok()).unwrap_or(page.number);
    let start = ((cur - 1) / 5) * 5;
    let end = (start + 5).min(page.num_pages);
    let page_range: Vec<i64> = (start + 1..=end).collect();

    let template = if category.is_some() { "blog_category.html" } else { "blog_index.html" };
    render(
        app,
        &req,
        template,
        json!({
            "post_list": posts,
            "paginator": {"count": page.count, "num_pages": page.num_pages},
            "page_obj": page,
            "is_paginated": page.num_pages > 1,
            "page_range": page_range,
            "q": if q.chars().count() > 1 { q.clone() } else { String::new() },
            "type": search_type,
            "category_label": category.as_deref().map(category_label),
            "category": category,
        }),
    )
    .await
}

/// "[IPC 프로그래밍] pipe" and "[IPC 프로그래밍] fifo" are one series.
fn series(title: &str) -> Option<&str> {
    let tag = title.trim().strip_prefix('[')?.split_once(']')?.0;
    // "백준 1978번" names the problem; the series is the site.
    Some(tag.split_once(' ').filter(|(_, rest)| rest.ends_with('번')).map(|(site, _)| site).unwrap_or(tag))
}

struct Neighbour {
    id: i64,
    title: String,
    /// How many categories it shares with the current post.
    shared: i64,
    /// Shares the current post's smallest category.
    narrowest: bool,
}

/// Links under a post: the ones before and after it, and up to five more on
/// the same subject. `posts` is oldest first and holds every published post
/// that shares a category, the current one included.
fn pick_related(posts: &[Neighbour], current: i64) -> (Option<&Neighbour>, Option<&Neighbour>, Vec<&Neighbour>) {
    const MORE: usize = 5;
    let Some(here) = posts.iter().position(|p| p.id == current) else { return (None, None, Vec::new()) };
    let tag = series(&posts[here].title);
    let in_series = |p: &Neighbour| tag.is_some() && series(&p.title) == tag;
    // The series when the post has one, else the narrowest category.
    let has_series = posts.iter().any(|p| p.id != current && in_series(p) && p.narrowest);
    let in_row = |p: &&Neighbour| p.narrowest && (!has_series || in_series(p));
    let previous = posts[..here].iter().rev().find(in_row);
    let next = posts[here + 1..].iter().find(in_row);
    let mut more: Vec<(usize, &Neighbour)> =
        posts.iter().enumerate().filter(|(_, p)| p.id != current && ![previous, next].iter().flatten().any(|n| n.id == p.id)).collect();
    more.sort_by_key(|(i, p)| (!in_series(p), !p.narrowest, -p.shared, i.abs_diff(here)));
    (previous, next, more.into_iter().take(MORE).map(|(_, p)| p).collect())
}

/// Published posts that go with a tool (catalog::GUIDES), in that order. A
/// page is still served without them when the database does not answer.
pub async fn guides(db: &PgPool, url_name: &str) -> Vec<serde_json::Value> {
    let wanted = catalog::guides(url_name);
    if wanted.is_empty() {
        return Vec::new();
    }
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT p.id::int8, p.title FROM blog_post p
         JOIN unnest($1::text[]) WITH ORDINALITY AS w(post, place) ON p.slug = w.post OR p.id::text = w.post
         WHERE p.status = 1 ORDER BY w.place",
    )
    .bind(wanted.iter().map(|w| w.to_string()).collect::<Vec<_>>())
    .fetch_all(db)
    .await
    .unwrap_or_default();
    rows.into_iter().map(|(id, title)| json!({"pk": id, "title": title})).collect()
}

/// Tools that go with a post: the ones it is a guide for, then by its
/// categories.
fn related_tools(id: i64, slug: &str, categories: &[CategoryRef]) -> Vec<catalog::ToolView> {
    const MOST: usize = 5;
    let has = |names: &[&str]| categories.iter().any(|c| names.contains(&c.name.to_lowercase().as_str()));
    let names: &[&str] = if has(&["finance"]) {
        &["exchange_rate", "us_interest_rates", "us_economy", "interest_rates"]
    } else if categories.iter().any(|c| c.label.ends_with("여행")) {
        &["exchange_rate", "public_holidays", "date_calculator"]
    } else if has(&["info"]) {
        &["character_counter", "image_compressor", "age_calculator", "pyeong_calculator"]
    } else if has(&["essay", "review"]) {
        &["birth_economy", "jinx_lab", "saju_test"]
    } else {
        &["regex_tester", "character_counter", "unit_converter"]
    };
    let mut all = catalog::tools_for_post(id, slug);
    for name in names {
        if !all.contains(name) {
            all.push(name);
        }
    }
    all.into_iter().take(MOST).filter_map(|name| catalog::find_tool(name, &[])).map(|(tool, _)| tool.view()).collect()
}

async fn neighbours(db: &PgPool, id: i64) -> anyhow::Result<Vec<Neighbour>> {
    let rows: Vec<(i64, String, i64, bool)> = sqlx::query_as(
        "WITH mine AS (
             SELECT pc.category_id, (SELECT count(*) FROM blog_post_categories x WHERE x.category_id = pc.category_id) AS size
             FROM blog_post_categories pc WHERE pc.post_id = $1),
         narrowest AS (SELECT category_id FROM mine ORDER BY size, category_id LIMIT 1)
         SELECT p.id::int8, p.title, count(*), bool_or(pc.category_id = (SELECT category_id FROM narrowest))
         FROM blog_post_categories pc JOIN blog_post p ON p.id = pc.post_id
         WHERE pc.category_id IN (SELECT category_id FROM mine) AND (p.status = 1 OR p.id = $1)
         GROUP BY p.id, p.title, p.created_on ORDER BY p.created_on, p.id",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(id, title, shared, narrowest)| Neighbour { id, title, shared, narrowest }).collect())
}

#[derive(sqlx::FromRow)]
struct PostRow {
    id: i64,
    title: String,
    slug: String,
    body: Option<String>,
    status: i32,
    created_on: DateTime<Utc>,
    last_modified: DateTime<Utc>,
    username: String,
    first_name: String,
    last_name: String,
}

pub async fn detail(app: &Shared, mut req: Req) -> HandlerResult {
    let pk: i64 = req.route.param("pk").parse().map_err(|_| AppError::NotFound)?;
    let post: PostRow = sqlx::query_as(
        "SELECT p.id::int8 AS id, p.title, p.slug, p.body, p.status::int4 AS status, p.created_on, p.last_modified, u.username, u.first_name, u.last_name
         FROM blog_post p JOIN auth_user u ON u.id = p.author_id WHERE p.id = $1",
    )
    .bind(pk)
    .fetch_optional(&app.db)
    .await?
    .ok_or(AppError::NotFound)?;
    // Drafts and posts in the trash: a preview for admins, 404 for the rest.
    let preview = post.status != posts::PUBLISHED;
    if preview && (req.is_post() || !req.user.as_ref().is_some_and(|u| u.can_admin())) {
        return Err(AppError::NotFound);
    }

    let mut form_error = String::new();
    let mut form_values = json!({"author": "", "body": ""});
    if req.is_post() {
        let form = req.form().await?;
        let field = |k: &str| form.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
        let (author, body, verification, expected) =
            (field("author"), field("body"), field("verification"), field("current_comment_validator"));
        // Honeypot: real visitors never fill this hidden field.
        let honeypot = field("website");
        if author.is_empty() || body.is_empty() || author.chars().count() > 60 || verification.chars().count() > 10 {
            form_error = "이름과 댓글 내용을 입력하세요.".into();
        } else if verification != expected || !honeypot.is_empty() {
            form_error = "확인 코드가 올바르지 않습니다.".into();
        } else {
            sqlx::query("INSERT INTO blog_comment (author, body, created_on, post_id) VALUES ($1, $2, now(), $3)")
                .bind(&author)
                .bind(&body)
                .bind(pk)
                .execute(&app.db)
                .await?;
            // Not for the admin's own replies.
            if !req.user.as_ref().is_some_and(|u| u.can_admin()) {
                notices::queue(&app.db, notices::COMMENT, &notices::comment_line(&author, &body, &post.title)).await;
            }
            return Ok(redirect(&format!("/blog/{pk}#comments-title"), false));
        }
        form_values = json!({"author": author, "body": body});
    }

    let categories: Vec<CategoryRef> = categories_for(&app.db, &[pk]).await?.into_iter().map(|c| c.1).collect();
    let comments: Vec<(String, String, DateTime<Utc>)> =
        sqlx::query_as("SELECT author, body, created_on FROM blog_comment WHERE post_id = $1 ORDER BY created_on DESC, id DESC")
            .bind(pk)
            .fetch_all(&app.db)
            .await?;
    let comments: Vec<_> = comments
        .into_iter()
        .map(|(author, body, created_on)| json!({"author": author, "body": body, "created_on": kst(&created_on)}))
        .collect();
    let full_name = format!("{} {}", post.first_name, post.last_name).trim().to_string();
    let author_name = if full_name.is_empty() { post.username.clone() } else { full_name };
    let around = neighbours(&app.db, pk).await?;
    let (previous, next, more) = pick_related(&around, pk);
    let link = |p: &Neighbour| json!({"pk": p.id, "title": p.title});
    let body = post.body.unwrap_or_default();
    let names: Vec<String> = categories.iter().map(|c| c.name.clone()).collect();
    let comment_validator: u32 = rand::rng().random_range(10..100);

    let mut response = render(
        app,
        &req,
        "blog_detail.html",
        json!({
            "post": {
                "pk": post.id,
                "title": post.title,
                "description": post_html::description(&body, &post.title, &names),
                "image": post_html::first_image(&body),
                "body": post_html::prepare(&body, &post.title),
                "author": post.username,
                "author_name": author_name,
                "created_on": kst(&post.created_on),
                "created_on_iso": py_isoformat_utc(&post.created_on),
                "last_modified_iso": py_isoformat_utc(&post.last_modified),
                "categories": categories,
            },
            "previous": previous.map(link),
            "next": next.map(link),
            "more_posts": more.into_iter().map(link).collect::<Vec<_>>(),
            "post_tools": related_tools(post.id, &post.slug, &categories),
            "comments": comments,
            "comment_validator": comment_validator,
            "form_error": form_error,
            "form_values": form_values,
            "preview": preview.then(|| posts::status_label(post.status)),
            "trashed": post.status == posts::TRASHED,
        }),
    )
    .await?;
    if preview {
        response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(id: i64, title: &str, shared: i64, narrowest: bool) -> Neighbour {
        Neighbour { id, title: title.into(), shared, narrowest }
    }

    #[test]
    fn category_labels() {
        assert_eq!(category_label("euro-vision:노랑풍선"), "동유럽 여행");
        assert_eq!(category_label("new-trip:부산"), "부산");
        assert_eq!(category_label("Python"), "Python");
        assert_eq!(category_label("odd:"), "odd:");
    }

    #[test]
    fn related_posts_follow_the_series() {
        assert_eq!(series("[백준 1978번] 소수 찾기"), Some("백준"));
        assert_eq!(series("[IPC 프로그래밍] pipe"), Some("IPC 프로그래밍"));
        assert_eq!(series("보라색 환타"), None);

        let posts = [
            post(1, "[C] makefile", 1, true),
            post(2, "[IPC 프로그래밍] pipe", 1, true),
            post(3, "[C] 라이브러리", 1, true),
            post(4, "[IPC 프로그래밍] fifo", 1, true),
            post(5, "[터미널] sort", 1, false),
            post(6, "[IPC 프로그래밍] shm", 1, true),
            post(7, "[IPC 프로그래밍] lock", 1, true),
        ];
        let ids = |v: Vec<&Neighbour>| v.iter().map(|p| p.id).collect::<Vec<_>>();
        let (previous, next, more) = pick_related(&posts, 4);
        assert_eq!((previous.unwrap().id, next.unwrap().id), (2, 6));
        assert_eq!(ids(more), [7, 3, 1, 5], "series, then the same category, then the rest");
        // First of its series; a post without a series walks its category.
        assert!(pick_related(&posts, 2).0.is_none());
        let plain = [post(1, "가", 1, true), post(2, "나", 1, true), post(3, "[C] 다", 1, true)];
        let (previous, next, _) = pick_related(&plain, 2);
        assert_eq!((previous.unwrap().id, next.unwrap().id), (1, 3));
        assert!(pick_related(&[], 1).2.is_empty());
    }
}

use axum::http::{HeaderValue, header};
use chrono::{DateTime, Utc};
use rand::Rng;
use serde::Serialize;
use serde_json::json;
use sqlx::AssertSqlSafe;
use sqlx::PgPool;

use crate::app::{AppError, HandlerResult, Req, Shared, redirect, render};
use crate::handlers::{posts, strict_page};
use crate::jobs::notices;
use crate::util::{kst, like_contains, py_isoformat_utc};

const PER_PAGE: i64 = 15;

#[derive(Serialize, Clone, Debug)]
pub struct CategoryRef {
    pub id: i64,
    pub name: String,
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
    Ok(rows.into_iter().map(|(post, id, name)| (post, CategoryRef { id, name })).collect())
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
            "category": category,
        }),
    )
    .await
}

#[derive(sqlx::FromRow)]
struct PostRow {
    id: i64,
    title: String,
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
        "SELECT p.id::int8 AS id, p.title, p.body, p.status::int4 AS status, p.created_on, p.last_modified, u.username, u.first_name, u.last_name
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
    let comment_validator: u32 = rand::rng().random_range(10..100);

    let mut response = render(
        app,
        &req,
        "blog_detail.html",
        json!({
            "post": {
                "pk": post.id,
                "title": post.title,
                "body": post.body.unwrap_or_default(),
                "author": post.username,
                "author_name": author_name,
                "created_on": kst(&post.created_on),
                "created_on_iso": py_isoformat_utc(&post.created_on),
                "last_modified_iso": py_isoformat_utc(&post.last_modified),
                "categories": categories,
            },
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

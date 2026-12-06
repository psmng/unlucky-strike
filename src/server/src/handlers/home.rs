use serde_json::json;

use crate::app::{HandlerResult, Req, Shared, render, text};
use crate::catalog;
use crate::handlers::blog::{PostItem, load_post_items};
use crate::handlers::finance::macro_metrics_with_latest;
use crate::util::{kst, today_kst};

pub async fn page(app: &Shared, req: Req, template: &str) -> HandlerResult {
    render(app, &req, template, json!({})).await
}

pub fn plain(app: &Shared, template: &str, content_type: &'static str) -> HandlerResult {
    let body = app.env.get_template(template)?.render(())?;
    Ok(text(content_type, body))
}

pub async fn index(app: &Shared, req: Req) -> HandlerResult {
    let ids: Vec<(i64,)> = sqlx::query_as("SELECT id::int8 FROM blog_post WHERE status = 1 ORDER BY created_on DESC, id DESC LIMIT 8")
        .fetch_all(&app.db)
        .await?;
    let latest_posts: Vec<PostItem> = load_post_items(&app.db, &ids.iter().map(|r| r.0).collect::<Vec<_>>()).await?;
    let galleries: Vec<(String, String, chrono::DateTime<chrono::Utc>)> =
        sqlx::query_as("SELECT title, slug, created_at FROM gallery_gallery ORDER BY created_at DESC, id DESC LIMIT 4")
            .fetch_all(&app.db)
            .await?;
    let latest_galleries: Vec<_> = galleries
        .into_iter()
        .map(|(title, slug, created_at)| json!({"title": title, "slug": slug, "created_at": kst(&created_at)}))
        .collect();
    let today = today_kst();
    let ipos: Vec<(String, chrono::NaiveDate, chrono::NaiveDate)> = sqlx::query_as(
        "SELECT company_name, subscription_start, subscription_end FROM projects_ipoevent
         WHERE subscription_end >= $1 ORDER BY subscription_start, company_name LIMIT 4",
    )
    .bind(today)
    .fetch_all(&app.db)
    .await?;
    let upcoming_ipos: Vec<_> = ipos
        .into_iter()
        .map(|(company_name, s, e)| json!({"company_name": company_name, "subscription_start": s.to_string(), "subscription_end": e.to_string()}))
        .collect();
    render(
        app,
        &req,
        "home_index.html",
        json!({
            "popular_tools": catalog::popular_tools(),
            "new_tools": catalog::new_tools(),
            "latest_posts": latest_posts,
            "latest_galleries": latest_galleries,
            "macro_metrics": macro_metrics_with_latest(&app.db).await?,
            "fx_quotes": crate::handlers::finance::fx_quotes(&app.db).await?.into_iter().take(4).collect::<Vec<_>>(),
            "market_cards": crate::handlers::markets::index_quotes(&app.db).await?,
            "upcoming_ipos": upcoming_ipos,
        }),
    )
    .await
}

pub async fn search(app: &Shared, req: Req) -> HandlerResult {
    let query: String = req.get("q").unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
    let tools: Vec<_> = catalog::search_tools(&query);
    let mut posts: Vec<PostItem> = Vec::new();
    if query.chars().count() > 1 {
        let pattern = crate::util::like_contains(&query);
        let ids: Vec<(i64,)> = sqlx::query_as(
            "SELECT id::int8 FROM blog_post WHERE status = 1 AND (title ILIKE $1 OR body ILIKE $1)
             ORDER BY created_on DESC, id DESC LIMIT 20",
        )
        .bind(&pattern)
        .fetch_all(&app.db)
        .await?;
        posts = load_post_items(&app.db, &ids.iter().map(|r| r.0).collect::<Vec<_>>()).await?;
    }
    let tool_results: Vec<_> = tools.into_iter().map(|(t, category)| (t, json!({"title": category}))).collect();
    render(
        app,
        &req,
        "site_search.html",
        json!({
            "search_query": query,
            "tool_results": tool_results,
            "post_results": posts,
        }),
    )
    .await
}

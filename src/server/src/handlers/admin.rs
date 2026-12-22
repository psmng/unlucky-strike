//! /admin/: replaces the Django admin. Sign in with the existing Django
//! accounts; edit blog posts (TinyMCE editor), categories, comments, gallery
//! albums/posts/photos/tags, ETF dividends and macro alert rules.
//!
//! Each table is described once in `resources()`; list, add, change and
//! delete pages are generic over that description.

use sqlx::AssertSqlSafe;
use std::collections::HashMap;

use axum::http::{HeaderValue, header};
use serde_json::{Value as Json, json};

use crate::app::{AppError, HandlerResult, Req, Shared, json as json_response, redirect, render};
use crate::auth;
use crate::handlers::gallery::{check_image, media_url, remove_photo_files, save_image};
use crate::handlers::{logins, posts};
use crate::jobs::macro_data::MACRO_METRICS;

#[derive(Clone)]
enum Kind {
    Text(usize),
    Slug(usize),
    Textarea,
    Html,
    Decimal,
    Date,
    Bool,
    /// Single choice: (value, label) options from a query or fixed list.
    Select(Options),
    /// Many-to-many through table: (through, own fk, other fk, options).
    Multi(&'static str, &'static str, &'static str, Options),
    /// File stored under media/<dir>/YYYY/MM/.
    File(&'static str),
}

#[derive(Clone)]
enum Options {
    Sql(&'static str),
    Fixed(Vec<(String, String)>),
}

#[derive(Clone)]
struct Field {
    name: &'static str,
    label: &'static str,
    kind: Kind,
    required: bool,
    help: &'static str,
    /// SQL cast used when writing the value.
    cast: &'static str,
}

fn field(name: &'static str, label: &'static str, kind: Kind) -> Field {
    let cast = match &kind {
        Kind::Decimal => "numeric",
        Kind::Date => "date",
        Kind::Bool => "boolean",
        Kind::Select(_) => "int8",
        _ => "text",
    };
    Field { name, label, kind, required: true, help: "", cast }
}

fn optional(mut f: Field) -> Field {
    f.required = false;
    f
}

fn help(mut f: Field, text: &'static str) -> Field {
    f.help = text;
    f
}

fn text_select(mut f: Field) -> Field {
    f.cast = "text";
    f
}

#[derive(Clone)]
struct Resource {
    slug: &'static str,
    title: &'static str,
    group: &'static str,
    table: &'static str,
    /// (header, SQL expression on alias `t`) for the list page.
    columns: Vec<(&'static str, &'static str)>,
    order: &'static str,
    /// Which rows this section lists and counts (alias `t`).
    scope: &'static str,
    search: Vec<&'static str>,
    fields: Vec<Field>,
    /// Extra assignments on insert / update, e.g. timestamps.
    on_insert: Vec<(&'static str, &'static str)>,
    on_update: Vec<(&'static str, &'static str)>,
    /// Statements run before DELETE (Django did these cascades in Python).
    before_delete: Vec<&'static str>,
    read_only: bool,
    /// Checkboxes on the list to delete several rows at once. Only for
    /// tables whose rows nothing else refers to.
    bulk: bool,
    /// A line under the list title.
    note: &'static str,
    photos: bool,
    public_url: Option<&'static str>,
}

fn resource(slug: &'static str, title: &'static str, group: &'static str, table: &'static str) -> Resource {
    Resource {
        slug,
        title,
        group,
        table,
        columns: Vec::new(),
        order: "t.id DESC",
        scope: "TRUE",
        search: Vec::new(),
        fields: Vec::new(),
        on_insert: Vec::new(),
        on_update: Vec::new(),
        before_delete: Vec::new(),
        read_only: false,
        bulk: false,
        note: "",
        photos: false,
        public_url: None,
    }
}

const KST_TS: &str = "YYYY-MM-DD HH24:MI";

fn resources() -> Vec<Resource> {
    let metric_options = Options::Fixed(MACRO_METRICS.iter().map(|m| (m.code.to_string(), m.name.to_string())).collect());
    let mut v = Vec::new();

    let mut r = resource("posts", "블로그 글", "블로그", "blog_post");
    r.columns = vec![
        ("제목", "t.title"),
        ("slug", "t.slug"),
        ("상태", "CASE t.status WHEN 1 THEN '공개' ELSE '임시저장' END"),
        ("작성", "to_char(t.created_on AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI')"),
        ("수정", "to_char(t.last_modified AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI')"),
    ];
    r.order = "t.created_on DESC, t.id DESC";
    // Posts in the trash have their own page (posts::trash).
    r.scope = "t.status <> 2";
    r.search = vec!["t.title", "t.body"];
    r.fields = vec![
        field("title", "제목", Kind::Text(255)),
        help(field("slug", "slug", Kind::Slug(255)), "영문, 숫자, -, _ 만 사용. 비워 두면 제목으로 만듭니다."),
        field(
            "author_id",
            "작성자",
            Kind::Select(Options::Sql("SELECT id::int8::text, username FROM auth_user WHERE is_active ORDER BY username")),
        ),
        optional(field(
            "categories",
            "분류",
            Kind::Multi(
                "blog_post_categories",
                "post_id",
                "category_id",
                Options::Sql("SELECT id::int8::text, name FROM blog_category ORDER BY name"),
            ),
        )),
        field("status", "상태", Kind::Select(Options::Fixed(vec![("1".into(), "공개".into()), ("0".into(), "임시저장".into())]))),
        optional(field("body", "본문", Kind::Html)),
        optional(field("upload_file", "첨부 파일", Kind::File("blog"))),
    ];
    r.on_insert = vec![("created_on", "now()"), ("last_modified", "now()")];
    r.on_update = vec![("last_modified", "now()")];
    r.public_url = Some("/blog/{id}");
    v.push(r);

    let mut r = resource("categories", "블로그 분류", "블로그", "blog_category");
    r.columns = vec![("이름", "t.name"), ("만든 날", "to_char(t.created_on AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI')")];
    r.order = "t.name";
    r.fields = vec![field("name", "이름", Kind::Text(20))];
    r.on_insert = vec![("created_on", "now()"), ("last_modified", "now()")];
    r.on_update = vec![("last_modified", "now()")];
    r.before_delete = vec!["DELETE FROM blog_post_categories WHERE category_id = $1"];
    v.push(r);

    let mut r = resource("comments", "블로그 댓글", "블로그", "blog_comment");
    r.columns = vec![
        ("작성자", "t.author"),
        ("내용", "left(t.body, 60)"),
        ("글", "(SELECT title FROM blog_post p WHERE p.id = t.post_id)"),
        ("작성", "to_char(t.created_on AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI')"),
    ];
    r.order = "t.created_on DESC, t.id DESC";
    r.search = vec!["t.author", "t.body"];
    r.fields = vec![
        field("author", "작성자", Kind::Text(60)),
        field("body", "내용", Kind::Textarea),
        field("post_id", "글", Kind::Select(Options::Sql("SELECT id::int8::text, title FROM blog_post ORDER BY created_on DESC"))),
    ];
    r.on_insert = vec![("created_on", "now()")];
    r.bulk = true;
    v.push(r);

    let mut r = resource("galleries", "앨범", "갤러리", "gallery_gallery");
    r.columns =
        vec![("제목", "t.title"), ("slug", "t.slug"), ("만든 날", "to_char(t.created_at AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI')")];
    r.order = "t.created_at DESC, t.id DESC";
    r.fields = vec![
        field("title", "제목", Kind::Text(150)),
        help(field("slug", "slug", Kind::Slug(160)), "비워 두면 제목으로 만듭니다."),
        optional(field("description", "설명", Kind::Textarea)),
    ];
    r.on_insert = vec![("created_at", "now()"), ("created_by_id", "$USER")];
    r.before_delete = vec!["UPDATE gallery_post SET gallery_id = NULL WHERE gallery_id = $1"];
    r.public_url = Some("/gallery/album/{slug}/");
    v.push(r);

    let mut r = resource("gallery-posts", "사진 게시물", "갤러리", "gallery_post");
    r.columns = vec![
        ("번호", "t.id::text"),
        ("설명", "left(t.caption, 50)"),
        ("사진", "(SELECT count(*) FROM gallery_photo ph WHERE ph.post_id = t.id)::text"),
        ("공개", "CASE WHEN t.is_public THEN '공개' ELSE '비공개' END"),
        ("올린 날", "to_char(t.created_at AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI')"),
    ];
    r.order = "t.created_at DESC, t.id DESC";
    r.search = vec!["t.caption"];
    r.fields = vec![
        optional(field("caption", "설명", Kind::Textarea)),
        optional(field(
            "gallery_id",
            "앨범",
            Kind::Select(Options::Sql("SELECT id::int8::text, title FROM gallery_gallery ORDER BY created_at DESC")),
        )),
        optional(field(
            "tags",
            "태그",
            Kind::Multi(
                "gallery_post_tags",
                "post_id",
                "tag_id",
                Options::Sql("SELECT id::int8::text, name FROM gallery_tag ORDER BY name"),
            ),
        )),
        optional(field("is_public", "공개", Kind::Bool)),
    ];
    r.on_insert = vec![("created_at", "now()"), ("updated_at", "now()"), ("uploaded_by_id", "$USER")];
    r.on_update = vec![("updated_at", "now()")];
    r.before_delete = vec![
        "DELETE FROM gallery_photo WHERE post_id = $1",
        "DELETE FROM gallery_post_tags WHERE post_id = $1",
        "DELETE FROM gallery_post_likes WHERE post_id = $1",
        "DELETE FROM gallery_comment WHERE post_id = $1",
    ];
    r.photos = true;
    r.public_url = Some("/gallery/post/{id}/");
    v.push(r);

    let mut r = resource("tags", "태그", "갤러리", "gallery_tag");
    r.columns = vec![("이름", "t.name")];
    r.order = "t.name";
    r.search = vec!["t.name"];
    r.fields = vec![field("name", "이름", Kind::Text(50))];
    r.before_delete = vec!["DELETE FROM gallery_post_tags WHERE tag_id = $1"];
    v.push(r);

    let mut r = resource("gallery-comments", "갤러리 댓글", "갤러리", "gallery_comment");
    r.columns = vec![
        ("작성자", "coalesce((SELECT username FROM auth_user u WHERE u.id = t.user_id), '(탈퇴)')"),
        ("내용", "left(t.text, 60)"),
        ("게시물", "t.post_id::text"),
        ("숨김", "CASE WHEN t.is_removed THEN '숨김' ELSE '' END"),
        ("작성", "to_char(t.created_at AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI')"),
    ];
    r.order = "t.created_at DESC, t.id DESC";
    r.search = vec!["t.text"];
    r.fields = vec![
        field(
            "post_id",
            "게시물",
            Kind::Select(Options::Sql("SELECT id::int8::text, id::text || '. ' || left(caption, 40) FROM gallery_post ORDER BY id DESC")),
        ),
        field("text", "내용", Kind::Textarea),
        optional(field("is_removed", "숨김", Kind::Bool)),
    ];
    r.on_insert = vec![("created_at", "now()"), ("user_id", "$USER")];
    r.bulk = true;
    v.push(r);

    let mut r = resource("etfs", "ETF", "금융", "projects_etf");
    r.columns = vec![("이름", "t.name"), ("티커", "t.ticker")];
    r.order = "t.name";
    r.fields = vec![
        field("name", "이름", Kind::Text(100)),
        field("ticker", "티커", Kind::Text(20)),
        optional(field("description", "설명", Kind::Textarea)),
    ];
    r.before_delete = vec!["DELETE FROM projects_dividend WHERE etf_id = $1"];
    r.public_url = Some("/projects/etf/{ticker}/");
    v.push(r);

    let mut r = resource("dividends", "배당", "금융", "projects_dividend");
    r.columns = vec![
        ("ETF", "(SELECT name FROM projects_etf e WHERE e.id = t.etf_id)"),
        ("지급일", "t.paid_date::text"),
        ("기준일", "coalesce(t.record_date::text, '')"),
        ("금액", "t.amount::text || ' ' || (SELECT code FROM projects_currency c WHERE c.id = t.currency_id)"),
    ];
    r.order = "t.paid_date DESC, t.id DESC";
    r.fields = vec![
        field("etf_id", "ETF", Kind::Select(Options::Sql("SELECT id::int8::text, name FROM projects_etf ORDER BY name"))),
        field("amount", "금액", Kind::Decimal),
        field("paid_date", "지급일", Kind::Date),
        optional(field("record_date", "기준일", Kind::Date)),
        field(
            "currency_id",
            "통화",
            Kind::Select(Options::Sql("SELECT id::int8::text, code || ' (' || name || ')' FROM projects_currency ORDER BY code")),
        ),
    ];
    v.push(r);

    let mut r = resource("currencies", "통화", "금융", "projects_currency");
    r.columns = vec![("코드", "t.code"), ("이름", "t.name")];
    r.order = "t.code";
    r.fields = vec![field("code", "코드", Kind::Text(10)), field("name", "이름", Kind::Text(100))];
    r.before_delete = vec!["DELETE FROM projects_dividend WHERE currency_id = $1"];
    v.push(r);

    let mut r = resource("macro-rules", "거시지표 알림 규칙", "금융", "projects_macroalertrule");
    r.columns = vec![
        ("지표", "t.metric"),
        ("조건", "CASE t.operator WHEN 'above' THEN '초과 돌파' ELSE '미만 하락' END"),
        ("기준값", "t.threshold::text"),
        ("사용", "CASE WHEN t.is_active THEN '사용' ELSE '중지' END"),
    ];
    r.order = "t.metric, t.operator, t.threshold";
    r.fields = vec![
        text_select(field("metric", "지표", Kind::Select(metric_options))),
        text_select(field(
            "operator",
            "조건",
            Kind::Select(Options::Fixed(vec![("above".into(), "초과 돌파".into()), ("below".into(), "미만 하락".into())])),
        )),
        field("threshold", "기준값", Kind::Decimal),
        optional(field("is_active", "사용", Kind::Bool)),
    ];
    r.on_insert = vec![("created_at", "now()")];
    r.before_delete = vec!["DELETE FROM projects_macroalertdelivery WHERE rule_id = $1"];
    v.push(r);

    let mut r = resource("macro-observations", "거시지표 관측값", "금융", "projects_macroobservation");
    r.columns = vec![
        ("지표", "t.metric"),
        ("관측일", "t.observed_on::text"),
        ("값", "t.value::text"),
        ("수집", "to_char(t.fetched_at AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI')"),
    ];
    r.order = "t.observed_on DESC, t.metric";
    r.search = vec!["t.metric"];
    r.read_only = true;
    v.push(r);

    let mut r = resource("macro-deliveries", "알림 발송 기록", "금융", "projects_macroalertdelivery");
    r.columns = vec![
        ("규칙", "(SELECT metric || ' ' || operator || ' ' || threshold::text FROM projects_macroalertrule ru WHERE ru.id = t.rule_id)"),
        ("관측일", "(SELECT observed_on::text FROM projects_macroobservation o WHERE o.id = t.observation_id)"),
        ("발송", "to_char(t.delivered_at AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI')"),
    ];
    r.order = "t.delivered_at DESC";
    r.read_only = true;
    v.push(r);

    let mut r = resource("logins", "로그인 이력", "계정", "admin_login_event");
    let outcome = "CASE t.outcome WHEN 'success' THEN '성공' WHEN 'denied' THEN '권한 없음' ELSE '실패' END";
    r.columns = vec![
        ("아이디", "CASE t.username WHEN '' THEN '(없는 아이디)' ELSE t.username END"),
        ("결과", outcome),
        ("IP 주소", "t.ip"),
        ("기기", "t.device"),
        ("시각", "to_char(t.created_at AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI:SS')"),
    ];
    r.search = vec!["t.username", outcome, "t.ip", "t.device"];
    r.read_only = true;
    r.note = "모르는 곳에서 성공한 로그인이 있으면 비밀번호를 바꾸세요. 바꾸면 로그인된 다른 기기는 모두 로그아웃됩니다. \
              성공은 1년, 실패는 90일 동안 보관합니다.";
    v.push(r);
    let _ = KST_TS;
    v
}

fn find_resource(slug: &str) -> Result<Resource, AppError> {
    resources().into_iter().find(|r| r.slug == slug).ok_or(AppError::NotFound)
}

fn no_store(mut response: axum::response::Response) -> axum::response::Response {
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response.headers_mut().insert("x-robots-tag", HeaderValue::from_static("noindex, nofollow"));
    response
}

pub async fn route(app: &Shared, req: Req, name: &str) -> HandlerResult {
    if name == "login" {
        return login(app, req).await.map(no_store);
    }
    let Some(user) = req.user.clone().filter(|u| u.can_admin()) else {
        if name == "upload_image" {
            return Err(AppError::Forbidden("로그인이 필요합니다.".into()));
        }
        let next = crate::routes::encode_path(&req.full_path());
        return Ok(redirect(&format!("/admin/login/?next={next}"), false));
    };
    let result = match name {
        "index" => index(app, req).await,
        "logout" => logout(app, req).await,
        "password" => password(app, req, user).await,
        "upload_image" => upload_image(app, req).await,
        "analytics" => crate::handlers::analytics::dashboard(app, req).await,
        "system" => crate::handlers::system::page(app, req).await,
        "system_live" => crate::handlers::system::live(app, req).await,
        "system_jobs" => crate::handlers::jobs::list(app, req).await,
        "system_job" => crate::handlers::jobs::detail(app, req).await,
        "system_job_run" => crate::handlers::jobs::request_run(app, req, &user).await,
        "post_trash" => posts::trash(app, req).await,
        "post_restore" => posts::restore(app, req).await,
        "post_purge" => posts::purge(app, req).await,
        "post_history" => posts::history(app, req).await,
        "post_version" => posts::version(app, req).await,
        "post_revert" => posts::revert(app, req).await,
        "list" => list(app, req).await,
        "add" => edit(app, req, user, None).await,
        "change" => {
            let pk: i64 = req.route.param("pk").parse().map_err(|_| AppError::NotFound)?;
            edit(app, req, user, Some(pk)).await
        }
        "delete" => delete(app, req).await,
        "bulk_delete" => bulk_delete(app, req).await,
        _ => Err(AppError::NotFound),
    };
    result.map(no_store)
}

fn safe_next(next: &str) -> String {
    if next.starts_with('/') && !next.starts_with("//") && !next.contains('\\') { next.to_string() } else { "/admin/".to_string() }
}

async fn login(app: &Shared, mut req: Req) -> HandlerResult {
    let next = safe_next(req.get("next").unwrap_or("/admin/"));
    if req.user.as_ref().map(|u| u.can_admin()).unwrap_or(false) && !req.is_post() {
        return Ok(redirect(&next, false));
    }
    let mut error = "";
    let mut username = String::new();
    if req.is_post() {
        let form = req.form().await?;
        let get = |k: &str| form.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
        username = get("username").trim().to_string();
        let next = safe_next(&get("next"));
        let account = auth::authenticate(&app.db, &username, &get("password")).await;
        let outcome = match &account {
            Some(user) if user.can_admin() => logins::Outcome::Success,
            Some(_) => logins::Outcome::Denied,
            None => logins::Outcome::Failed,
        };
        logins::record(&app.db, &req.headers, &username, outcome).await;
        match account {
            Some(user) if user.can_admin() => {
                let mut response = redirect(&next, false);
                let cookie = auth::session_cookie(&app.config.secret_key, &user, req.secure(&app.config));
                response.headers_mut().append(header::SET_COOKIE, HeaderValue::from_str(&cookie)?);
                return Ok(response);
            }
            _ => {
                tokio::time::sleep(std::time::Duration::from_millis(800)).await;
                error = "아이디 또는 비밀번호가 올바르지 않거나 관리자 권한이 없습니다.";
            }
        }
    }
    render(app, &req, "admin/login.html", json!({"error": error, "next": next, "username": username, "session_days": auth::SESSION_DAYS}))
        .await
}

async fn logout(_app: &Shared, mut req: Req) -> HandlerResult {
    if !req.is_post() {
        return Err(AppError::BadRequest("POST required".into()));
    }
    req.form().await?;
    let mut response = redirect("/admin/login/", false);
    response.headers_mut().append(header::SET_COOKIE, HeaderValue::from_str(&auth::clear_session_cookie())?);
    Ok(response)
}

/// Sidebar menu: resources grouped as in `resources()`. Also a template
/// global (`admin_nav()`), so every admin page shows the same menu.
pub fn groups_json() -> Json {
    let mut groups: Vec<(String, Vec<Json>)> = Vec::new();
    for r in resources() {
        let entry = json!({"slug": r.slug, "title": r.title, "read_only": r.read_only});
        match groups.iter_mut().find(|(g, _)| g == r.group) {
            Some((_, items)) => items.push(entry),
            None => groups.push((r.group.to_string(), vec![entry])),
        }
    }
    Json::Array(groups.into_iter().map(|(g, items)| json!({"title": g, "items": items})).collect())
}

/// Dashboard: row counts per table, what needs attention (server alerts,
/// failing jobs, a silent scheduler), last week's traffic and recent edits.
/// Each query is small; a failing one only blanks its own panel.
async fn index(app: &Shared, req: Req) -> HandlerResult {
    let all = resources();
    let count_sql = all
        .iter()
        .map(|r| format!("SELECT '{}'::text, count(*)::int8 FROM {} t WHERE {}", r.slug, r.table, r.scope))
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    let counts: Vec<(String, i64)> = sqlx::query_as(AssertSqlSafe(count_sql.as_str())).fetch_all(&app.db).await.unwrap_or_default();
    let count_of = |slug: &str| counts.iter().find(|(s, _)| s == slug).map(|(_, n)| *n);
    let mut groups = Vec::new();
    for g in groups_json().as_array().cloned().unwrap_or_default() {
        let items: Vec<Json> = g["items"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|mut item| {
                item["count"] = json!(count_of(item["slug"].as_str().unwrap_or("")));
                item
            })
            .collect();
        groups.push(json!({"title": g["title"], "items": items}));
    }

    let drafts: Option<(i64,)> =
        sqlx::query_as("SELECT count(*)::int8 FROM blog_post WHERE status = 0").fetch_optional(&app.db).await.ok().flatten();
    let recent_posts: Vec<(i64, String, i32, String)> = sqlx::query_as(
        "SELECT id::int8, title, status::int4, to_char(last_modified AT TIME ZONE 'Asia/Seoul', 'MM-DD HH24:MI')
         FROM blog_post WHERE status <> 2 ORDER BY last_modified DESC, id DESC LIMIT 8",
    )
    .fetch_all(&app.db)
    .await
    .unwrap_or_default();
    let recent_comments: Vec<(String, i64, String, String, String)> = sqlx::query_as(
        "SELECT * FROM (
           SELECT 'comments'::text AS kind, c.id::int8, c.author, left(c.body, 80),
                  to_char(c.created_on AT TIME ZONE 'Asia/Seoul', 'MM-DD HH24:MI') AS at, c.created_on AS ts
           FROM blog_comment c
           UNION ALL
           SELECT 'gallery-comments', g.id::int8, coalesce(u.username, ''), left(g.text, 80),
                  to_char(g.created_at AT TIME ZONE 'Asia/Seoul', 'MM-DD HH24:MI'), g.created_at
           FROM gallery_comment g LEFT JOIN auth_user u ON u.id = g.user_id
         ) x ORDER BY ts DESC LIMIT 6",
    )
    .fetch_all(&app.db)
    .await
    .map(|rows: Vec<(String, i64, String, String, String, chrono::DateTime<chrono::Utc>)>| {
        rows.into_iter().map(|(k, id, a, b, at, _)| (k, id, a, b, at)).collect()
    })
    .unwrap_or_default();

    // Attention items, mirroring /admin/system/ and the alert job.
    let alerts: Vec<(String,)> =
        sqlx::query_as("SELECT title FROM server_alert ORDER BY started_at").fetch_all(&app.db).await.unwrap_or_default();
    let failing: Vec<(String, i32)> = sqlx::query_as("SELECT job, failures FROM scheduler_job_status WHERE ok = false ORDER BY job")
        .fetch_all(&app.db)
        .await
        .unwrap_or_default();
    let heartbeat: Option<(Option<chrono::DateTime<chrono::Utc>>,)> =
        sqlx::query_as("SELECT max(taken_at) FROM server_metric").fetch_optional(&app.db).await.ok().flatten();
    let heartbeat = heartbeat.and_then(|h| h.0);
    let scheduler_silent = heartbeat.map(|t| (chrono::Utc::now() - t).num_minutes() > 20);
    let mut attention: Vec<Json> = Vec::new();
    for (title,) in &alerts {
        attention.push(json!({"level": "error", "text": format!("서버 알림: {title}"), "url": "/admin/system/"}));
    }
    for (job, failures) in &failing {
        let label = crate::jobs::scheduler::info(job).map(|i| i.label).unwrap_or(job);
        attention.push(json!({"level": "warn", "text": format!("수집 작업 {label} 실패 {failures}회 연속"), "url": format!("/admin/system/jobs/{job}/")}));
    }
    if scheduler_silent == Some(true) {
        attention.push(json!({"level": "error", "text": "스케줄러 기록이 20분 넘게 없습니다", "url": "/admin/system/"}));
    }
    let failures = logins::failures_today(&app.db).await;
    if failures >= logins::DASHBOARD_FAILURES {
        attention.push(json!({"level": "warn", "text": format!("최근 24시간 로그인 실패 {failures}회"), "url": "/admin/logins/"}));
    }

    // Last 7 days with data (GA4 lags a day, Search Console 2-3 days).
    let traffic: Option<(Option<chrono::NaiveDate>, i64, i64, Option<f64>, Option<String>)> = sqlx::query_as(
        "SELECT max(date), coalesce(sum(views), 0)::int8, coalesce(sum(users), 0)::int8, sum(ad_revenue)::float8,
                max(nullif(currency, ''))::text
         FROM analytics_ga_daily WHERE date > (SELECT max(date) FROM analytics_ga_daily) - 7",
    )
    .fetch_optional(&app.db)
    .await
    .ok()
    .flatten();
    let search: Option<(Option<chrono::NaiveDate>, i64, i64)> = sqlx::query_as(
        "SELECT max(date), coalesce(sum(clicks), 0)::int8, coalesce(sum(impressions), 0)::int8
         FROM analytics_gsc_daily WHERE date > (SELECT max(date) FROM analytics_gsc_daily) - 7",
    )
    .fetch_optional(&app.db)
    .await
    .ok()
    .flatten();
    use crate::handlers::analytics::{group as thousands, money};
    let traffic = match (traffic, search) {
        (Some((Some(end), views, users, revenue, currency)), gsc) => Some(json!({
            "end": end.format("%m-%d").to_string(),
            "views": thousands(views),
            "users": thousands(users),
            "revenue": revenue.map(|r| money(r, currency.as_deref().unwrap_or(""))),
            "clicks": gsc.as_ref().map(|g| thousands(g.1)),
            "impressions": gsc.as_ref().map(|g| thousands(g.2)),
        })),
        _ => None,
    };

    render(
        app,
        &req,
        "admin/index.html",
        json!({
            "groups": groups,
            "drafts": drafts.map(|d| d.0).unwrap_or(0),
            "recent_posts": recent_posts.into_iter().map(|(id, title, status, at)| json!({"id": id, "title": title, "public": status == 1, "at": at})).collect::<Vec<_>>(),
            "recent_comments": recent_comments.into_iter().map(|(kind, id, author, body, at)| json!({"kind": kind, "id": id, "author": author, "body": body, "at": at})).collect::<Vec<_>>(),
            "attention": attention,
            "scheduler_known": heartbeat.is_some(),
            "traffic": traffic,
        }),
    )
    .await
}

async fn password(app: &Shared, mut req: Req, user: auth::User) -> HandlerResult {
    let mut message = "";
    let mut error = "";
    if req.is_post() {
        let form = req.form().await?;
        let get = |k: &str| form.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let (current, new1, new2) = (get("current"), get("new1"), get("new2"));
        if !auth::verify_password_async(&current, Some(&user.password)).await {
            error = "현재 비밀번호가 올바르지 않습니다.";
        } else if new1.chars().count() < 10 {
            error = "새 비밀번호는 10자 이상이어야 합니다.";
        } else if new1 != new2 {
            error = "새 비밀번호 두 개가 서로 다릅니다.";
        } else {
            let hash = auth::make_password_async(&new1).await?;
            sqlx::query("UPDATE auth_user SET password = $1 WHERE id = $2").bind(&hash).bind(user.id).execute(&app.db).await?;
            // Re-issue the session: the old one is tied to the old password.
            let mut updated = user.clone();
            updated.password = hash;
            let mut response = redirect("/admin/password/?done=1", false);
            let cookie = auth::session_cookie(&app.config.secret_key, &updated, req.secure(&app.config));
            response.headers_mut().append(header::SET_COOKIE, HeaderValue::from_str(&cookie)?);
            return Ok(response);
        }
    }
    if req.get("done").is_some() {
        message = "비밀번호를 바꿨습니다.";
    }
    render(app, &req, "admin/password.html", json!({"error": error, "message": message})).await
}

/// Image upload endpoint for the TinyMCE editor (replaces /ckeditor/upload/).
async fn upload_image(app: &Shared, mut req: Req) -> HandlerResult {
    if !req.is_post() {
        return Err(AppError::BadRequest("POST required".into()));
    }
    req.check_csrf(None)?;
    let mut multipart = req.multipart().await?;
    let read_error = |e: multer::Error| {
        tracing::warn!("editor image upload failed: {e}");
        AppError::BadRequest(crate::app::upload_error_message(&e))
    };
    while let Some(field) = multipart.next_field().await.map_err(read_error)? {
        if field.name() == Some("file") {
            let filename = field.file_name().unwrap_or("image").to_string();
            let data = field.bytes().await.map_err(read_error)?;
            let path = save_image(&app.config.media_dir, "uploads", &data, &filename).await?;
            return Ok(json_response(&json!({"location": media_url(&path)})));
        }
    }
    Err(AppError::BadRequest("file field missing".into()))
}

async fn list(app: &Shared, req: Req) -> HandlerResult {
    let r = find_resource(req.route.param("resource"))?;
    let q = req.get("q").unwrap_or("").trim().to_string();
    let per_page = 50i64;
    let searching = !q.is_empty() && !r.search.is_empty();
    let mut where_sql = r.scope.to_string();
    if searching {
        where_sql =
            format!("{} AND ({})", r.scope, r.search.iter().map(|c| format!("{c}::text ILIKE $1")).collect::<Vec<_>>().join(" OR "));
    }
    let count_sql = format!("SELECT count(*) FROM {} t WHERE {where_sql}", r.table);
    let mut cq = sqlx::query_as::<_, (i64,)>(AssertSqlSafe(count_sql.as_str()));
    if searching {
        cq = cq.bind(crate::util::like_contains(&q));
    }
    let (count,) = cq.fetch_one(&app.db).await?;
    let page = crate::handlers::lenient_page(req.get("page"), count, per_page);
    let cols = r.columns.iter().map(|(_, e)| format!("coalesce(({e})::text, '')")).collect::<Vec<_>>().join(", ");
    let list_sql = format!(
        "SELECT t.id::int8, ARRAY[{cols}] FROM {} t WHERE {where_sql} ORDER BY {} LIMIT {per_page} OFFSET {}",
        r.table,
        r.order,
        page.offset(per_page)
    );
    let mut lq = sqlx::query_as::<_, (i64, Vec<String>)>(AssertSqlSafe(list_sql.as_str()));
    if searching {
        lq = lq.bind(crate::util::like_contains(&q));
    }
    let rows = lq.fetch_all(&app.db).await?;
    let rows: Vec<Json> = rows.into_iter().map(|(id, cells)| json!({"id": id, "cells": cells})).collect();
    let trash = if r.slug == "posts" { Some(posts::trash_count(app).await?) } else { None };
    let first = if count == 0 { 0 } else { page.offset(per_page) + 1 };
    let last = (page.offset(per_page) + per_page).min(count);
    let flash = if req.get("saved").is_some() {
        "저장했습니다."
    } else if req.get("deleted").is_some() && r.slug == "posts" {
        "휴지통으로 옮겼습니다. 휴지통에서 복구할 수 있습니다."
    } else if let Some(n) = req.get("deleted") {
        &match n.parse::<u32>() {
            Ok(n) if n > 1 => format!("{n}개를 삭제했습니다."),
            _ => "삭제했습니다.".to_string(),
        }
    } else if req.get("restored").is_some() {
        "복구했습니다."
    } else if req.get("unselected").is_some() {
        "선택한 항목이 없습니다. 삭제할 항목을 먼저 선택하세요."
    } else {
        ""
    };
    render(
        app,
        &req,
        "admin/list.html",
        json!({
            "resource": {"slug": r.slug, "title": r.title, "group": r.group, "read_only": r.read_only, "searchable": !r.search.is_empty(), "bulk": r.bulk, "note": r.note},
            "headers": r.columns.iter().map(|c| json!({"label": c.0, "class": column_class(c.0, c.1)})).collect::<Vec<_>>(),
            "rows": rows,
            "page": page,
            "pages": page_window(page.number, page.num_pages),
            "first": first,
            "last": last,
            "q": q,
            "flash": flash,
            "trash": trash,
        }),
    )
    .await
}

/// Table cell style for a list column: dates and short status words stay on
/// one line, numbers line up on the right, the rest wraps.
fn column_class(label: &str, expr: &str) -> &'static str {
    const TAGS: [&str; 6] = ["상태", "공개", "사용", "숨김", "조건", "결과"];
    if TAGS.contains(&label) {
        "c-tag"
    } else if expr.contains("to_char(") || expr.contains("_date") || expr.contains("observed_on") || label.ends_with('일') {
        "c-date"
    } else if ["번호", "사진", "게시물", "금액", "기준값", "값"].contains(&label) {
        "c-num"
    } else if ["slug", "티커", "코드", "지표"].contains(&label) {
        "c-code"
    } else {
        ""
    }
}

/// Page numbers around the current one, 0 for a gap: 1 … 4 5 [6] 7 8 … 20.
fn page_window(current: i64, total: i64) -> Vec<i64> {
    let mut out = Vec::new();
    for n in 1..=total {
        if n == 1 || n == total || (n - current).abs() <= 2 {
            out.push(n);
        } else if out.last() != Some(&0) {
            out.push(0);
        }
    }
    out
}

async fn load_options(app: &Shared, options: &Options) -> anyhow::Result<Vec<(String, String)>> {
    Ok(match options {
        Options::Fixed(list) => list.clone(),
        Options::Sql(sql) => sqlx::query_as(AssertSqlSafe(*sql)).fetch_all(&app.db).await?,
    })
}

struct Submitted {
    fields: HashMap<String, Vec<String>>,
    files: HashMap<String, Vec<(String, Vec<u8>)>>,
}

async fn read_submission(req: &mut Req) -> Result<Submitted, AppError> {
    let is_multipart =
        req.headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(|v| v.starts_with("multipart/")).unwrap_or(false);
    if !is_multipart {
        let mut fields: HashMap<String, Vec<String>> = HashMap::new();
        for (k, v) in req.form().await? {
            fields.entry(k).or_default().push(v);
        }
        return Ok(Submitted { fields, files: HashMap::new() });
    }
    let mut multipart = req.multipart().await?;
    let mut fields: HashMap<String, Vec<String>> = HashMap::new();
    let mut files: HashMap<String, Vec<(String, Vec<u8>)>> = HashMap::new();
    let read_error = |e: multer::Error| {
        tracing::warn!("admin form upload failed: {e}");
        AppError::BadRequest(crate::app::upload_error_message(&e))
    };
    while let Some(f) = multipart.next_field().await.map_err(read_error)? {
        let name = f.name().unwrap_or("").to_string();
        if let Some(filename) = f.file_name().map(String::from) {
            let data = f.bytes().await.map_err(read_error)?;
            if !data.is_empty() {
                files.entry(name).or_default().push((filename, data.to_vec()));
            }
        } else {
            let value = f.text().await.map_err(read_error)?;
            fields.entry(name).or_default().push(value);
        }
    }
    let token = fields.get("csrfmiddlewaretoken").and_then(|v| v.first()).cloned().unwrap_or_default();
    req.check_csrf(Some(&token))?;
    Ok(Submitted { fields, files })
}

fn slugify(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if (c.is_whitespace() || c == '-' || c == '_') && !out.ends_with('-') {
            out.push('-');
        } else if c.is_alphanumeric() {
            // Keep Korean and other letters, as Django's allow_unicode slugs.
            out.push(c);
        }
    }
    out.trim_matches('-').to_string()
}

async fn edit(app: &Shared, mut req: Req, user: auth::User, pk: Option<i64>) -> HandlerResult {
    let r = find_resource(req.route.param("resource"))?;
    if r.read_only {
        return Err(AppError::NotFound);
    }
    let is_post = r.slug == "posts";
    if let (true, Some(id)) = (is_post, pk) {
        if posts::is_trashed(app, id).await? {
            return Ok(redirect("/admin/posts/trash/", false));
        }
    }
    let mut values: HashMap<String, Vec<String>> = HashMap::new();
    let mut errors: Vec<String> = Vec::new();

    if req.is_post() {
        let submitted = read_submission(&mut req).await?;
        let first = |name: &str| submitted.fields.get(name).and_then(|v| v.first()).map(|s| s.trim().to_string()).unwrap_or_default();
        let mut assignments: Vec<(&str, String, &str)> = Vec::new();
        let mut multis: Vec<(&Field, Vec<String>)> = Vec::new();
        for f in &r.fields {
            match &f.kind {
                Kind::Multi(..) => {
                    let ids = submitted.fields.get(f.name).cloned().unwrap_or_default();
                    values.insert(f.name.into(), ids.clone());
                    multis.push((f, ids));
                }
                Kind::File(dir) => {
                    if let Some((filename, data)) = submitted.files.get(f.name).and_then(|v| v.first()) {
                        let now = chrono::Utc::now().with_timezone(&*crate::util::KST);
                        let safe: String = filename.chars().filter(|c| c.is_alphanumeric() || ".-_".contains(*c)).collect();
                        let relative =
                            format!("{dir}/{}/{}_{}", now.format("%Y/%m"), &uuid::Uuid::new_v4().simple().to_string()[..8], safe);
                        let full = app.config.media_dir.join(&relative);
                        if let Some(parent) = full.parent() {
                            tokio::fs::create_dir_all(parent).await?;
                        }
                        tokio::fs::write(&full, data).await?;
                        assignments.push((f.name, relative, "text"));
                    } else if first(&format!("{}__clear", f.name)) == "on" {
                        assignments.push((f.name, String::new(), "text"));
                    }
                }
                Kind::Bool => {
                    let on = submitted.fields.contains_key(f.name);
                    values.insert(f.name.into(), vec![on.to_string()]);
                    assignments.push((f.name, on.to_string(), "boolean"));
                }
                _ => {
                    let mut value = first(f.name);
                    if matches!(f.kind, Kind::Html) {
                        value = submitted.fields.get(f.name).and_then(|v| v.first()).cloned().unwrap_or_default();
                    }
                    if let Kind::Slug(_) = f.kind {
                        if value.is_empty() {
                            value = slugify(&first("title"));
                        }
                        if value.chars().any(|c| !(c.is_alphanumeric() || c == '-' || c == '_')) {
                            errors.push(format!("{}: 문자, 숫자, -, _ 만 쓸 수 있습니다.", f.label));
                        }
                    }
                    let max = match f.kind {
                        Kind::Text(n) | Kind::Slug(n) => n,
                        _ => usize::MAX,
                    };
                    if value.chars().count() > max {
                        errors.push(format!("{}: {max}자 이하로 입력하세요.", f.label));
                    }
                    if f.required && value.is_empty() {
                        errors.push(format!("{}: 필수 항목입니다.", f.label));
                    }
                    values.insert(f.name.into(), vec![value.clone()]);
                    assignments.push((f.name, value, f.cast));
                }
            }
        }

        // New gallery photos are checked before anything is written, so a
        // bad file is reported on the form instead of failing the save.
        if r.photos {
            for (filename, data) in submitted.files.get("new_images").map(Vec::as_slice).unwrap_or_default() {
                if let Err(msg) = check_image(data, filename) {
                    errors.push(msg);
                }
            }
        }

        if errors.is_empty() {
            let user_id = user.id.to_string();
            let mut tx = app.db.begin().await?;
            // The post as it was, for its history.
            let revision = match pk {
                Some(id) if is_post => Some(posts::snapshot(&mut tx, id).await?.ok_or(AppError::NotFound)?),
                _ => None,
            };
            let mut binds: Vec<Option<String>> = Vec::new();
            let mut cols: Vec<String> = Vec::new();
            let mut exprs: Vec<String> = Vec::new();
            for (name, value, cast) in &assignments {
                // Empty optional text stays '' (Django blank=True); other
                // empty values become NULL.
                let not_null_text =
                    *cast == "text" && r.fields.iter().any(|f| f.name == *name && !matches!(f.kind, Kind::File(_) | Kind::Select(_)));
                binds.push(if value.is_empty() && !not_null_text { None } else { Some(value.clone()) });
                cols.push(format!("\"{name}\""));
                exprs.push(format!("${}::text::{cast}", binds.len()));
            }
            let extra = if pk.is_none() { &r.on_insert } else { &r.on_update };
            for (col, expr) in extra {
                cols.push(format!("\"{col}\""));
                exprs.push(if *expr == "$USER" { format!("{user_id}") } else { expr.to_string() });
            }
            let sql = match pk {
                None => format!("INSERT INTO {} ({}) VALUES ({}) RETURNING id::int8", r.table, cols.join(", "), exprs.join(", ")),
                Some(id) => {
                    let sets: Vec<String> = cols.iter().zip(&exprs).map(|(c, e)| format!("{c} = {e}")).collect();
                    format!("UPDATE {} SET {} WHERE id = {id} RETURNING id::int8", r.table, sets.join(", "))
                }
            };
            let mut q = sqlx::query_as::<_, (i64,)>(AssertSqlSafe(sql.as_str()));
            for b in &binds {
                q = q.bind(b);
            }
            match q.fetch_optional(&mut *tx).await {
                Ok(Some((id,))) => {
                    for (f, ids) in &multis {
                        if let Kind::Multi(through, own, other, _) = &f.kind {
                            sqlx::query(AssertSqlSafe(format!("DELETE FROM {through} WHERE {own} = $1")))
                                .bind(id)
                                .execute(&mut *tx)
                                .await?;
                            for other_id in ids.iter().filter_map(|s| s.parse::<i64>().ok()) {
                                sqlx::query(AssertSqlSafe(format!(
                                    "INSERT INTO {through} ({own}, {other}) VALUES ($1, $2) ON CONFLICT DO NOTHING"
                                )))
                                .bind(id)
                                .bind(other_id)
                                .execute(&mut *tx)
                                .await?;
                            }
                        }
                    }
                    let removed = if r.photos { save_photos(app, &mut tx, id, &submitted).await? } else { Vec::new() };
                    let changed = match revision {
                        Some(revision) => posts::keep_if_changed(&mut tx, id, revision).await?,
                        None => true,
                    };
                    if changed {
                        tx.commit().await?;
                    } else {
                        tx.rollback().await?;
                    }
                    remove_photo_files(&app.db, &app.config.media_dir, removed).await;
                    let target = if first("_continue") == "1" {
                        format!("/admin/{}/{id}/change/?saved=1", r.slug)
                    } else {
                        format!("/admin/{}/?saved=1", r.slug)
                    };
                    return Ok(redirect(&target, false));
                }
                Ok(None) => return Err(AppError::NotFound),
                Err(sqlx::Error::Database(db)) => {
                    let _ = tx.rollback().await;
                    errors.push(match db.code().as_deref() {
                        Some("23505") if is_post => {
                            "제목이나 slug가 같은 글이 이미 있습니다. 휴지통에 있는 글과도 겹칠 수 없습니다.".to_string()
                        }
                        Some("23505") => "같은 값이 이미 있습니다 (중복 불가 항목).".to_string(),
                        _ => format!("저장하지 못했습니다: {}", db.message()),
                    });
                }
                Err(e) => return Err(e.into()),
            }
        }
    } else if let Some(id) = pk {
        let scalar: Vec<&Field> = r.fields.iter().filter(|f| !matches!(f.kind, Kind::Multi(..))).collect();
        let cols = scalar.iter().map(|f| format!("coalesce(\"{}\"::text, '')", f.name)).collect::<Vec<_>>().join(", ");
        let sql = format!("SELECT ARRAY[{cols}] FROM {} WHERE id = $1", r.table);
        let (row,): (Vec<String>,) =
            sqlx::query_as(AssertSqlSafe(sql.as_str())).bind(id).fetch_optional(&app.db).await?.ok_or(AppError::NotFound)?;
        for (f, v) in scalar.iter().zip(row) {
            values.insert(f.name.into(), vec![v]);
        }
        for f in r.fields.iter() {
            if let Kind::Multi(through, own, other, _) = &f.kind {
                let ids: Vec<(String,)> =
                    sqlx::query_as(AssertSqlSafe(format!("SELECT {other}::int8::text FROM {through} WHERE {own} = $1")))
                        .bind(id)
                        .fetch_all(&app.db)
                        .await?;
                values.insert(f.name.into(), ids.into_iter().map(|r| r.0).collect());
            }
        }
    } else {
        // Defaults for a new row.
        for f in &r.fields {
            match (&f.kind, f.name) {
                (Kind::Bool, "is_active" | "is_public") => {
                    values.insert(f.name.into(), vec!["true".into()]);
                }
                (Kind::Select(_), "author_id") => {
                    values.insert(f.name.into(), vec![user.id.to_string()]);
                }
                (Kind::Select(_), "status") => {
                    values.insert(f.name.into(), vec!["1".into()]);
                }
                _ => {}
            }
        }
    }

    let mut form_fields = Vec::new();
    for f in &r.fields {
        let kind = match &f.kind {
            Kind::Text(_) | Kind::Slug(_) => "text",
            Kind::Textarea => "textarea",
            Kind::Html => "html",
            Kind::Decimal => "decimal",
            Kind::Date => "date",
            Kind::Bool => "bool",
            Kind::Select(_) => "select",
            Kind::Multi(..) => "multi",
            Kind::File(_) => "file",
        };
        let options = match &f.kind {
            Kind::Select(o) | Kind::Multi(_, _, _, o) => load_options(app, o).await?,
            _ => Vec::new(),
        };
        let current = values.get(f.name).cloned().unwrap_or_default();
        let file_url = match (&f.kind, current.first()) {
            (Kind::File(_), Some(p)) if !p.is_empty() => Some(media_url(p)),
            _ => None,
        };
        form_fields.push(json!({
            "name": f.name, "label": f.label, "kind": kind, "required": f.required, "help": f.help,
            "value": current.first().cloned().unwrap_or_default(),
            "values": current,
            "options": options.into_iter().map(|(v, l)| json!({"value": v, "label": l})).collect::<Vec<_>>(),
            "max": match f.kind { Kind::Text(n) | Kind::Slug(n) => n, _ => 0 },
            "file_url": file_url,
        }));
    }

    let mut photos: Vec<Json> = Vec::new();
    if let (true, Some(id)) = (r.photos, pk) {
        let rows: Vec<(i64, String, i32, Option<chrono::NaiveDate>)> = sqlx::query_as(
            r#"SELECT id::int8, image, "order", taken_date FROM gallery_photo WHERE post_id = $1 ORDER BY "order", created_at, id"#,
        )
        .bind(id)
        .fetch_all(&app.db)
        .await?;
        photos = rows
            .into_iter()
            .map(|(pid, image, order, taken)| json!({"id": pid, "url": media_url(&image), "thumb": crate::thumbs::url_or_original(&app.config.media_dir, &image, crate::thumbs::SMALL), "order": order, "taken_date": taken.map(|d| d.to_string()).unwrap_or_default()}))
            .collect();
    }
    // Drafts open only for admins (blog::detail), as a preview.
    let status: Option<(i32,)> = match pk {
        Some(id) if is_post => sqlx::query_as("SELECT status::int4 FROM blog_post WHERE id = $1").bind(id).fetch_optional(&app.db).await?,
        _ => None,
    };
    let preview = status.is_some_and(|s| s.0 != posts::PUBLISHED);
    let versions: Option<(i64,)> = match pk {
        Some(id) if is_post => {
            Some(sqlx::query_as("SELECT count(*) FROM blog_post_revision WHERE post_id = $1").bind(id).fetch_one(&app.db).await?)
        }
        _ => None,
    };
    let public_url = match (r.public_url, pk) {
        (Some(pattern), Some(id)) => {
            let mut url = pattern.replace("{id}", &id.to_string());
            for key in ["slug", "ticker"] {
                if let Some(v) = values.get(key).and_then(|v| v.first()) {
                    url = url.replace(&format!("{{{key}}}"), &crate::routes::encode_path(v));
                }
            }
            Some(url)
        }
        _ => None,
    };
    render(
        app,
        &req,
        "admin/form.html",
        json!({
            "resource": {"slug": r.slug, "title": r.title, "group": r.group, "photos": r.photos},
            "has_html": r.fields.iter().any(|f| matches!(f.kind, Kind::Html)),
            "pk": pk,
            "fields": form_fields,
            "errors": errors,
            "photos": photos,
            "public_url": public_url,
            "preview": preview,
            "versions": versions.map(|v| v.0),
            "reverted": req.get("reverted").is_some(),
            "saved": req.get("saved").is_some(),
        }),
    )
    .await
}

async fn save_photos(
    app: &Shared,
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    post_id: i64,
    submitted: &Submitted,
) -> Result<Vec<String>, AppError> {
    let delete: Vec<i64> =
        submitted.fields.get("delete_photo").map(|v| v.iter().filter_map(|s| s.parse().ok()).collect()).unwrap_or_default();
    // The files go once the transaction commits (see the caller).
    let removed: Vec<(String,)> = sqlx::query_as("DELETE FROM gallery_photo WHERE id = ANY($1) AND post_id = $2 RETURNING image")
        .bind(&delete)
        .bind(post_id)
        .fetch_all(&mut **tx)
        .await?;
    for (key, values) in &submitted.fields {
        if let Some(pid) = key.strip_prefix("order_").and_then(|s| s.parse::<i64>().ok()) {
            if let Some(order) = values.first().and_then(|v| v.trim().parse::<i32>().ok()).filter(|o| *o >= 0) {
                sqlx::query(r#"UPDATE gallery_photo SET "order" = $1 WHERE id = $2 AND post_id = $3"#)
                    .bind(order)
                    .bind(pid)
                    .bind(post_id)
                    .execute(&mut **tx)
                    .await?;
            }
        }
    }
    let taken = submitted
        .fields
        .get("new_taken_date")
        .and_then(|v| v.first())
        .and_then(|s| chrono::NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok());
    let (max_order,): (Option<i32>,) =
        sqlx::query_as(r#"SELECT max("order") FROM gallery_photo WHERE post_id = $1"#).bind(post_id).fetch_one(&mut **tx).await?;
    let mut order = max_order.map(|o| o + 1).unwrap_or(0);
    let mut stored = Vec::new();
    for (filename, data) in submitted.files.get("new_images").cloned().unwrap_or_default() {
        let path = save_image(&app.config.media_dir, "gallery", &data, &filename).await?;
        stored.push(path.clone());
        sqlx::query(r#"INSERT INTO gallery_photo (post_id, image, "order", taken_date, created_at) VALUES ($1, $2, $3, $4, now())"#)
            .bind(post_id)
            .bind(&path)
            .bind(order)
            .bind(taken)
            .execute(&mut **tx)
            .await?;
        order += 1;
    }
    crate::thumbs::spawn(app.config.media_dir.clone(), stored);
    Ok(removed.into_iter().map(|r| r.0).collect())
}

/// What `before_delete` also removes, in words for the confirm page.
fn cascade_text(slug: &str) -> &'static str {
    match slug {
        "categories" => "글과의 분류 연결이 지워집니다. 글 자체는 남습니다.",
        "galleries" => "이 앨범의 사진 게시물은 남고, 앨범 없음으로 바뀝니다.",
        "gallery-posts" => "사진 파일, 태그 연결, 좋아요, 댓글도 함께 지워집니다.",
        "tags" => "게시물과의 태그 연결이 지워집니다. 게시물은 남습니다.",
        "etfs" => "이 ETF의 배당 기록도 함께 지워집니다.",
        "currencies" => "이 통화로 적은 배당 기록도 함께 지워집니다.",
        "macro-rules" => "이 규칙의 알림 발송 기록도 함께 지워집니다.",
        _ => "",
    }
}

async fn delete(app: &Shared, mut req: Req) -> HandlerResult {
    let r = find_resource(req.route.param("resource"))?;
    if r.read_only {
        return Err(AppError::NotFound);
    }
    let pk: i64 = req.route.param("pk").parse().map_err(|_| AppError::NotFound)?;
    let label_expr = r.columns.first().map(|c| c.1).unwrap_or("t.id::text");
    let label: (String,) =
        sqlx::query_as(AssertSqlSafe(format!("SELECT coalesce(({label_expr})::text, '') FROM {} t WHERE t.id = $1", r.table)))
            .bind(pk)
            .fetch_optional(&app.db)
            .await?
            .ok_or(AppError::NotFound)?;
    if r.slug == "posts" && posts::is_trashed(app, pk).await? {
        return Ok(redirect("/admin/posts/trash/", false));
    }
    if req.is_post() {
        req.form().await?;
        if r.slug == "posts" {
            posts::move_to_trash(app, pk).await?;
            return Ok(redirect("/admin/posts/?deleted=1", false));
        }
        let mut tx = app.db.begin().await?;
        // A photo post's files go with it, once the rows are gone.
        let photo_files: Vec<(String,)> = if r.photos {
            sqlx::query_as("SELECT image FROM gallery_photo WHERE post_id = $1").bind(pk).fetch_all(&mut *tx).await?
        } else {
            Vec::new()
        };
        for stmt in &r.before_delete {
            sqlx::query(*stmt).bind(pk).execute(&mut *tx).await?;
        }
        sqlx::query(AssertSqlSafe(format!("DELETE FROM {} WHERE id = $1", r.table))).bind(pk).execute(&mut *tx).await?;
        tx.commit().await?;
        remove_photo_files(&app.db, &app.config.media_dir, photo_files.into_iter().map(|r| r.0).collect()).await;
        return Ok(redirect(&format!("/admin/{}/?deleted=1", r.slug), false));
    }
    render(
        app,
        &req,
        "admin/delete.html",
        json!({
            "resource": {"slug": r.slug, "title": r.title, "group": r.group},
            "pk": pk,
            "label": label.0,
            "cascade": cascade_text(r.slug),
        }),
    )
    .await
}

/// Delete the rows ticked on a list: first a page naming them, then, with
/// `confirm` set, the deletion. The search stays on the way back.
async fn bulk_delete(app: &Shared, mut req: Req) -> HandlerResult {
    let r = find_resource(req.route.param("resource"))?;
    if !r.bulk {
        return Err(AppError::NotFound);
    }
    if !req.is_post() {
        return Ok(redirect(&format!("/admin/{}/", r.slug), false));
    }
    let form = req.form().await?;
    let get = |k: &str| form.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str()).unwrap_or("");
    let ids: Vec<i64> = form.iter().filter(|(k, _)| k == "id").filter_map(|(_, v)| v.parse().ok()).collect();
    let q = get("q");
    let back = |result: &str| {
        let query = if q.is_empty() { String::new() } else { format!("&{}", serde_urlencoded::to_string([("q", q)]).unwrap_or_default()) };
        redirect(&format!("/admin/{}/?{result}{query}", r.slug), false)
    };
    if ids.is_empty() {
        return Ok(back("unselected=1"));
    }
    if !get("confirm").is_empty() {
        let deleted = sqlx::query(AssertSqlSafe(format!("DELETE FROM {} t WHERE t.id = ANY($1) AND {}", r.table, r.scope)))
            .bind(&ids)
            .execute(&app.db)
            .await?
            .rows_affected();
        return Ok(back(&format!("deleted={deleted}")));
    }
    let cols = r.columns.iter().map(|(_, e)| format!("coalesce(({e})::text, '')")).collect::<Vec<_>>().join(", ");
    let rows: Vec<(i64, Vec<String>)> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT t.id::int8, ARRAY[{cols}] FROM {} t WHERE t.id = ANY($1) AND {} ORDER BY {}",
        r.table, r.scope, r.order
    )))
    .bind(&ids)
    .fetch_all(&app.db)
    .await?;
    if rows.is_empty() {
        return Ok(back("unselected=1"));
    }
    render(
        app,
        &req,
        "admin/bulk_delete.html",
        json!({
            "resource": {"slug": r.slug, "title": r.title, "group": r.group},
            "headers": r.columns.iter().map(|c| json!({"label": c.0, "class": column_class(c.0, c.1)})).collect::<Vec<_>>(),
            "rows": rows.into_iter().map(|(id, cells)| json!({"id": id, "cells": cells})).collect::<Vec<_>>(),
            "q": q,
        }),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bulk_deletion_only_where_rows_stand_alone() {
        for r in resources().iter().filter(|r| r.bulk) {
            assert!(r.before_delete.is_empty() && !r.photos && !r.read_only, "{}", r.slug);
        }
    }

    #[test]
    fn slugs() {
        assert_eq!(slugify("Hello World 2026!"), "hello-world-2026");
        assert_eq!(slugify("라즈베리파이 설치기"), "라즈베리파이-설치기");
    }

    #[test]
    fn list_helpers() {
        assert_eq!(page_window(1, 1), [1]);
        assert_eq!(page_window(1, 7), [1, 2, 3, 0, 7]);
        assert_eq!(page_window(6, 20), [1, 0, 4, 5, 6, 7, 8, 0, 20]);
        assert_eq!(column_class("상태", "CASE t.status WHEN 1 THEN '공개' ELSE '임시저장' END"), "c-tag");
        assert_eq!(column_class("작성", "to_char(t.created_on AT TIME ZONE 'Asia/Seoul', 'YYYY-MM-DD HH24:MI')"), "c-date");
        assert_eq!(column_class("제목", "t.title"), "");
    }

    #[test]
    fn next_must_be_local() {
        assert_eq!(safe_next("//evil.com"), "/admin/");
        assert_eq!(safe_next("https://evil.com"), "/admin/");
        assert_eq!(safe_next("/gallery/upload/"), "/gallery/upload/");
    }
}

use sqlx::AssertSqlSafe;
use std::path::Path;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;

use crate::app::{AppError, HandlerResult, Req, Shared, json as json_response, redirect, render};
use crate::handlers::{PageInfo, lenient_page};
use crate::util::kst;

const PER_PAGE: i64 = 18;

pub fn media_url(path: &str) -> String {
    format!("/media/{}", crate::routes::encode_path(path))
}

#[derive(Serialize)]
pub struct PhotoView {
    pub id: i64,
    pub url: String,
    pub taken_date: Option<String>,
}

#[derive(Serialize)]
pub struct PostCard {
    pub pk: i64,
    pub caption: String,
    pub thumbnail: Option<PhotoView>,
}

async fn photos_for(db: &PgPool, post_ids: &[i64]) -> anyhow::Result<Vec<(i64, PhotoView)>> {
    let rows: Vec<(i64, i64, String, Option<NaiveDate>)> = sqlx::query_as(
        r#"SELECT post_id::int8, id::int8, image, taken_date FROM gallery_photo
           WHERE post_id = ANY($1) ORDER BY "order", created_at, id"#,
    )
    .bind(post_ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(post, id, image, taken)| (post, PhotoView { id, url: media_url(&image), taken_date: taken.map(|d| d.to_string()) }))
        .collect())
}

async fn tags_for(db: &PgPool, post_ids: &[i64]) -> anyhow::Result<Vec<(i64, String)>> {
    Ok(sqlx::query_as(
        "SELECT pt.post_id::int8, t.name FROM gallery_post_tags pt JOIN gallery_tag t ON t.id = pt.tag_id
         WHERE pt.post_id = ANY($1) ORDER BY t.name",
    )
    .bind(post_ids)
    .fetch_all(db)
    .await?)
}

/// Cards for a filtered list of public posts. `filter` is an SQL condition
/// on `p` with `$1` bound to `arg`.
async fn post_cards(db: &PgPool, filter: &str, arg: Option<&str>, page_raw: Option<&str>) -> anyhow::Result<(Vec<PostCard>, PageInfo)> {
    let count_sql = format!("SELECT count(*) FROM gallery_post p WHERE p.is_public AND {filter}");
    let mut count_q = sqlx::query_as::<_, (i64,)>(AssertSqlSafe(count_sql.as_str()));
    if let Some(a) = arg {
        count_q = count_q.bind(a);
    }
    let (count,) = count_q.fetch_one(db).await?;
    let page = lenient_page(page_raw, count, PER_PAGE);
    let list_sql = format!(
        "SELECT p.id::int8, p.caption FROM gallery_post p WHERE p.is_public AND {filter}
         ORDER BY p.created_at DESC, p.id DESC LIMIT {PER_PAGE} OFFSET {}",
        page.offset(PER_PAGE)
    );
    let mut list_q = sqlx::query_as::<_, (i64, String)>(AssertSqlSafe(list_sql.as_str()));
    if let Some(a) = arg {
        list_q = list_q.bind(a);
    }
    let rows = list_q.fetch_all(db).await?;
    let ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
    let mut photos = photos_for(db, &ids).await?;
    let cards = rows
        .into_iter()
        .map(|(pk, caption)| {
            let thumbnail = photos.iter().position(|(post, _)| *post == pk).map(|i| photos.remove(i).1);
            PostCard { pk, caption, thumbnail }
        })
        .collect();
    Ok((cards, page))
}

pub async fn index(app: &Shared, req: Req) -> HandlerResult {
    let (posts, page) = post_cards(&app.db, "TRUE", None, req.get("page")).await?;
    render(app, &req, "gallery_index.html", json!({"posts": page, "post_list": posts})).await
}

pub async fn album(app: &Shared, req: Req) -> HandlerResult {
    let slug = req.route.param("slug").to_string();
    let gallery: (i64, String, String) = sqlx::query_as("SELECT id::int8, title, description FROM gallery_gallery WHERE slug = $1")
        .bind(&slug)
        .fetch_optional(&app.db)
        .await?
        .ok_or(AppError::NotFound)?;
    let filter = "p.gallery_id = $1::int8";
    let id = gallery.0.to_string();
    let (posts, page) = post_cards(&app.db, filter, Some(&id), req.get("page")).await?;
    render(
        app,
        &req,
        "gallery_detail.html",
        json!({
            "gallery": {"title": gallery.1, "description": gallery.2, "slug": slug},
            "posts": page,
            "post_list": posts,
        }),
    )
    .await
}

pub async fn tagged(app: &Shared, req: Req) -> HandlerResult {
    let name = req.route.param("name").to_string();
    let exists: Option<(i64,)> =
        sqlx::query_as("SELECT id::int8 FROM gallery_tag WHERE name = $1").bind(&name).fetch_optional(&app.db).await?;
    if exists.is_none() {
        return Err(AppError::NotFound);
    }
    let filter =
        "EXISTS (SELECT 1 FROM gallery_post_tags pt JOIN gallery_tag t ON t.id = pt.tag_id WHERE pt.post_id = p.id AND t.name = $1)";
    let (posts, page) = post_cards(&app.db, filter, Some(&name), req.get("page")).await?;
    render(app, &req, "tagged_photos.html", json!({"tag": {"name": name}, "posts": page, "post_list": posts})).await
}

#[derive(sqlx::FromRow)]
struct PostRow {
    id: i64,
    caption: String,
    is_public: bool,
    created_at: DateTime<Utc>,
    username: Option<String>,
}

pub async fn post_detail(app: &Shared, mut req: Req) -> HandlerResult {
    let pk: i64 = req.route.param("pk").parse().map_err(|_| AppError::NotFound)?;
    let post: PostRow = sqlx::query_as(
        "SELECT p.id::int8 AS id, p.caption, p.is_public, p.created_at, u.username
         FROM gallery_post p LEFT JOIN auth_user u ON u.id = p.uploaded_by_id WHERE p.id = $1",
    )
    .bind(pk)
    .fetch_optional(&app.db)
    .await?
    .ok_or(AppError::NotFound)?;
    let is_staff = req.user.as_ref().map(|u| u.is_staff).unwrap_or(false);
    if !post.is_public && !is_staff {
        return Err(AppError::NotFound);
    }

    // Signed-in users can comment (the form on the page posts here).
    if req.is_post() {
        let user = req.user.clone().ok_or(AppError::Forbidden("로그인이 필요합니다.".into()))?;
        let form = req.form().await?;
        let text = form.iter().find(|(k, _)| k == "text").map(|(_, v)| v.trim().to_string()).unwrap_or_default();
        if !text.is_empty() {
            sqlx::query("INSERT INTO gallery_comment (post_id, user_id, text, created_at, is_removed) VALUES ($1, $2, $3, now(), false)")
                .bind(pk)
                .bind(user.id as i32)
                .bind(&text)
                .execute(&app.db)
                .await?;
        }
        return Ok(redirect(&format!("/gallery/post/{pk}/"), false));
    }

    let photos: Vec<PhotoView> = photos_for(&app.db, &[pk]).await?.into_iter().map(|p| p.1).collect();
    let tags: Vec<String> = tags_for(&app.db, &[pk]).await?.into_iter().map(|t| t.1).collect();
    let (likes_count,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM gallery_post_likes WHERE post_id = $1").bind(pk).fetch_one(&app.db).await?;
    let liked = match &req.user {
        Some(u) => {
            sqlx::query_as::<_, (i64,)>("SELECT count(*) FROM gallery_post_likes WHERE post_id = $1 AND user_id = $2")
                .bind(pk)
                .bind(u.id as i32)
                .fetch_one(&app.db)
                .await?
                .0
                > 0
        }
        None => false,
    };

    if req.is_ajax() {
        return Ok(json_response(&json!({
            "id": post.id,
            "photos": photos.iter().map(|p| json!({"src": p.url, "taken_date": p.taken_date})).collect::<Vec<_>>(),
            "caption": post.caption,
            "uploaded_by": post.username,
            "likes_count": likes_count,
            "tags": tags,
        })));
    }

    let comments: Vec<(String, DateTime<Utc>, Option<String>)> = sqlx::query_as(
        "SELECT c.text, c.created_at, u.username FROM gallery_comment c LEFT JOIN auth_user u ON u.id = c.user_id
         WHERE c.post_id = $1 AND NOT c.is_removed ORDER BY c.created_at, c.id",
    )
    .bind(pk)
    .fetch_all(&app.db)
    .await?;
    let comments: Vec<_> = comments
        .into_iter()
        .map(|(text, created_at, username)| json!({"text": text, "created_at": kst(&created_at), "username": username}))
        .collect();
    render(
        app,
        &req,
        "post_detail.html",
        json!({
            "post": {
                "pk": post.id,
                "caption": post.caption,
                "created_at": kst(&post.created_at),
                "username": post.username,
                "photos": photos,
                "tags": tags,
                "likes_count": likes_count,
                "liked_by_user": liked,
            },
            "comments": comments,
        }),
    )
    .await
}

pub async fn post_like(app: &Shared, req: Req) -> HandlerResult {
    let Some(user) = req.user.clone() else {
        return Ok(redirect(&format!("/admin/login/?next={}", crate::routes::encode_path(&req.full_path())), false));
    };
    if !req.is_post() {
        return Err(AppError::BadRequest("POST required".into()));
    }
    req.check_csrf(None)?;
    let pk: i64 = req.route.param("pk").parse().map_err(|_| AppError::NotFound)?;
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id::int8 FROM gallery_post WHERE id = $1").bind(pk).fetch_optional(&app.db).await?;
    if exists.is_none() {
        return Err(AppError::NotFound);
    }
    let removed = sqlx::query("DELETE FROM gallery_post_likes WHERE post_id = $1 AND user_id = $2")
        .bind(pk)
        .bind(user.id as i32)
        .execute(&app.db)
        .await?
        .rows_affected();
    let status = if removed > 0 {
        "unliked"
    } else {
        sqlx::query("INSERT INTO gallery_post_likes (post_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(pk)
            .bind(user.id as i32)
            .execute(&app.db)
            .await?;
        "liked"
    };
    let (likes_count,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM gallery_post_likes WHERE post_id = $1").bind(pk).fetch_one(&app.db).await?;
    Ok(json_response(&json!({"status": status, "likes_count": likes_count})))
}

/// Latest public photos as JSON (the old DRF endpoint, now working).
pub async fn api_photos(app: &Shared, req: Req) -> HandlerResult {
    let rows: Vec<(i64, i64, String, Option<NaiveDate>, String, Option<String>)> = sqlx::query_as(
        "SELECT ph.id::int8, p.id::int8, ph.image, ph.taken_date, p.caption, u.username
         FROM gallery_photo ph JOIN gallery_post p ON p.id = ph.post_id LEFT JOIN auth_user u ON u.id = p.uploaded_by_id
         WHERE p.is_public ORDER BY ph.created_at DESC, ph.id DESC LIMIT 200",
    )
    .fetch_all(&app.db)
    .await?;
    let post_ids: Vec<i64> = rows.iter().map(|r| r.1).collect();
    let tags = tags_for(&app.db, &post_ids).await?;
    let likes: Vec<(i64, i64)> =
        sqlx::query_as("SELECT post_id::int8, count(*) FROM gallery_post_likes WHERE post_id = ANY($1) GROUP BY post_id")
            .bind(&post_ids)
            .fetch_all(&app.db)
            .await?;
    let site = &app.config.site_url;
    let _ = &req;
    let data: Vec<_> = rows
        .into_iter()
        .map(|(id, post_id, image, taken, caption, username)| {
            json!({
                "id": id,
                "src": format!("{site}{}", media_url(&image)),
                "caption": caption,
                "taken_date": taken.map(|d| d.to_string()),
                "uploaded_by": username,
                "likes_count": likes.iter().find(|l| l.0 == post_id).map(|l| l.1).unwrap_or(0),
                "tags": tags.iter().filter(|t| t.0 == post_id).map(|t| t.1.clone()).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(json_response(&data))
}

/// Validate an uploaded image and store it under media/<dir>/YYYY/MM/<uuid>.<ext>.
/// Returns the path relative to the media root.
pub async fn save_image(media_root: &Path, dir: &str, bytes: &[u8], filename: &str) -> Result<String, AppError> {
    let format = image::guess_format(bytes).map_err(|_| AppError::BadRequest(format!("{filename}: 이미지 파일이 아닙니다.")))?;
    let reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    reader.into_dimensions().map_err(|_| AppError::BadRequest(format!("{filename}: 손상된 이미지입니다.")))?;
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .filter(|e| ["jpg", "jpeg", "png", "gif", "webp", "bmp"].contains(&e.as_str()))
        .unwrap_or_else(|| format.extensions_str().first().copied().unwrap_or("bin").to_string());
    let now = Utc::now().with_timezone(&*crate::util::KST);
    let relative = format!("{dir}/{}/{}.{ext}", now.format("%Y/%m"), uuid::Uuid::new_v4().simple());
    let full = media_root.join(&relative);
    if let Some(parent) = full.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&full, bytes).await?;
    Ok(relative)
}

/// Photo upload for signed-in users (several images in one post).
pub async fn upload(app: &Shared, mut req: Req) -> HandlerResult {
    let Some(user) = req.user.clone() else {
        return Ok(redirect(&format!("/admin/login/?next={}", crate::routes::encode_path(&req.full_path())), false));
    };
    let galleries: Vec<(i64, String)> =
        sqlx::query_as("SELECT id::int8, title FROM gallery_gallery ORDER BY created_at DESC, id DESC").fetch_all(&app.db).await?;
    let mut errors: Vec<String> = Vec::new();
    let mut values = json!({"caption": "", "tags_text": "", "taken_date": "", "gallery": "", "is_public": true});

    if req.is_post() {
        let mut multipart = req.multipart().await?;
        let mut token = String::new();
        let mut fields: Vec<(String, String)> = Vec::new();
        let mut images: Vec<(String, Vec<u8>)> = Vec::new();
        while let Ok(Some(field)) = multipart.next_field().await {
            let name = field.name().unwrap_or("").to_string();
            if name == "images" {
                let filename = field.file_name().unwrap_or("image").to_string();
                let data = field.bytes().await.map_err(|_| AppError::BadRequest("upload failed".into()))?;
                if !data.is_empty() {
                    images.push((filename, data.to_vec()));
                }
            } else {
                let value = field.text().await.unwrap_or_default();
                if name == "csrfmiddlewaretoken" {
                    token = value;
                } else {
                    fields.push((name, value));
                }
            }
        }
        req.check_csrf(Some(&token))?;
        let get = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
        let caption = get("caption");
        let tags_text = get("tags_text");
        let taken_date = get("taken_date");
        let gallery = get("gallery");
        let is_public = fields.iter().any(|(n, _)| n == "is_public");
        values = json!({"caption": caption, "tags_text": tags_text, "taken_date": taken_date, "gallery": gallery, "is_public": is_public});

        if images.is_empty() {
            errors.push("이미지를 한 장 이상 선택하세요.".into());
        }
        let taken: Option<NaiveDate> = if taken_date.is_empty() {
            None
        } else {
            match NaiveDate::parse_from_str(&taken_date, "%Y-%m-%d") {
                Ok(d) => Some(d),
                Err(_) => {
                    errors.push("촬영일 형식이 올바르지 않습니다 (YYYY-MM-DD).".into());
                    None
                }
            }
        };
        let gallery_id: Option<i64> = if gallery.is_empty() { None } else { gallery.parse().ok() };
        if errors.is_empty() {
            let mut stored = Vec::new();
            for (filename, data) in &images {
                match save_image(&app.config.media_dir, "gallery", data, filename).await {
                    Ok(path) => stored.push(path),
                    Err(AppError::BadRequest(msg)) => errors.push(msg),
                    Err(e) => return Err(e),
                }
            }
            if errors.is_empty() {
                let mut tx = app.db.begin().await?;
                let (post_id,): (i64,) = sqlx::query_as(
                    "INSERT INTO gallery_post (gallery_id, caption, uploaded_by_id, is_public, created_at, updated_at)
                     VALUES ($1, $2, $3, $4, now(), now()) RETURNING id::int8",
                )
                .bind(gallery_id)
                .bind(&caption)
                .bind(user.id as i32)
                .bind(is_public)
                .fetch_one(&mut *tx)
                .await?;
                for name in tags_text.split(',').map(str::trim).filter(|t| !t.is_empty()) {
                    let (tag_id,): (i64,) = sqlx::query_as(
                        "INSERT INTO gallery_tag (name) VALUES ($1) ON CONFLICT (name) DO UPDATE SET name = EXCLUDED.name RETURNING id::int8",
                    )
                    .bind(name.chars().take(50).collect::<String>())
                    .fetch_one(&mut *tx)
                    .await?;
                    sqlx::query("INSERT INTO gallery_post_tags (post_id, tag_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
                        .bind(post_id)
                        .bind(tag_id)
                        .execute(&mut *tx)
                        .await?;
                }
                for (idx, path) in stored.iter().enumerate() {
                    sqlx::query(
                        r#"INSERT INTO gallery_photo (post_id, image, "order", taken_date, created_at) VALUES ($1, $2, $3, $4, now())"#,
                    )
                    .bind(post_id)
                    .bind(path)
                    .bind(idx as i32)
                    .bind(taken)
                    .execute(&mut *tx)
                    .await?;
                }
                tx.commit().await?;
                return Ok(redirect(&format!("/gallery/post/{post_id}/"), false));
            }
        }
    }

    let galleries: Vec<_> = galleries.into_iter().map(|(id, title)| json!({"id": id, "title": title})).collect();
    render(app, &req, "photo_upload.html", json!({"galleries": galleries, "errors": errors, "values": values})).await
}

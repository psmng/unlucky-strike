use sqlx::AssertSqlSafe;
use std::path::Path;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;

use axum::http::StatusCode;
use axum::response::IntoResponse;

use crate::app::{AppError, HandlerResult, Req, Shared, json as json_response, redirect, render};
use crate::handlers::{PageInfo, lenient_page};
use crate::jobs::notices;
use crate::util::kst;

const PER_PAGE: i64 = 18;

pub fn media_url(path: &str) -> String {
    format!("/media/{}", crate::routes::encode_path(path))
}

#[derive(Serialize)]
pub struct PhotoView {
    pub id: i64,
    /// The original file (download).
    pub url: String,
    /// 640 px copy for grids, 1440 px copy for the viewer (the original
    /// until the copy is made, see `thumbs`).
    pub thumb: String,
    pub large: String,
    pub taken_date: Option<String>,
}

#[derive(Serialize)]
pub struct PostCard {
    pub pk: i64,
    pub caption: String,
    pub thumbnail: Option<PhotoView>,
    pub photo_count: usize,
    pub likes_count: i64,
    pub comment_count: i64,
}

async fn photos_for(db: &PgPool, media_root: &Path, post_ids: &[i64]) -> anyhow::Result<Vec<(i64, PhotoView)>> {
    let rows: Vec<(i64, i64, String, Option<NaiveDate>)> = sqlx::query_as(
        r#"SELECT post_id::int8, id::int8, image, taken_date FROM gallery_photo
           WHERE post_id = ANY($1) ORDER BY "order", created_at, id"#,
    )
    .bind(post_ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(post, id, image, taken)| {
            let view = PhotoView {
                id,
                url: media_url(&image),
                thumb: crate::thumbs::url_or_original(media_root, &image, crate::thumbs::SMALL),
                large: crate::thumbs::url_or_original(media_root, &image, crate::thumbs::LARGE),
                taken_date: taken.map(|d| d.to_string()),
            };
            (post, view)
        })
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
async fn post_cards(
    db: &PgPool,
    media_root: &Path,
    filter: &str,
    arg: Option<&str>,
    page_raw: Option<&str>,
) -> anyhow::Result<(Vec<PostCard>, PageInfo)> {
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
    let mut photos = photos_for(db, media_root, &ids).await?;
    let counts: Vec<(i64, i64, i64)> = sqlx::query_as(
        "SELECT p.id::int8,
                (SELECT count(*) FROM gallery_post_likes l WHERE l.post_id = p.id),
                (SELECT count(*) FROM gallery_comment c WHERE c.post_id = p.id AND NOT c.is_removed)
         FROM gallery_post p WHERE p.id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(db)
    .await?;
    let cards = rows
        .into_iter()
        .map(|(pk, caption)| {
            let photo_count = photos.iter().filter(|(post, _)| *post == pk).count();
            let thumbnail = photos.iter().position(|(post, _)| *post == pk).map(|i| photos.remove(i).1);
            let (likes_count, comment_count) = counts.iter().find(|c| c.0 == pk).map(|c| (c.1, c.2)).unwrap_or((0, 0));
            PostCard { pk, caption, thumbnail, photo_count, likes_count, comment_count }
        })
        .collect();
    Ok((cards, page))
}

/// The newest public posts that have a photo, first photo only (home page).
pub async fn latest_posts(db: &PgPool, media_root: &Path, limit: i64) -> anyhow::Result<Vec<PostCard>> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT p.id::int8, p.caption FROM gallery_post p
         WHERE p.is_public AND EXISTS (SELECT 1 FROM gallery_photo ph WHERE ph.post_id = p.id)
         ORDER BY p.created_at DESC, p.id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(db)
    .await?;
    let ids: Vec<i64> = rows.iter().map(|r| r.0).collect();
    let mut photos = photos_for(db, media_root, &ids).await?;
    Ok(rows
        .into_iter()
        .map(|(pk, caption)| {
            let photo_count = photos.iter().filter(|(post, _)| *post == pk).count();
            let thumbnail = photos.iter().position(|(post, _)| *post == pk).map(|i| photos.remove(i).1);
            PostCard { pk, caption, thumbnail, photo_count, likes_count: 0, comment_count: 0 }
        })
        .collect())
}

/// Albums that have public photo posts, newest post first, for the album
/// links on the gallery page.
async fn album_links(db: &PgPool) -> anyhow::Result<Vec<serde_json::Value>> {
    let rows: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT g.title, g.slug, count(p.id) FROM gallery_gallery g JOIN gallery_post p ON p.gallery_id = g.id AND p.is_public
         GROUP BY g.id, g.title, g.slug ORDER BY max(p.created_at) DESC, g.id DESC",
    )
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|(title, slug, count)| json!({"title": title, "slug": slug, "count": count})).collect())
}

pub async fn index(app: &Shared, req: Req) -> HandlerResult {
    let (posts, page) = post_cards(&app.db, &app.config.media_dir, "TRUE", None, req.get("page")).await?;
    let albums = album_links(&app.db).await?;
    render(app, &req, "gallery_index.html", json!({"posts": page, "post_list": posts, "albums": albums})).await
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
    let (posts, page) = post_cards(&app.db, &app.config.media_dir, filter, Some(&id), req.get("page")).await?;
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
    let (posts, page) = post_cards(&app.db, &app.config.media_dir, filter, Some(&name), req.get("page")).await?;
    render(app, &req, "tagged_photos.html", json!({"tag": {"name": name}, "posts": page, "post_list": posts})).await
}

#[derive(sqlx::FromRow)]
struct PostRow {
    id: i64,
    caption: String,
    is_public: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    username: Option<String>,
    album_title: Option<String>,
    album_slug: Option<String>,
}

/// Longest comment kept (characters); longer text is refused on the page.
const MAX_COMMENT_CHARS: usize = 1000;

pub async fn post_detail(app: &Shared, mut req: Req) -> HandlerResult {
    let pk: i64 = req.route.param("pk").parse().map_err(|_| AppError::NotFound)?;
    let post: PostRow = sqlx::query_as(
        "SELECT p.id::int8 AS id, p.caption, p.is_public, p.created_at, p.updated_at, u.username,
                g.title AS album_title, g.slug AS album_slug
         FROM gallery_post p LEFT JOIN auth_user u ON u.id = p.uploaded_by_id
         LEFT JOIN gallery_gallery g ON g.id = p.gallery_id WHERE p.id = $1",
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
        if text.chars().count() > MAX_COMMENT_CHARS {
            return Err(AppError::BadRequest(format!("댓글은 {MAX_COMMENT_CHARS}자까지 쓸 수 있습니다.")));
        }
        if !text.is_empty() {
            sqlx::query("INSERT INTO gallery_comment (post_id, user_id, text, created_at, is_removed) VALUES ($1, $2, $3, now(), false)")
                .bind(pk)
                .bind(user.id as i32)
                .bind(&text)
                .execute(&app.db)
                .await?;
            if !user.is_staff {
                let post = format!("사진 {pk}");
                notices::queue(&app.db, notices::GALLERY, &notices::comment_line(&user.username, &text, &post)).await;
            }
        }
        return Ok(redirect(&format!("/gallery/post/{pk}/"), false));
    }

    let photos: Vec<PhotoView> = photos_for(&app.db, &app.config.media_dir, &[pk]).await?.into_iter().map(|p| p.1).collect();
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
    let taken_date = photos.iter().find_map(|p| p.taken_date.clone());
    let url = format!("/gallery/post/{pk}/");

    // The gallery viewer opens posts with this JSON.
    if req.is_ajax() {
        return Ok(json_response(&json!({
            "id": post.id,
            "url": url,
            "photos": photos.iter().map(|p| json!({"src": p.large, "thumb": p.thumb, "original": p.url, "taken_date": p.taken_date})).collect::<Vec<_>>(),
            "caption": post.caption,
            "uploaded_by": post.username,
            "created_at": kst(&post.created_at),
            "taken_date": taken_date,
            "is_public": post.is_public,
            "likes_count": likes_count,
            "liked": liked,
            "tags": tags,
            "comments": comments,
            "album": post.album_slug.as_ref().map(|slug| json!({"title": post.album_title, "url": format!("/gallery/album/{}/", crate::routes::encode_path(slug))})),
        })));
    }

    // Newer and older public posts, for the links under the post.
    let newer: Option<(i64,)> =
        sqlx::query_as("SELECT id::int8 FROM gallery_post WHERE is_public AND (created_at, id) > ($1, $2) ORDER BY created_at, id LIMIT 1")
            .bind(post.created_at)
            .bind(pk)
            .fetch_optional(&app.db)
            .await?;
    let older: Option<(i64,)> = sqlx::query_as(
        "SELECT id::int8 FROM gallery_post WHERE is_public AND (created_at, id) < ($1, $2) ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(post.created_at)
    .bind(pk)
    .fetch_optional(&app.db)
    .await?;
    let og_image = photos.first().map(|p| format!("{}{}", app.config.site_url, p.large));
    let clip = |n: usize| {
        let one_line = post.caption.split_whitespace().collect::<Vec<_>>().join(" ");
        if one_line.chars().count() > n { format!("{}…", one_line.chars().take(n).collect::<String>()) } else { one_line }
    };
    render(
        app,
        &req,
        "post_detail.html",
        json!({
            "post": {
                "pk": post.id,
                "url": url,
                "caption": post.caption,
                "title_text": clip(40),
                "desc_text": clip(110),
                "created_at": kst(&post.created_at),
                "updated_at": kst(&post.updated_at),
                "taken_date": taken_date,
                "username": post.username,
                "is_public": post.is_public,
                "album": post.album_slug.as_ref().map(|slug| json!({"slug": slug, "title": post.album_title})),
                "photos": photos,
                "tags": tags,
                "likes_count": likes_count,
                "liked_by_user": liked,
            },
            "comments": comments,
            "newer": newer.map(|r| r.0),
            "older": older.map(|r| r.0),
            "og_image": og_image,
            "jsonld": post_jsonld(&app.config.site_url, &post, &photos, &clip(110)),
        }),
    )
    .await
}

/// Structured data for a post page: the photos as `ImageObject`s inside an
/// `ImageGallery`, plus the breadcrumb (홈 › 갤러리 › 앨범).
fn post_jsonld(site: &str, post: &PostRow, photos: &[PhotoView], description: &str) -> serde_json::Value {
    let url = format!("{site}/gallery/post/{}/", post.id);
    let name = if description.is_empty() { format!("사진 게시물 #{}", post.id) } else { description.to_string() };
    let images: Vec<_> = photos
        .iter()
        .map(|p| {
            let mut img = json!({
                "@type": "ImageObject",
                "contentUrl": format!("{site}{}", p.url),
                "thumbnailUrl": format!("{site}{}", p.thumb),
                "creditText": "Unlucky Strike",
                "copyrightNotice": "Unlucky Strike",
            });
            if let Some(d) = &p.taken_date {
                img["dateCreated"] = json!(d);
            }
            if let Some(user) = &post.username {
                img["creator"] = json!({"@type": "Person", "name": user});
            }
            img
        })
        .collect();
    let mut crumbs = vec![("홈".to_string(), format!("{site}/")), ("갤러리".to_string(), format!("{site}/gallery/"))];
    if let (Some(title), Some(slug)) = (&post.album_title, &post.album_slug) {
        crumbs.push((title.clone(), format!("{site}/gallery/album/{}/", crate::routes::encode_path(slug))));
    }
    crumbs.push((name.clone(), url.clone()));
    let crumbs: Vec<_> = crumbs
        .into_iter()
        .enumerate()
        .map(|(i, (name, item))| json!({"@type": "ListItem", "position": i + 1, "name": name, "item": item}))
        .collect();
    json!([
        {
            "@context": "https://schema.org",
            "@type": "ImageGallery",
            "name": name,
            "url": url,
            "datePublished": kst(&post.created_at),
            "dateModified": kst(&post.updated_at),
            "inLanguage": "ko",
            "image": images,
        },
        {"@context": "https://schema.org", "@type": "BreadcrumbList", "itemListElement": crumbs},
    ])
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
    // Same visibility as the post page: private posts only for staff.
    let visible: Option<(bool,)> =
        sqlx::query_as("SELECT is_public FROM gallery_post WHERE id = $1").bind(pk).fetch_optional(&app.db).await?;
    if !matches!(visible, Some((true,))) && !(visible.is_some() && user.is_staff) {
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

/// HEIF-family files (iPhone/Galaxy "high efficiency" photos, AVIF): an ISO
/// BMFF `ftyp` box with an image brand. The `image` crate cannot read them.
fn is_heif(bytes: &[u8]) -> bool {
    bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && [&b"heic"[..], b"heix", b"hevc", b"hevx", b"heim", b"heis", b"hevm", b"hevs", b"mif1", b"msf1", b"avif", b"avis"]
            .contains(&&bytes[8..12])
}

/// Check that `bytes` is an image we can serve and return the file
/// extension to store it under, or a message for the uploader.
pub fn check_image(bytes: &[u8], filename: &str) -> Result<String, String> {
    if is_heif(bytes) {
        return Err(format!(
            "{filename}: HEIC/AVIF 사진은 올릴 수 없습니다. JPG로 바꿔 올리거나 휴대폰 카메라 설정에서 '높은 호환성'(JPG)을 고르세요."
        ));
    }
    let format = image::guess_format(bytes).map_err(|_| format!("{filename}: 이미지 파일이 아닙니다 (JPG, PNG, GIF, WebP만 가능)."))?;
    let reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
    reader.into_dimensions().map_err(|_| format!("{filename}: 손상되었거나 읽을 수 없는 이미지입니다."))?;
    Ok(Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .filter(|e| ["jpg", "jpeg", "png", "gif", "webp", "bmp"].contains(&e.as_str()))
        .unwrap_or_else(|| format.extensions_str().first().copied().unwrap_or("bin").to_string()))
}

/// Store checked image bytes under media/<dir>/YYYY/MM/<uuid>.<ext> and
/// return the path relative to the media root. GPS location is removed
/// first (picture and other metadata unchanged); gallery files are public.
pub async fn store_image(media_root: &Path, dir: &str, bytes: &[u8], ext: &str) -> Result<String, AppError> {
    let cleaned = crate::photometa::strip_location(bytes);
    let bytes = cleaned.as_deref().unwrap_or(bytes);
    let now = Utc::now().with_timezone(&*crate::util::KST);
    let relative = format!("{dir}/{}/{}.{ext}", now.format("%Y/%m"), uuid::Uuid::new_v4().simple());
    let full = media_root.join(&relative);
    if let Some(parent) = full.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&full, bytes).await?;
    Ok(relative)
}

/// Delete the files of gallery photos whose rows are gone: the original and
/// its smaller copies. Call after the deleting transaction commits. A path
/// still used by another photo row, or outside `gallery/`, is left alone.
pub async fn remove_photo_files(db: &PgPool, media_root: &Path, paths: Vec<String>) {
    for path in paths {
        if !path.starts_with("gallery/") || path.split('/').any(|part| part == ".." || part.is_empty()) {
            continue;
        }
        match sqlx::query_as::<_, (i64,)>("SELECT count(*) FROM gallery_photo WHERE image = $1").bind(&path).fetch_one(db).await {
            Ok((0,)) => {}
            Ok(_) => continue,
            Err(e) => {
                tracing::warn!(path, "photo file kept, reference check failed: {e}");
                continue;
            }
        }
        let files = [
            path.clone(),
            crate::thumbs::variant_path(&path, crate::thumbs::SMALL),
            crate::thumbs::variant_path(&path, crate::thumbs::LARGE),
        ];
        for file in files {
            match tokio::fs::remove_file(media_root.join(&file)).await {
                Ok(()) => tracing::info!(file, "removed gallery photo file"),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => tracing::warn!(file, "could not remove gallery photo file: {e}"),
            }
        }
    }
}

/// Strip a gallery file down to the photo it belongs to: `a/b.w640.jpg` and
/// `a/b.jpeg` are both `a/b`.
fn photo_stem(relative: &str) -> &str {
    let base =
        [crate::thumbs::SMALL, crate::thumbs::LARGE].iter().find_map(|w| relative.strip_suffix(&format!(".w{w}.jpg"))).unwrap_or(relative);
    let base = base.strip_suffix(".jpg.tmp").unwrap_or(base);
    match base.rfind('.') {
        Some(dot) if !base[dot..].contains('/') => &base[..dot],
        _ => base,
    }
}

/// Files under `media/gallery` that no photo row uses any more (left by
/// deletes made before files were removed with their rows), as paths
/// relative to the media root. Files changed in the last hour are skipped:
/// an upload writes its files before its rows.
pub async fn orphan_gallery_files(db: &PgPool, media_root: &Path) -> anyhow::Result<Vec<String>> {
    let used: Vec<(String,)> = sqlx::query_as("SELECT image FROM gallery_photo").fetch_all(db).await?;
    let used: std::collections::HashSet<String> = used.iter().map(|(p,)| photo_stem(p).to_string()).collect();
    let recent = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let mut orphans = Vec::new();
    let mut stack = vec![media_root.join("gallery")];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            let meta = entry.metadata()?;
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            if meta.modified().map(|m| m > recent).unwrap_or(true) {
                continue;
            }
            let Some(relative) = path.strip_prefix(media_root).ok().and_then(|p| p.to_str()) else { continue };
            if !used.contains(photo_stem(relative)) {
                orphans.push(relative.to_string());
            }
        }
    }
    orphans.sort();
    Ok(orphans)
}

/// Validate an uploaded image and store it (see `check_image`, `store_image`).
pub async fn save_image(media_root: &Path, dir: &str, bytes: &[u8], filename: &str) -> Result<String, AppError> {
    let ext = check_image(bytes, filename).map_err(AppError::BadRequest)?;
    store_image(media_root, dir, bytes, &ext).await
}

/// The upload page's answer: the HTML form again, or JSON for the page's
/// script (which sends `X-Requested-With: XMLHttpRequest`).
async fn upload_response(
    app: &Shared,
    req: &Req,
    galleries: Vec<(i64, String)>,
    errors: Vec<String>,
    values: serde_json::Value,
) -> HandlerResult {
    if req.is_ajax() {
        let status = if errors.is_empty() { StatusCode::OK } else { StatusCode::BAD_REQUEST };
        return Ok((status, json_response(&json!({"ok": errors.is_empty(), "errors": errors}))).into_response());
    }
    let galleries: Vec<_> = galleries.into_iter().map(|(id, title)| json!({"id": id, "title": title})).collect();
    let max_mb = crate::app::MAX_UPLOAD_BYTES / 1024 / 1024;
    let max_file_mb = crate::app::MAX_UPLOAD_FILE_BYTES / 1024 / 1024;
    render(
        app,
        req,
        "photo_upload.html",
        json!({"galleries": galleries, "errors": errors, "values": values, "max_mb": max_mb, "max_file_mb": max_file_mb}),
    )
    .await
}

/// Photo upload for signed-in users (several images in one post). Most
/// uploads come from phones: the page's script shrinks camera photos before
/// sending and posts with progress; without the script the form still works.
pub async fn upload(app: &Shared, mut req: Req) -> HandlerResult {
    let Some(user) = req.user.clone() else {
        if req.is_ajax() {
            let body = json!({"ok": false, "errors": ["로그인이 풀렸습니다. 새 창에서 다시 로그인한 뒤 업로드를 다시 누르세요."]});
            return Ok((StatusCode::FORBIDDEN, json_response(&body)).into_response());
        }
        return Ok(redirect(&format!("/admin/login/?next={}", crate::routes::encode_path(&req.full_path())), false));
    };
    let galleries: Vec<(i64, String)> =
        sqlx::query_as("SELECT id::int8, title FROM gallery_gallery ORDER BY created_at DESC, id DESC").fetch_all(&app.db).await?;
    let mut errors: Vec<String> = Vec::new();
    let mut values = json!({"caption": "", "tags_text": "", "taken_date": "", "gallery": "", "is_public": true});
    if !req.is_post() {
        return upload_response(app, &req, galleries, errors, values).await;
    }

    let mut multipart = req.multipart().await?;
    let mut token = String::new();
    let mut fields: Vec<(String, String)> = Vec::new();
    let mut images: Vec<(String, axum::body::Bytes)> = Vec::new();
    let mut received = 0usize;
    let read: Result<(), multer::Error> = async {
        while let Some(field) = multipart.next_field().await? {
            let name = field.name().unwrap_or("").to_string();
            if name == "images" {
                let filename = field.file_name().unwrap_or("image").to_string();
                let data = field.bytes().await?;
                received += data.len();
                if !data.is_empty() {
                    images.push((filename, data));
                }
            } else {
                let value = field.text().await?;
                if name == "csrfmiddlewaretoken" {
                    token = value;
                } else {
                    fields.push((name, value));
                }
            }
        }
        Ok(())
    }
    .await;
    if let Err(e) = read {
        tracing::warn!(user = %user.username, received, files = images.len(), "gallery upload body failed: {e}");
        errors.push(crate::app::upload_error_message(&e));
        return upload_response(app, &req, galleries, errors, values).await;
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
        errors.push("사진을 한 장 이상 고르세요.".into());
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
    let gallery_id: Option<i64> = if gallery.is_empty() {
        None
    } else {
        match gallery.parse::<i64>().ok().filter(|id| galleries.iter().any(|g| g.0 == *id)) {
            Some(id) => Some(id),
            None => {
                errors.push("고른 앨범이 없습니다. 목록에서 다시 고르세요.".into());
                None
            }
        }
    };
    // Check every photo before writing any, so a bad file leaves no strays.
    let mut checked: Vec<(&axum::body::Bytes, String)> = Vec::new();
    for (filename, data) in &images {
        match check_image(data, filename) {
            Ok(ext) => checked.push((data, ext)),
            Err(msg) => errors.push(msg),
        }
    }
    if !errors.is_empty() {
        tracing::info!(user = %user.username, received, files = images.len(), "gallery upload rejected: {}", errors.join(" / "));
        return upload_response(app, &req, galleries, errors, values).await;
    }

    let mut stored = Vec::new();
    for (data, ext) in checked {
        stored.push(store_image(&app.config.media_dir, "gallery", data, &ext).await?);
    }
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
        sqlx::query(r#"INSERT INTO gallery_photo (post_id, image, "order", taken_date, created_at) VALUES ($1, $2, $3, $4, now())"#)
            .bind(post_id)
            .bind(path)
            .bind(idx as i32)
            .bind(taken)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    tracing::info!(user = %user.username, post_id, photos = stored.len(), bytes = received, "gallery upload saved");
    crate::thumbs::spawn(app.config.media_dir.clone(), stored);
    let url = format!("/gallery/post/{post_id}/");
    if req.is_ajax() {
        return Ok(json_response(&json!({"ok": true, "url": url})));
    }
    Ok(redirect(&url, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photo_stems() {
        assert_eq!(photo_stem("gallery/2026/12/abc.jpeg"), "gallery/2026/12/abc");
        assert_eq!(photo_stem("gallery/2026/12/abc.w640.jpg"), "gallery/2026/12/abc");
        assert_eq!(photo_stem("gallery/2026/12/abc.w1440.jpg"), "gallery/2026/12/abc");
        assert_eq!(photo_stem("gallery/2026/12/abc.w1440.jpg.tmp"), "gallery/2026/12/abc");
        assert_eq!(photo_stem("gallery/old.dir/noext"), "gallery/old.dir/noext");
    }
}

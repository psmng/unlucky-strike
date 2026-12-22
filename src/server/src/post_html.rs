//! Blog post bodies as readers get them.
//!
//! The older posts come from CKEditor and from pasted text: photos embedded
//! as base64 (pages of up to 2.5 MB), no `alt`, sizes only in `style`,
//! several `<h1>`. [`prepare`] tidies the markup on every view and leaves the
//! stored body alone; [`store_inline_images`] is the one-off command that
//! moves embedded photos to files.

use std::path::Path;
use std::sync::LazyLock;

use base64::Engine;
use image::{ImageDecoder, ImageReader};
use regex::{Captures, Regex};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::handlers::posts;
use crate::util::{escape_html, strip_tags, truncate_chars};

static IMG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<img\b[^>]*>").unwrap());
static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<h([1-6])\b[^>]*>(.*?)</h[1-6]>").unwrap());

fn attr(tag: &str, name: &str) -> Option<String> {
    let re = match name {
        "src" => &*SRC,
        "style" => &*STYLE,
        "alt" => &*ALT,
        _ => return None,
    };
    re.captures(tag).map(|c| c[1].to_string())
}
static SRC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\ssrc="([^"]*)""#).unwrap());
static STYLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\sstyle="([^"]*)""#).unwrap());
static ALT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\salt="([^"]*)""#).unwrap());
static HAS_SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\s(width|height)=""#).unwrap());
static STYLE_WIDTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|;)\s*width:\s*(\d+)px").unwrap());
static STYLE_HEIGHT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|;)\s*height:\s*(\d+)px").unwrap());

/// The body for the page: image `alt` (the post title, numbered) where it is
/// missing, sizes as attributes so the text does not jump while photos load,
/// lazy loading after the first image, and headings below the page's own
/// `<h1>` (a first heading that repeats the title is dropped).
pub fn prepare(body: &str, title: &str) -> String {
    let mut seen_text = false;
    let body = HEADING.replace_all(body, |c: &Captures| {
        let inner = &c[2];
        let text = plain(inner);
        if text.is_empty() {
            // Headings used as spacers or as image wrappers.
            return if IMG.is_match(inner) { format!("<p>{inner}</p>") } else { String::new() };
        }
        let first = !std::mem::replace(&mut seen_text, true);
        if &c[1] != "1" {
            return c[0].to_string();
        }
        if first && text == title.trim() { String::new() } else { format!("<h2>{inner}</h2>") }
    });

    let missing = IMG.find_iter(&body).filter(|m| attr(m.as_str(), "alt").is_none()).count();
    let (mut index, mut unnamed) = (0, 0);
    IMG.replace_all(&body, |c: &Captures| {
        let tag = &c[0];
        index += 1;
        let mut extra = String::new();
        if attr(tag, "alt").is_none() {
            unnamed += 1;
            let number = if missing > 1 { format!(" {unnamed}") } else { String::new() };
            extra.push_str(&format!(" alt=\"{}{number}\"", escape_html(title)));
        }
        let mut tag = tag.to_string();
        if let Some(style) = attr(&tag, "style") {
            if let (false, Some(w), Some(h)) = (HAS_SIZE.is_match(&tag), STYLE_WIDTH.captures(&style), STYLE_HEIGHT.captures(&style)) {
                extra.push_str(&format!(" width=\"{}\" height=\"{}\"", &w[1], &h[1]));
            }
            tag = STYLE.replace(&tag, "").into_owned();
        }
        if index > 1 && !tag.contains("loading=") {
            extra.push_str(" loading=\"lazy\"");
        }
        extra.push_str(" decoding=\"async\"");
        format!("<img{extra}{}", &tag[4..])
    })
    .into_owned()
}

fn plain(html: &str) -> String {
    let text = strip_tags(html);
    html_escape::decode_html_entities(&text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Programming languages among the blog categories (lower case) and how to
/// write them.
const LANGUAGES: &[(&str, &str)] = &[
    ("python", "Python"),
    ("c++", "C++"),
    ("c", "C"),
    ("swift", "Swift"),
    ("sql", "SQL"),
    ("typescript", "TypeScript"),
    ("shell script", "셸 스크립트"),
];

/// Meta description: what the post says in its own sentences. Code, bare
/// links, headings and the "작성일/목적" lines some posts open with are left
/// out; a post that is only code says which problem and language it is.
pub fn description(body: &str, title: &str, categories: &[String]) -> String {
    static SKIP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?is)<pre\b.*?</pre>|<h[1-6]\b.*?</h[1-6]>|<a\b[^>]*>\s*https?://[^<]*</a>|<table\b.*?</table>").unwrap()
    });
    static BREAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<br\s*/?>|</(p|li|div|blockquote)>").unwrap());
    static LABELS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"작성일\s*:\s*\d{4}년\s*\d{1,2}월\s*\d{1,2}일\s*|(?:작성\s*)?목적\s*:\s*|작성자\s*:\s*\S+(?:\s|$)|https?://\S+")
            .unwrap()
    });
    let text = SKIP.replace_all(body, " ");
    let text = BREAK.replace_all(&text, " ");
    let text = LABELS.replace_all(&plain(&text), "").trim().to_string();

    static PROBLEM: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\[(백준\s*\d+번|프로그래머스|LeetCode|코딩 테스트)\]\s*(.+)$").unwrap());
    let language = LANGUAGES.iter().find(|(key, _)| categories.iter().any(|c| c.to_lowercase() == *key)).map(|(_, name)| *name);
    let has_code = body.contains("<pre");
    let lead = if let Some(c) = PROBLEM.captures(title.trim()) {
        let language = language.map(|l| format!("{l} ")).unwrap_or_default();
        format!("{} '{}' 문제의 {language}풀이 코드입니다.", &c[1], c[2].trim())
    } else if text.chars().count() < 40 && has_code {
        match language {
            Some(l) => format!("{title} {l} 예제 코드입니다."),
            None => format!("{title} 예제입니다."),
        }
    } else {
        String::new()
    };
    let out = [lead.as_str(), text.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
    if out.is_empty() { title.to_string() } else { truncate_chars(&out, 150) }
}

/// The first image that is a file on this site, for link previews.
pub fn first_image(body: &str) -> Option<String> {
    IMG.find_iter(body)
        .filter(|m| attr(m.as_str(), "alt").as_deref() != Some(""))
        .filter_map(|m| attr(m.as_str(), "src"))
        .find(|src| src.starts_with("/media/"))
}

/// Images at most this wide are the signature under the old posts, not
/// content: an empty `alt` keeps screen readers from announcing them.
const DECORATION_WIDTH: u32 = 250;

/// Replace `<img src="data:...">` in one body with files under
/// `media/uploads/inline/`, named by content hash (the signature is in 124
/// posts but becomes one file). Returns the new body and the number of images
/// replaced; one that cannot be decoded stays as it is.
fn extract(body: &str, media_root: &Path) -> anyhow::Result<(String, usize)> {
    static DATA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^data:image/(png|jpe?g|gif|webp);base64,").unwrap());
    let mut out = String::with_capacity(body.len().min(1 << 20));
    let (mut last, mut count) = (0, 0);
    for m in IMG.find_iter(body) {
        let tag = m.as_str();
        let Some(src) = attr(tag, "src") else { continue };
        let Some(prefix) = DATA.find(&src) else { continue };
        let encoded: String = src[prefix.end()..].chars().filter(|c| !c.is_whitespace()).collect();
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded) else { continue };
        let Some((ext, width, height)) = inspect(&bytes) else { continue };
        let bytes = crate::photometa::strip_location(&bytes).unwrap_or(bytes);

        let hash: String = Sha256::digest(&bytes).iter().take(12).map(|b| format!("{b:02x}")).collect();
        let relative = format!("uploads/inline/{hash}.{ext}");
        let full = media_root.join(&relative);
        if !full.exists() {
            std::fs::create_dir_all(full.parent().expect("has parent"))?;
            let tmp = full.with_extension("tmp");
            std::fs::write(&tmp, &bytes)?;
            std::fs::rename(&tmp, &full)?;
        }
        let alt = match attr(tag, "alt") {
            Some(alt) if !alt.trim().is_empty() => format!(" alt=\"{alt}\""),
            _ if width <= DECORATION_WIDTH => " alt=\"\"".to_string(),
            _ => String::new(),
        };
        out.push_str(&body[last..m.start()]);
        out.push_str(&format!("<img src=\"/media/{relative}\"{alt} width=\"{width}\" height=\"{height}\" />"));
        last = m.end();
        count += 1;
    }
    out.push_str(&body[last..]);
    Ok((out, count))
}

/// File extension and the size as shown (after the EXIF rotation).
fn inspect(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    let ext = match image::guess_format(bytes).ok()? {
        image::ImageFormat::Png => "png",
        image::ImageFormat::Jpeg => "jpg",
        image::ImageFormat::Gif => "gif",
        image::ImageFormat::WebP => "webp",
        _ => return None,
    };
    let mut decoder = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    use image::metadata::Orientation::*;
    let turned = matches!(decoder.orientation(), Ok(Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH));
    Some(if turned { (ext, h, w) } else { (ext, w, h) })
}

/// `unluckystrike store-inline-images`: move the photos embedded in post
/// bodies to files. Each post keeps its old body as a version in its edit
/// history (/admin/posts/<id>/history/), and `last_modified` stays, because
/// readers see the same post. Safe to run again: nothing is left to do.
/// Returns (posts, images, bytes no longer in the pages).
pub async fn store_inline_images(db: &PgPool, media_root: &Path) -> anyhow::Result<(usize, usize, usize)> {
    let ids: Vec<(i64,)> =
        sqlx::query_as("SELECT id::int8 FROM blog_post WHERE body LIKE '%src=\"data:image/%' AND status <> $1 ORDER BY id")
            .bind(posts::TRASHED)
            .fetch_all(db)
            .await?;
    let (mut changed, mut images, mut saved) = (0, 0, 0);
    // One post at a time: some bodies are 2.5 MB.
    for (id,) in ids {
        let mut tx = db.begin().await?;
        if posts::snapshot(&mut tx, id).await?.is_none() {
            continue;
        }
        let (body,): (String,) = sqlx::query_as("SELECT body FROM blog_post WHERE id = $1").bind(id).fetch_one(&mut *tx).await?;
        let (new_body, count) = extract(&body, media_root)?;
        if count == 0 {
            tracing::warn!(post = id, "embedded image could not be read, left in place");
            continue;
        }
        sqlx::query("UPDATE blog_post SET body = $2 WHERE id = $1").bind(id).bind(&new_body).execute(&mut *tx).await?;
        tx.commit().await?;
        changed += 1;
        images += count;
        saved += body.len().saturating_sub(new_body.len());
    }
    Ok((changed, images, saved))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cats(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn images_get_alt_size_and_lazy_loading() {
        let body = r#"<p><img src="/media/a.jpg" style="height:457px; width:720px" /></p><p><img alt="지도" src="/media/b.jpg"></p>
<p><img src="/media/c.jpg" style="max-width:100px"></p><p><img src="/media/s.png" alt="" width="211" height="130" /></p>"#;
        let html = prepare(body, "글 <1>");
        assert!(html.contains(r#"<img alt="글 &lt;1&gt; 1" width="720" height="457" decoding="async" src="/media/a.jpg" />"#), "{html}");
        assert!(html.contains(r#"<img loading="lazy" decoding="async" alt="지도" src="/media/b.jpg">"#), "{html}");
        assert!(html.contains(r#"<img alt="글 &lt;1&gt; 2" loading="lazy" decoding="async" src="/media/c.jpg">"#), "{html}");
        assert!(html.contains(r#"alt="" width="211""#), "{html}");
        // One image: no number.
        assert!(prepare(r#"<img src="/x.png">"#, "제목").starts_with(r#"<img alt="제목" decoding="async" src="/x.png">"#));
        // Code samples are escaped text, not tags.
        assert_eq!(prepare("<pre>&lt;img src=x&gt;</pre>", "t"), "<pre>&lt;img src=x&gt;</pre>");
    }

    #[test]
    fn headings_sit_below_the_page_title() {
        let body = "<h1 dir=\"auto\"><img src=\"/media/a.png\" alt=\"x\"></h1><h1>&nbsp;</h1><h1 dir=\"auto\">보고서 <b>제목</b></h1><h2>1. 개요</h2><h1>부록</h1><h3>&nbsp;</h3>";
        let html = prepare(body, "보고서 제목");
        assert!(!html.contains("<h1") && !html.contains("보고서"), "{html}");
        assert!(html.starts_with("<p><img") && html.ends_with("<h2>1. 개요</h2><h2>부록</h2>"), "{html}");
        // Kept when it says something else.
        assert_eq!(prepare("<h1>sort 명령어란?</h1>", "[터미널] sort 명령어"), "<h2>sort 명령어란?</h2>");
    }

    #[test]
    fn descriptions() {
        assert_eq!(description("<p>Hello&nbsp;<b>world</b></p>\n<p>x</p>", "T", &[]), "Hello world x");
        assert_eq!(description("", "Title", &[]), "Title");
        let solution = "<h2>Problem</h2><ul><li><a href=\"https://www.acmicpc.net/problem/1978\">https://www.acmicpc.net/problem/1978</a></li></ul><h2>Solution</h2><pre><code>import sys</code></pre>";
        assert_eq!(
            description(solution, "[백준 1978번] 소수 찾기", &cats(&["Python", "Algorithm"])),
            "백준 1978번 '소수 찾기' 문제의 Python 풀이 코드입니다."
        );
        let noted = format!("<ul><li>순열을 이용하여 해결</li><li>itertools 활용</li></ul>{solution}");
        assert_eq!(
            description(&noted, "[프로그래머스] 카드", &cats(&["Algorithm", "C++"])),
            "프로그래머스 '카드' 문제의 C++ 풀이 코드입니다. 순열을 이용하여 해결 itertools 활용"
        );
        assert_eq!(
            description("<pre>#include &lt;stdio.h&gt;</pre>", "[IPC 프로그래밍] pipe", &cats(&["C"])),
            "[IPC 프로그래밍] pipe C 예제 코드입니다."
        );
        assert_eq!(
            description(
                "<h1>보고서</h1><p><strong>작성일</strong>: 2026년 1월 22일 <strong>목적</strong>: 배열 인덱스 최대값 정리</p>",
                "제목",
                &[]
            ),
            "배열 인덱스 최대값 정리"
        );
    }

    #[test]
    fn embedded_images_become_files() {
        let dir = std::env::temp_dir().join(format!("us-inline-{}", uuid::Uuid::new_v4()));
        let data_uri = |w, h, format| {
            let mut bytes = Vec::new();
            image::DynamicImage::new_rgb8(w, h).write_to(&mut std::io::Cursor::new(&mut bytes), format).unwrap();
            let mime = if format == image::ImageFormat::Png { "png" } else { "jpeg" };
            format!("data:image/{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
        };
        let (photo, signature) = (data_uri(800, 600, image::ImageFormat::Jpeg), data_uri(211, 130, image::ImageFormat::Png));
        let body = format!(
            "<p>앞 <img src=\"{photo}\" style=\"height:1px; width:2px\" /></p><p><img src=\"{signature}\"><img src=\"{signature}\"></p><img src=\"data:image/png;base64,AAAA\"><img src=\"/media/x.png\"> 뒤"
        );
        let (new_body, count) = extract(&body, &dir).unwrap();
        assert_eq!(count, 3);
        assert!(new_body.starts_with("<p>앞 <img src=\"/media/uploads/inline/") && new_body.ends_with("<img src=\"/media/x.png\"> 뒤"));
        assert!(new_body.contains(".jpg\" width=\"800\" height=\"600\" />"), "{new_body}");
        assert_eq!(new_body.matches("alt=\"\" width=\"211\" height=\"130\"").count(), 2);
        assert!(new_body.contains("base64,AAAA"), "an unreadable image stays");
        assert_eq!(std::fs::read_dir(dir.join("uploads/inline")).unwrap().count(), 2, "same picture, one file");
        assert_eq!(extract(&new_body.replace("base64,AAAA", ""), &dir).unwrap().1, 0);
        assert!(first_image(&new_body).unwrap().ends_with(".jpg"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

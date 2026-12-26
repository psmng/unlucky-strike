//! minijinja environment with the Django template features the site uses:
//! `url()`, `static()`, `csrf_input()`, `now()`, the JSON-LD helpers that
//! replaced main/templatetags/seo_tags.py, and Django-compatible filters
//! (`date`, `default`, `floatformat`, `truncatewords`).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, NaiveDateTime, Timelike};
use minijinja::value::{Rest, Serde, Value, ValueKind};
use minijinja::{AutoEscape, Environment, Error, ErrorKind, Output, State};
use serde::Serialize;

use crate::config::Config;
use crate::routes;
use crate::util::{self, KST};

pub fn build_env(config: &Config) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_loader(minijinja::path_loader(config.template_dir.clone()));
    // Templates are baked into the production image, so checking every file's
    // mtime on each lookup (minijinja's default) is wasted work there. Local
    // development (DEBUG, templates mounted) still picks up edits.
    env.set_auto_reload(config.debug);
    env.set_syntax(minijinja::syntax::SyntaxConfig::builder().keep_trailing_newline(true).build().expect("syntax"));
    env.set_auto_escape_callback(|name| if name.ends_with(".html") { AutoEscape::Html } else { AutoEscape::None });
    env.set_formatter(django_formatter);
    // Django templates treat missing variables and attributes as empty.
    env.set_undefined_behavior(minijinja::UndefinedBehavior::Chainable);

    env.add_function("url", url_fn);
    let versions = StaticVersions::new(config);
    env.add_function("static", move |path: String| versions.url(&path));
    env.add_function("csrf_input", |state: &State| -> Value {
        let token = state.lookup("csrf_token").map(|v| v.to_string()).unwrap_or_default();
        Value::from_safe_string(format!("<input type=\"hidden\" name=\"csrfmiddlewaretoken\" value=\"{}\">", util::escape_html(&token)))
    });
    env.add_function("now", |fmt: String| format_date(&chrono::Utc::now().with_timezone(&*KST).fixed_offset(), &fmt));
    env.add_function("webapp_jsonld", webapp_jsonld);
    env.add_function("softwareapp_jsonld", softwareapp_jsonld);
    env.add_function("website_jsonld", website_jsonld);
    env.add_function("blogposting_jsonld", blogposting_jsonld);
    env.add_function("breadcrumb_jsonld", breadcrumb_jsonld);
    env.add_function("faqpage_jsonld", faqpage_jsonld);
    // Any JSON-LD object a handler or template builds (e.g. ApartmentComplex).
    env.add_function("ld_json", |data: Value| -> Result<Value, Error> {
        let data = serde_json::to_value(&data).map_err(|e| Error::new(ErrorKind::InvalidOperation, e.to_string()))?;
        Ok(jsonld(&data))
    });
    env.add_function("admin_nav", || Value::from(Serde(crate::handlers::admin::groups_json())));

    env.add_filter("date", date_filter);
    env.add_filter("default", default_filter);
    env.add_filter("floatformat", floatformat_filter);
    env.add_filter("comma", comma_filter);
    env.add_filter("truncatewords", truncatewords_filter);
    env
}

/// `/static/` URLs. Our own CSS and JS get `?v=<content hash>`, so a deploy that
/// changes a file changes its URL and browsers fetch it at once; an unchanged
/// file keeps its URL and stays cached (Nginx: 30 days with `v`, 1 day without).
/// Other files keep their plain URL: search engines index the images and PDFs,
/// and TinyMCE (`vendor/`) loads its own parts by relative path.
struct StaticVersions {
    dir: PathBuf,
    /// Hashes read once at startup; `None` in DEBUG, where files are edited live.
    hashes: Option<HashMap<String, String>>,
}

impl StaticVersions {
    fn new(config: &Config) -> Self {
        let dir = config.static_dir.clone();
        let hashes = (!config.debug).then(|| {
            let mut hashes = HashMap::new();
            collect_hashes(&dir, "", &mut hashes);
            if hashes.is_empty() {
                tracing::warn!("no CSS/JS under {}: static URLs have no version", dir.display());
            }
            hashes
        });
        Self { dir, hashes }
    }

    fn url(&self, path: &str) -> String {
        let hash = match &self.hashes {
            Some(hashes) => hashes.get(path).cloned(),
            None => versioned(path).then(|| file_hash(&self.dir.join(path))).flatten(),
        };
        match hash {
            Some(hash) => format!("/static/{path}?v={hash}"),
            None => format!("/static/{path}"),
        }
    }
}

fn versioned(path: &str) -> bool {
    (path.ends_with(".css") || path.ends_with(".js")) && !path.starts_with("vendor/")
}

fn file_hash(file: &Path) -> Option<String> {
    std::fs::read(file).ok().map(|bytes| format!("{:08x}", crc32fast::hash(&bytes)))
}

fn collect_hashes(dir: &Path, prefix: &str, out: &mut HashMap<String, String>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.path().is_dir() {
            if path != "vendor" {
                collect_hashes(&entry.path(), &format!("{path}/"), out);
            }
        } else if versioned(&path)
            && let Some(hash) = file_hash(&entry.path())
        {
            out.insert(path, hash);
        }
    }
}

/// Escape like Django (`& < > " '`), print none/undefined as an empty string.
fn django_formatter(out: &mut Output, state: &mut State, value: &Value) -> Result<(), Error> {
    if value.is_undefined() || value.is_none() {
        return Ok(());
    }
    let text = match value.kind() {
        ValueKind::Bool => {
            if value.is_true() {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        _ => value.to_string(),
    };
    let escape = matches!(state.auto_escape(), AutoEscape::Html) && !value.is_safe();
    let result = if escape { out.write_str(&util::escape_html(&text)) } else { out.write_str(&text) };
    result.map_err(|_| Error::new(ErrorKind::WriteFailure, "write failed"))
}

fn url_fn(name: String, args: Rest<Value>) -> Result<String, Error> {
    let args: Vec<String> = args.iter().map(|v| v.to_string()).collect();
    routes::reverse(&name, &args).ok_or_else(|| Error::new(ErrorKind::InvalidOperation, format!("NoReverseMatch: {name} {args:?}")))
}

fn attr_str(value: &Value, key: &str) -> String {
    match value.get_attr(key) {
        Ok(v) if !v.is_undefined() && !v.is_none() => v.to_string(),
        _ => String::new(),
    }
}

fn lookup_str(state: &State, name: &str) -> String {
    state.lookup(name).filter(|v| !v.is_undefined() && !v.is_none()).map(|v| v.to_string()).unwrap_or_default()
}

fn canonical(state: &State) -> String {
    let c = lookup_str(state, "canonical_url");
    if c.is_empty() { format!("{}/", lookup_str(state, "site_url")) } else { c }
}

/// `<script type="application/ld+json">` with the same JSON layout as Python's
/// json.dumps(ensure_ascii=False) and `< > &` escaped.
pub fn jsonld(data: &serde_json::Value) -> Value {
    let json = util::python_json(data).replace('<', "\\u003C").replace('>', "\\u003E").replace('&', "\\u0026");
    Value::from_safe_string(format!("<script type=\"application/ld+json\">{json}</script>"))
}

fn webapp_jsonld(state: &State, name: String, description: String, category: Option<String>) -> Value {
    jsonld(&serde_json::json!({
        "@context": "https://schema.org",
        "@type": "WebApplication",
        "name": name,
        "description": description,
        "url": canonical(state),
        "applicationCategory": category.unwrap_or_else(|| "UtilitiesApplication".into()),
        "operatingSystem": "Any",
        "browserRequirements": "Requires JavaScript",
        "inLanguage": "ko",
        "isAccessibleForFree": true,
        "offers": {"@type": "Offer", "price": "0", "priceCurrency": "KRW"},
    }))
}

/// A program to install, as opposed to a tool on the page. `version` is left
/// out while no release is known.
fn softwareapp_jsonld(state: &State, name: String, description: String, os: String, version: Option<String>) -> Value {
    let mut data = serde_json::json!({
        "@context": "https://schema.org",
        "@type": "SoftwareApplication",
        "name": name,
        "description": description,
        "url": canonical(state),
        "applicationCategory": "MultimediaApplication",
        "operatingSystem": os,
        "isAccessibleForFree": true,
        "offers": {"@type": "Offer", "price": "0", "priceCurrency": "KRW"},
    });
    if let Some(version) = version {
        data["softwareVersion"] = version.into();
    }
    jsonld(&data)
}

fn website_jsonld(state: &State) -> Value {
    jsonld(&serde_json::json!({
        "@context": "https://schema.org",
        "@type": "WebSite",
        "name": "Unlucky Strike",
        "alternateName": ["언럭키 스트라이크", "unluckystrike.com"],
        "url": format!("{}/", lookup_str(state, "site_url")),
        "inLanguage": "ko",
    }))
}

fn blogposting_jsonld(state: &State, post: Value) -> Value {
    let site = lookup_str(state, "site_url");
    let image = match attr_str(&post, "image") {
        path if path.is_empty() => format!("{site}/static/images/unluckystrike_og.png"),
        path => format!("{site}{path}"),
    };
    jsonld(&serde_json::json!({
        "@context": "https://schema.org",
        "@type": "BlogPosting",
        "headline": util::truncate_chars(&attr_str(&post, "title"), 110),
        "image": image,
        "description": attr_str(&post, "description"),
        "url": canonical(state),
        "mainEntityOfPage": canonical(state),
        "datePublished": attr_str(&post, "created_on_iso"),
        "dateModified": attr_str(&post, "last_modified_iso"),
        "author": {"@type": "Person", "name": attr_str(&post, "author_name")},
        "publisher": {"@type": "Organization", "name": "Unlucky Strike", "url": format!("{site}/")},
        "inLanguage": "ko",
    }))
}

fn breadcrumb_jsonld(state: &State, category: Value, tool: Option<Value>) -> Value {
    let site = lookup_str(state, "site_url");
    let mut items =
        vec![("홈".to_string(), format!("{site}/")), (attr_str(&category, "title"), format!("{site}{}", attr_str(&category, "url")))];
    if let Some(tool) = tool.filter(|t| !t.is_undefined() && !t.is_none()) {
        items.push((attr_str(&tool, "title"), format!("{site}{}", attr_str(&tool, "url"))));
    }
    let list: Vec<serde_json::Value> = items
        .into_iter()
        .enumerate()
        .map(|(i, (name, url))| serde_json::json!({"@type": "ListItem", "position": i + 1, "name": name, "item": url}))
        .collect();
    jsonld(&serde_json::json!({
        "@context": "https://schema.org",
        "@type": "BreadcrumbList",
        "itemListElement": list,
    }))
}

/// FAQPage for the question/answer pairs shown on a tool page (`q`, `a` keys).
/// The visible FAQ and this markup come from the same list in `_tool_guide.html`.
fn faqpage_jsonld(items: Value) -> Result<Value, Error> {
    let mut entities = Vec::new();
    for item in items.try_iter()? {
        let (q, a) = (attr_str(&item, "q"), attr_str(&item, "a"));
        if q.is_empty() || a.is_empty() {
            return Err(Error::new(ErrorKind::InvalidOperation, "faq item needs q and a"));
        }
        entities.push(serde_json::json!({
            "@type": "Question",
            "name": q,
            "acceptedAnswer": {"@type": "Answer", "text": a},
        }));
    }
    Ok(jsonld(&serde_json::json!({
        "@context": "https://schema.org",
        "@type": "FAQPage",
        "inLanguage": "ko",
        "mainEntity": entities,
    })))
}

/// Parse the string forms the handlers put in contexts: "YYYY-MM-DD" or
/// RFC 3339 with offset (already converted to KST).
fn parse_when(value: &str) -> Option<DateTime<FixedOffset>> {
    if let Ok(dt) = DateTime::parse_from_rfc3339(value) {
        return Some(dt);
    }
    let date = NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()?;
    let naive: NaiveDateTime = date.and_hms_opt(0, 0, 0)?;
    Some(naive.and_local_timezone(FixedOffset::east_opt(9 * 3600)?).single()?)
}

/// Subset of Django's date format characters.
pub fn format_date(dt: &DateTime<FixedOffset>, fmt: &str) -> String {
    let mut out = String::new();
    let mut chars = fmt.chars();
    while let Some(c) = chars.next() {
        match c {
            'Y' => {
                let _ = write!(out, "{:04}", dt.year());
            }
            'y' => {
                let _ = write!(out, "{:02}", dt.year() % 100);
            }
            'm' => {
                let _ = write!(out, "{:02}", dt.month());
            }
            'n' => {
                let _ = write!(out, "{}", dt.month());
            }
            'd' => {
                let _ = write!(out, "{:02}", dt.day());
            }
            'j' => {
                let _ = write!(out, "{}", dt.day());
            }
            'H' => {
                let _ = write!(out, "{:02}", dt.hour());
            }
            'G' => {
                let _ = write!(out, "{}", dt.hour());
            }
            'i' => {
                let _ = write!(out, "{:02}", dt.minute());
            }
            's' => {
                let _ = write!(out, "{:02}", dt.second());
            }
            '\\' => {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn date_filter(value: Value, fmt: Option<String>) -> String {
    if value.is_undefined() || value.is_none() {
        return String::new();
    }
    let fmt = fmt.unwrap_or_else(|| "Y년 n월 j일".to_string());
    match parse_when(&value.to_string()) {
        Some(dt) => format_date(&dt, &fmt),
        None => String::new(),
    }
}

/// Django's `default`: use the fallback for any falsy value.
fn default_filter(value: Value, other: Option<Value>) -> Value {
    if value.is_undefined() || !value.is_true() { other.unwrap_or_else(|| Value::from("")) } else { value }
}

fn floatformat_filter(value: Value, places: Option<i64>) -> String {
    let places = places.unwrap_or(-1);
    let text = value.to_string();
    let Ok(dec) = text.parse::<rust_decimal::Decimal>() else { return String::new() };
    if places < 0 {
        // Django: one decimal place, dropped when it would be ".0".
        let rounded = dec.round_dp_with_strategy(1, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
        if rounded.fract().is_zero() { format!("{}", rounded.trunc()) } else { format!("{:.1}", rounded) }
    } else {
        let places = places as u32;
        let rounded = dec.round_dp_with_strategy(places, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
        format!("{:.*}", places as usize, rounded)
    }
}

/// 8028 -> "8,028". Anything that is not a whole number passes through unchanged.
fn comma_filter(value: Value) -> String {
    let text = value.to_string();
    text.parse::<i64>().map(crate::lotto::comma).unwrap_or(text)
}

fn truncatewords_filter(value: Value, count: usize) -> String {
    let text = value.to_string();
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() > count { format!("{} …", words[..count].join(" ")) } else { words.join(" ") }
}

pub fn ctx<T: Serialize>(value: T) -> Value {
    Value::from(Serde(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn django_filters() {
        assert_eq!(floatformat_filter(Value::from("1380.500000"), Some(2)), "1380.50");
        assert_eq!(floatformat_filter(Value::from("3.250000"), Some(2)), "3.25");
        assert_eq!(floatformat_filter(Value::from("2.00"), None), "2");
        assert_eq!(comma_filter(Value::from(8028)), "8,028");
        assert_eq!(comma_filter(Value::from(-1562000)), "-1,562,000");
        assert_eq!(comma_filter(Value::from("-")), "-");
        assert_eq!(truncatewords_filter(Value::from("a b  c d"), 2), "a b …");
        let dt = parse_when("2026-12-06T09:05:00+09:00").unwrap();
        assert_eq!(format_date(&dt, "Y.m.d H:i"), "2026.12.06 09:05");
        assert_eq!(format_date(&dt, "Y년 n월 j일"), "2026년 12월 6일");
        assert_eq!(date_filter(Value::from("2026-01-02"), Some("m.d".into())), "01.02");
    }

    #[test]
    fn static_urls_follow_file_content() {
        let dir = std::env::temp_dir().join(format!("us-static-{}", uuid::Uuid::new_v4()));
        for sub in ["css", "projects/js", "images", "vendor/tinymce"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        for file in ["css/a.css", "projects/js/b.js", "images/logo.svg", "vendor/tinymce/tinymce.min.js"] {
            std::fs::write(dir.join(file), "one").unwrap();
        }
        for debug in [false, true] {
            std::fs::write(dir.join("css/a.css"), "one").unwrap();
            let config = Config { static_dir: dir.clone(), debug, ..Config::from_env() };
            let before = StaticVersions::new(&config);
            let css = before.url("css/a.css");
            assert!(css.starts_with("/static/css/a.css?v=") && css.len() == "/static/css/a.css?v=".len() + 8, "{css}");
            assert!(before.url("projects/js/b.js").starts_with("/static/projects/js/b.js?v="));
            // Indexed images, TinyMCE and missing files keep the plain URL.
            for path in ["images/logo.svg", "vendor/tinymce/tinymce.min.js", "css/missing.css"] {
                assert_eq!(before.url(path), format!("/static/{path}"));
            }
            assert_eq!(StaticVersions::new(&config).url("css/a.css"), css, "same content, same URL");
            std::fs::write(dir.join("css/a.css"), "two").unwrap();
            assert_ne!(StaticVersions::new(&config).url("css/a.css"), css, "new content, new URL");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// `static()` adds the version itself; a hand-written one would only go stale.
    #[test]
    fn templates_have_no_manual_versions() {
        fn walk(dir: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                if entry.path().is_dir() {
                    walk(&entry.path(), found);
                } else if std::fs::read_to_string(entry.path()).unwrap().contains("}}?v=") {
                    found.push(entry.path().display().to_string());
                }
            }
        }
        let mut found = Vec::new();
        walk(Path::new("templates"), &mut found);
        assert!(found.is_empty(), "remove ?v= after static() in {found:?}");
    }

    #[test]
    fn faq_jsonld() {
        let items = ctx(serde_json::json!([{"q": "1평은 몇 ㎡인가요?", "a": "약 3.3058㎡입니다 <b>"}]));
        let html = faqpage_jsonld(items).unwrap().to_string();
        assert!(html.starts_with("<script type=\"application/ld+json\">"));
        assert!(html.contains("\"@type\": \"FAQPage\""));
        assert!(html.contains("\"name\": \"1평은 몇 ㎡인가요?\""));
        assert!(html.contains("\\u003Cb\\u003E"));
        assert!(faqpage_jsonld(ctx(serde_json::json!([{"q": "x"}]))).is_err());
    }
}

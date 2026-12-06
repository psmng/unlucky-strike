use std::sync::LazyLock;

use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use regex::Regex;

pub static KST: LazyLock<Tz> = LazyLock::new(|| chrono_tz::Asia::Seoul);

/// Django's escape(): & < > " '
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(c),
        }
    }
    out
}

/// Django's strip_tags (close enough for meta descriptions).
pub fn strip_tags(s: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->|<[^>]*>").unwrap());
    TAG.replace_all(s, "").into_owned()
}

/// Django's Truncator(text).chars(n): at most n characters including "…".
pub fn truncate_chars(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Timestamp in KST for templates, e.g. "2026-12-06T15:00:00+09:00".
pub fn kst(dt: &DateTime<Utc>) -> String {
    dt.with_timezone(&*KST).to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// Python's datetime.isoformat() for an aware UTC datetime.
pub fn py_isoformat_utc(dt: &DateTime<Utc>) -> String {
    let micros = dt.timestamp_subsec_micros();
    if micros == 0 {
        dt.format("%Y-%m-%dT%H:%M:%S+00:00").to_string()
    } else {
        format!("{}.{:06}+00:00", dt.format("%Y-%m-%dT%H:%M:%S"), micros)
    }
}

pub fn today_kst() -> chrono::NaiveDate {
    Utc::now().with_timezone(&*KST).date_naive()
}

/// JSON text laid out like Python's json.dumps(..., ensure_ascii=False):
/// ", " between items and ": " after keys.
pub fn python_json(value: &serde_json::Value) -> String {
    use serde::Serialize;
    struct PyFormatter;
    impl serde_json::ser::Formatter for PyFormatter {
        fn begin_array_value<W: ?Sized + std::io::Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
            if first { Ok(()) } else { w.write_all(b", ") }
        }
        fn begin_object_key<W: ?Sized + std::io::Write>(&mut self, w: &mut W, first: bool) -> std::io::Result<()> {
            if first { Ok(()) } else { w.write_all(b", ") }
        }
        fn begin_object_value<W: ?Sized + std::io::Write>(&mut self, w: &mut W) -> std::io::Result<()> {
            w.write_all(b": ")
        }
    }
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, PyFormatter);
    value.serialize(&mut ser).expect("json");
    String::from_utf8(buf).expect("utf8")
}

/// Escape `%`/`_` for a LIKE/ILIKE pattern and wrap in `%...%`.
pub fn like_contains(s: &str) -> String {
    let escaped = s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
    format!("%{escaped}%")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_json_layout() {
        let v = serde_json::json!({"a": 1, "b": [1, 2], "c": "한"});
        assert_eq!(python_json(&v), r#"{"a": 1, "b": [1, 2], "c": "한"}"#);
    }

    #[test]
    fn truncation() {
        assert_eq!(truncate_chars("abcdef", 4), "abc…");
        assert_eq!(truncate_chars("abc", 4), "abc");
    }
}

//! URL table in the same order and with the same patterns as the old Django
//! urls.py files, so every public address (including trailing-slash quirks)
//! stays exactly the same.
//!
//! Patterns use Django's converter syntax: `<int:pk>`, `<slug:x>`, `<str:x>`
//! and bare `<x>` (= str). Matching runs on the percent-decoded path, as in
//! Django, and `reverse` percent-encodes arguments like `django.urls.reverse`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;

/// (name, pattern). Names follow Django's `namespace:name` convention.
pub const ROUTES: &[(&str, &str)] = &[
    // home
    ("home_index", ""),
    ("home_about", "about"),
    ("home_contact", "contact"),
    ("home_privacy", "privacy"),
    // blog
    ("blog_index", "blog/"),
    ("blog_detail", "blog/<int:pk>"),
    ("blog_category", "blog/<category>"),
    // gallery
    ("gallery:gallery_index", "gallery/"),
    ("gallery:photo_upload", "gallery/upload/"),
    // str, not slug: album slugs made in admin keep Korean letters.
    ("gallery:gallery_detail", "gallery/album/<str:slug>/"),
    ("gallery:post_detail", "gallery/post/<int:pk>/"),
    ("gallery:post_like", "gallery/post/<int:pk>/like/"),
    ("gallery:tagged_photos", "gallery/tag/<str:name>/"),
    ("gallery:api_photos", "gallery/api/photos/"),
    // projects (order matters: `<project>` has no trailing slash)
    ("project_index", "projects/"),
    ("finance_dashboard", "projects/finance/"),
    // Merged into the hub; kept as a 301, not in the sitemap.
    ("finance_monitor", "projects/finance/monitor/"),
    ("puzzle_arcade", "projects/puzzle-arcade/"),
    ("gathering_tools", "projects/gathering-tools/"),
    ("game_2048", "projects/puzzle-arcade/2048/"),
    ("game_minesweeper", "projects/puzzle-arcade/minesweeper/"),
    ("game_memory", "projects/puzzle-arcade/memory/"),
    ("game_solitaire", "projects/puzzle-arcade/solitaire/"),
    ("image_compressor", "projects/image-compressor/"),
    ("pdf_tools", "projects/pdf-tools/"),
    ("hwp_converter", "projects/hwp-converter/"),
    ("character_counter", "projects/character-counter/"),
    ("regex_tester", "projects/regex-tester/"),
    ("date_calculator", "projects/date-calculator/"),
    ("unit_converter", "projects/unit-converter/"),
    ("percentage_calculator", "projects/percentage-calculator/"),
    ("loan_calculator", "projects/loan-calculator/"),
    ("bmi_calculator", "projects/bmi-calculator/"),
    ("salary_calculator", "projects/salary-calculator/"),
    ("salary_table", "projects/salary-calculator/table/"),
    ("salary_amount", "projects/salary-calculator/<int:manwon>/"),
    ("savings_calculator", "projects/savings-calculator/"),
    ("severance_calculator", "projects/severance-calculator/"),
    ("hourly_wage_calculator", "projects/hourly-wage-calculator/"),
    ("unemployment_benefit_calculator", "projects/unemployment-benefit-calculator/"),
    ("age_calculator", "projects/age-calculator/"),
    ("vat_calculator", "projects/vat-calculator/"),
    ("pyeong_calculator", "projects/pyeong-calculator/"),
    ("prepayment_fee_calculator", "projects/prepayment-fee-calculator/"),
    ("year_end_tax_calculator", "projects/year-end-tax-calculator/"),
    ("rent_conversion_calculator", "projects/rent-conversion-calculator/"),
    ("acquisition_tax_calculator", "projects/acquisition-tax-calculator/"),
    ("car_tax_calculator", "projects/car-tax-calculator/"),
    ("brokerage_fee_calculator", "projects/brokerage-fee-calculator/"),
    ("public_holidays", "projects/public-holidays/"),
    ("exchange_rate", "projects/exchange-rate/"),
    ("exchange_rate_currency", "projects/exchange-rate/<slug:currency>/"),
    ("real_exchange_rate", "projects/real-exchange-rate/"),
    ("world_house_prices", "projects/world-house-prices/"),
    ("interest_rates", "projects/interest-rates/"),
    ("us_interest_rates", "projects/us-interest-rates/"),
    ("us_economy", "projects/us-economy/"),
    ("finance_calendar", "projects/finance-calendar/"),
    ("ipo", "projects/ipo/"),
    ("ipo_detail", "projects/ipo/<slug:corp_code>/"),
    ("apt_subscription", "projects/apt-subscription/"),
    ("apt_subscription_detail", "projects/apt-subscription/<slug:pblanc_no>/"),
    ("apt_trade", "projects/apt-trade/"),
    ("apt_trade_region", "projects/apt-trade/<slug:code>/"),
    ("apt_complex", "projects/apt-trade/<slug:code>/<int:complex>/"),
    ("my_apt", "projects/my-apt/"),
    ("my_apt_lookup", "projects/api/my-apt/"),
    ("stock_index", "projects/stock-index/"),
    ("stock_index_detail", "projects/stock-index/<slug:index>/"),
    ("oil_price", "projects/oil-price/"),
    ("gold_price", "projects/gold-price/"),
    ("deposit_rates", "projects/deposit-rates/"),
    ("savings_rates", "projects/savings-rates/"),
    ("mortgage_rates", "projects/mortgage-rates/"),
    ("jeonse_loan_rates", "projects/jeonse-loan-rates/"),
    ("credit_loan_rates", "projects/credit-loan-rates/"),
    ("exchange_rate_amount", "projects/exchange-rate/<slug:currency>/<int:amount>/"),
    ("lotto_number_generator", "projects/lotto-number-generator/"),
    ("lotto_results", "projects/lotto-results/"),
    ("webcam_test", "projects/webcam-test/"),
    ("lunar_converter", "projects/lunar-converter/"),
    ("lunar_converter_year", "projects/lunar-converter/<int:year>/"),
    ("moving_days", "projects/moving-days/"),
    ("moving_days_year", "projects/moving-days/<int:year>/"),
    ("solar_terms", "projects/solar-terms/"),
    ("solar_terms_year", "projects/solar-terms/<int:year>/"),
    ("cd_pressing_decoder", "projects/cd-pressing-decoder/"),
    ("incoming", "projects/incoming/"),
    ("saju_test", "projects/saju-personality-test/"),
    ("saju_type", "projects/saju-personality-test/<slug:kind>/"),
    // Taken down in 2026-12; kept as 301s, not in the sitemap.
    ("birth_economy", "projects/birth-economy/"),
    ("birth_economy_year", "projects/birth-economy/<int:year>/"),
    ("jinx_lab", "projects/jinx-lab/"),
    ("jinx_day", "projects/jinx-lab/day/<slug:day>/"),
    ("jinx_detail", "projects/jinx-lab/<slug:jinx>/"),
    ("project_detail", "projects/<project>"),
    ("etf", "projects/etf/"),
    ("etf_detail", "projects/etf/<str:ticker>/"),
    // Moved to /admin/system/ (admin only); kept as a 301, not in the sitemap.
    ("system_monitoring", "projects/system-monitoring/"),
    // site
    ("tools_index", "tools/"),
    ("tools_category", "tools/<slug:category>/"),
    ("site_search", "search/"),
    ("sitemap", "sitemap.xml"),
    ("robots_txt", "robots.txt"),
    ("ads_txt", "ads.txt"),
    ("sitemap_section", "sitemap-<slug:section>.xml"),
    ("indexnow_key", "<slug:key>.txt"),
    // admin (replaces Django admin)
    ("admin:index", "admin/"),
    ("admin:login", "admin/login/"),
    ("admin:logout", "admin/logout/"),
    ("admin:password", "admin/password/"),
    ("admin:upload_image", "admin/upload-image/"),
    ("admin:analytics", "admin/analytics/"),
    ("admin:system", "admin/system/"),
    ("admin:system_live", "admin/system/live/"),
    ("admin:system_jobs", "admin/system/jobs/"),
    ("admin:system_job", "admin/system/jobs/<slug:job>/"),
    ("admin:system_job_run", "admin/system/jobs/<slug:job>/run/"),
    ("admin:post_trash", "admin/posts/trash/"),
    ("admin:post_restore", "admin/posts/<int:pk>/restore/"),
    ("admin:post_purge", "admin/posts/<int:pk>/purge/"),
    ("admin:post_history", "admin/posts/<int:pk>/history/"),
    ("admin:post_version", "admin/posts/<int:pk>/history/<int:rev>/"),
    ("admin:post_revert", "admin/posts/<int:pk>/history/<int:rev>/revert/"),
    ("admin:list", "admin/<slug:resource>/"),
    ("admin:bulk_delete", "admin/<slug:resource>/delete/"),
    ("admin:add", "admin/<slug:resource>/add/"),
    ("admin:change", "admin/<slug:resource>/<int:pk>/change/"),
    ("admin:delete", "admin/<slug:resource>/<int:pk>/delete/"),
];

/// Pages under /projects/ that the sitemap lists: every named route without
/// arguments, except API routes (same rule as the old ProjectViewSitemap).
/// Old public URLs that only redirect now.
const REDIRECT_ONLY: &[&str] = &["system_monitoring", "finance_monitor", "birth_economy", "jinx_lab"];

pub fn project_sitemap_routes() -> Vec<&'static str> {
    ROUTES
        .iter()
        .filter(|(n, p)| p.starts_with("projects/") && !p.contains('<') && !p.starts_with("projects/api/") && !REDIRECT_ONLY.contains(n))
        .map(|(n, _)| *n)
        .collect()
}

struct Compiled {
    name: &'static str,
    regex: Regex,
    params: Vec<String>,
}

static COMPILED: LazyLock<Vec<Compiled>> = LazyLock::new(|| {
    let token = Regex::new(r"<(?:(\w+):)?(\w+)>").unwrap();
    ROUTES
        .iter()
        .map(|(name, pattern)| {
            let mut re = String::from("^");
            let mut params = Vec::new();
            let mut last = 0;
            for cap in token.captures_iter(pattern) {
                let m = cap.get(0).unwrap();
                re.push_str(&regex::escape(&pattern[last..m.start()]));
                let conv = cap.get(1).map(|c| c.as_str()).unwrap_or("str");
                re.push_str(match conv {
                    "int" => "([0-9]+)",
                    "slug" => "([-a-zA-Z0-9_]+)",
                    "path" => "(.+)",
                    _ => "([^/]+)",
                });
                params.push(cap[2].to_string());
                last = m.end();
            }
            re.push_str(&regex::escape(&pattern[last..]));
            re.push('$');
            Compiled { name, regex: Regex::new(&re).unwrap(), params }
        })
        .collect()
});

#[derive(Clone, Debug, Default)]
pub struct Resolved {
    /// Full name, e.g. `gallery:post_detail`.
    pub name: &'static str,
    /// Positional arguments in pattern order (decoded).
    pub args: Vec<String>,
    pub params: Vec<(String, String)>,
}

impl Resolved {
    pub fn url_name(&self) -> &'static str {
        self.name.rsplit(':').next().unwrap_or(self.name)
    }
    pub fn namespace(&self) -> &'static str {
        match self.name.rsplit_once(':') {
            Some((ns, _)) => ns,
            None => "",
        }
    }
    pub fn param(&self, key: &str) -> &str {
        self.params.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).unwrap_or("")
    }
}

/// Resolve a decoded path (with leading '/').
pub fn resolve(path: &str) -> Option<Resolved> {
    let path = path.strip_prefix('/')?;
    for route in COMPILED.iter() {
        if let Some(caps) = route.regex.captures(path) {
            let args: Vec<String> = caps.iter().skip(1).map(|m| m.unwrap().as_str().to_string()).collect();
            let params = route.params.iter().cloned().zip(args.iter().cloned()).collect();
            return Some(Resolved { name: route.name, args, params });
        }
    }
    None
}

/// Characters Django's reverse() leaves unescaped: unreserved, RFC 3986
/// sub-delims and "/~:@".
const REVERSE_ENCODE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'!')
    .remove(b'$')
    .remove(b'&')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')')
    .remove(b'*')
    .remove(b'+')
    .remove(b',')
    .remove(b';')
    .remove(b'=')
    .remove(b'/')
    .remove(b':')
    .remove(b'@');

pub fn encode_path(s: &str) -> String {
    utf8_percent_encode(s, REVERSE_ENCODE).to_string()
}

/// `<converter:name>` placeholders in a route pattern.
static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<(?:\w+:)?\w+>").unwrap());

/// Results of [`reverse`] by (name, args). The route table is fixed, so a
/// result never changes. Every page asks for dozens of URLs (menu, catalog,
/// footer) and building one costs a full `resolve`, which on the Raspberry Pi
/// added up to most of the page time. Capped so URLs built from arbitrary
/// arguments cannot grow it without bound.
static REVERSE_CACHE: LazyLock<Mutex<HashMap<(String, Vec<String>), Option<String>>>> = LazyLock::new(Default::default);
const REVERSE_CACHE_MAX: usize = 4096;

/// Django's `reverse()`: the URL for a route name and its positional
/// arguments, or None when they do not match the pattern.
pub fn reverse(name: &str, args: &[String]) -> Option<String> {
    let key = (name.to_string(), args.to_vec());
    if let Some(hit) = REVERSE_CACHE.lock().unwrap().get(&key) {
        return hit.clone();
    }
    let url = reverse_uncached(name, args);
    let mut cache = REVERSE_CACHE.lock().unwrap();
    if cache.len() < REVERSE_CACHE_MAX {
        cache.insert(key, url.clone());
    }
    url
}

fn reverse_uncached(name: &str, args: &[String]) -> Option<String> {
    let (_, pattern) = ROUTES.iter().find(|(n, _)| *n == name)?;
    let mut out = String::from("/");
    let mut last = 0;
    let mut i = 0;
    for m in TOKEN.find_iter(pattern) {
        out.push_str(&pattern[last..m.start()]);
        out.push_str(&encode_path(args.get(i)?));
        i += 1;
        last = m.end();
    }
    if i != args.len() {
        return None;
    }
    out.push_str(&pattern[last..]);
    // Check the result resolves back to the same route, as Django does.
    let decoded = percent_encoding::percent_decode_str(&out).decode_utf8().ok()?;
    match resolve(&decoded) {
        Some(r) if r.name == name => Some(out),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_like_django() {
        assert_eq!(resolve("/").unwrap().name, "home_index");
        assert_eq!(resolve("/blog/12").unwrap().name, "blog_detail");
        assert_eq!(resolve("/blog/파이썬").unwrap().args, vec!["파이썬"]);
        assert_eq!(resolve("/projects/lottery").unwrap().name, "project_detail");
        assert_eq!(resolve("/projects/etf").unwrap().name, "project_detail");
        assert_eq!(resolve("/projects/etf/").unwrap().name, "etf");
        assert_eq!(resolve("/projects/etf/SCHD/").unwrap().name, "etf_detail");
        assert!(resolve("/about/").is_none());
        assert!(resolve("/projects/finance").unwrap().name == "project_detail");
        assert!(resolve("/projects/nope/").is_none(), "unknown slugs stay 404, not redirected");
    }

    #[test]
    fn reverses_and_encodes() {
        assert_eq!(reverse("blog_category", &["파이썬".into()]).unwrap(), "/blog/%ED%8C%8C%EC%9D%B4%EC%8D%AC");
        assert_eq!(reverse("gallery:post_like", &["0".into()]).unwrap(), "/gallery/post/0/like/");
        assert_eq!(reverse("project_detail", &["open-webcam-test".into()]).unwrap(), "/projects/open-webcam-test");
        assert!(reverse("blog_detail", &["abc".into()]).is_none());
    }
}

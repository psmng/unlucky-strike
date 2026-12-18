//! /sitemap.xml is a sitemap index that points to one sitemap per section
//! (/sitemap-<section>.xml), so Search Console and 네이버 서치어드바이저 report
//! indexing per section (blog, tools, finance, templated pages ...). The URLs,
//! priorities and lastmod values are the same as the old single sitemap.
//! [`collect`] is also what the IndexNow job submits.

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::app::{AppError, HandlerResult, Req, Shared, text};
use crate::catalog;
use crate::routes::{self, encode_path};
use crate::util::{KST, escape_html};

/// Sitemap sections in index order: (slug in /sitemap-<slug>.xml, what it holds).
pub const SECTIONS: &[(&str, &str)] = &[
    ("pages", "home, about, tool and category indexes"),
    ("blog", "blog posts and blog categories"),
    ("gallery", "public photo posts and albums that have them"),
    ("tools", "tool and finance pages without arguments"),
    ("finance", "per-currency exchange rates, stock indices, IPOs, ETF dividends"),
    ("exchange-amounts", "per-amount exchange rate pages"),
    ("salary", "per-salary take-home pay pages"),
    ("real-estate", "apartment subscription notices and per-district trade prices"),
    ("apt-complexes", "per-complex apartment trade prices (the indexed complexes only)"),
    ("lotto-rounds", "로또 당첨번호 per round"),
    ("originals", "saju types and jinx pages"),
    ("birth-years", "경제 출생증명서 per year"),
    ("lunar-years", "음력 달력 per year"),
];

pub struct Entry {
    pub section: &'static str,
    pub loc: String,
    pub lastmod: Option<String>,
    changefreq: &'static str,
    priority: &'static str,
}

impl Entry {
    /// An entry with the default change frequency and priority (tests).
    pub fn new(section: &'static str, loc: String, lastmod: Option<String>) -> Self {
        Entry { section, loc, lastmod, changefreq: "weekly", priority: "0.5" }
    }
}

/// Every sitemap URL, in sitemap order, tagged with its section.
pub async fn collect(db: &PgPool, site: &str) -> anyhow::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = Vec::new();
    let day = |t: &Option<DateTime<Utc>>| t.map(|t| t.with_timezone(&*KST).format("%Y-%m-%d").to_string());

    let posts: Vec<(i64, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT id::int8, last_modified FROM blog_post WHERE status = 1 ORDER BY created_on DESC, id DESC")
            .fetch_all(db)
            .await?;
    for (id, modified) in &posts {
        entries.push(Entry {
            section: "blog",
            loc: format!("{site}/blog/{id}"),
            lastmod: day(modified),
            changefreq: "weekly",
            priority: "0.6",
        });
    }
    let categories: Vec<(String, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT name, last_modified FROM blog_category ORDER BY id").fetch_all(db).await?;
    for (name, modified) in &categories {
        entries.push(Entry {
            section: "blog",
            loc: format!("{site}/blog/{}", encode_path(name)),
            lastmod: day(modified),
            changefreq: "weekly",
            priority: "0.6",
        });
    }
    // Public photo posts that have a photo, and the albums holding them.
    let photo_posts: Vec<(i64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT p.id::int8, p.updated_at FROM gallery_post p
         WHERE p.is_public AND EXISTS (SELECT 1 FROM gallery_photo ph WHERE ph.post_id = p.id)
         ORDER BY p.created_at DESC, p.id DESC",
    )
    .fetch_all(db)
    .await?;
    for (id, modified) in &photo_posts {
        entries.push(Entry {
            section: "gallery",
            loc: format!("{site}{}", routes::reverse("gallery:post_detail", &[id.to_string()]).unwrap()),
            lastmod: day(&Some(*modified)),
            changefreq: "monthly",
            priority: "0.4",
        });
    }
    let albums: Vec<(String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT g.slug, max(p.updated_at) FROM gallery_gallery g JOIN gallery_post p ON p.gallery_id = g.id AND p.is_public
         WHERE EXISTS (SELECT 1 FROM gallery_photo ph WHERE ph.post_id = p.id)
         GROUP BY g.id, g.slug ORDER BY max(p.created_at) DESC",
    )
    .fetch_all(db)
    .await?;
    for (slug, modified) in &albums {
        let Some(path) = routes::reverse("gallery:gallery_detail", &[slug.clone()]) else { continue };
        entries.push(Entry {
            section: "gallery",
            loc: format!("{site}{path}"),
            lastmod: day(&Some(*modified)),
            changefreq: "weekly",
            priority: "0.4",
        });
    }
    for name in
        ["home_index", "home_about", "home_contact", "home_privacy", "project_index", "tools_index", "blog_index", "gallery:gallery_index"]
    {
        entries.push(Entry {
            section: "pages",
            loc: format!("{site}{}", routes::reverse(name, &[]).unwrap()),
            lastmod: None,
            changefreq: "daily",
            priority: "0.5",
        });
    }
    // project_index is already listed above.
    for name in routes::project_sitemap_routes().into_iter().filter(|n| *n != "project_index") {
        entries.push(Entry {
            section: "tools",
            loc: format!("{site}{}", routes::reverse(name, &[]).unwrap()),
            lastmod: None,
            changefreq: "weekly",
            priority: "0.7",
        });
    }
    // Per-currency exchange rate pages that have data (empty ones are noindex).
    // Latest date per currency through the (metric, observed_on) index, one
    // row each, instead of grouping every stored fx observation.
    let metrics: Vec<String> = crate::fx::CURRENCIES.iter().map(|c| c.metric()).collect();
    let rates: Vec<(String, chrono::NaiveDate)> = sqlx::query_as(
        "SELECT m.metric, o.observed_on FROM unnest($1::text[]) AS m(metric)
         CROSS JOIN LATERAL (SELECT observed_on FROM projects_macroobservation
                             WHERE metric = m.metric ORDER BY observed_on DESC LIMIT 1) o",
    )
    .bind(&metrics)
    .fetch_all(db)
    .await?;
    for cur in crate::fx::CURRENCIES {
        if let Some((_, latest)) = rates.iter().find(|(m, _)| *m == cur.metric()) {
            entries.push(Entry {
                section: "finance",
                loc: format!("{site}{}", cur.view().url),
                lastmod: Some(latest.to_string()),
                changefreq: "daily",
                priority: "0.7",
            });
            // Only amounts with search demand; the rest are noindex (fx::INDEXED_AMOUNTS).
            for amount in cur.amounts.iter().filter(|a| cur.indexes_amount(**a)) {
                entries.push(Entry {
                    section: "exchange-amounts",
                    loc: format!("{site}{}", cur.amount_url(*amount)),
                    lastmod: Some(latest.to_string()),
                    changefreq: "daily",
                    priority: "0.5",
                });
            }
        }
    }
    // Stock index pages that have data.
    let indices: Vec<(String, chrono::NaiveDate)> = sqlx::query_as(
        "SELECT metric, max(observed_on) FROM projects_macroobservation WHERE metric IN ('mk_kospi', 'mk_kosdaq') GROUP BY metric",
    )
    .fetch_all(db)
    .await?;
    for ix in crate::handlers::markets::INDICES {
        if let Some((_, latest)) = indices.iter().find(|(m, _)| m == ix.metric) {
            entries.push(Entry {
                section: "finance",
                loc: format!("{site}{}", routes::reverse("stock_index_detail", &[ix.slug.to_string()]).unwrap()),
                lastmod: Some(latest.to_string()),
                changefreq: "daily",
                priority: "0.7",
            });
        }
    }
    // One page per ETF with at least one distribution (lastmod = latest entered payment).
    let etfs: Vec<(String, chrono::NaiveDate)> = sqlx::query_as(
        "SELECT e.ticker, max(d.paid_date) FROM projects_etf e JOIN projects_dividend d ON d.etf_id = e.id GROUP BY e.ticker ORDER BY e.ticker",
    )
    .fetch_all(db)
    .await?;
    for (ticker, latest) in &etfs {
        entries.push(Entry {
            section: "finance",
            loc: format!("{site}{}", routes::reverse("etf_detail", std::slice::from_ref(ticker)).unwrap()),
            lastmod: Some((*latest).min(crate::util::today_kst()).to_string()),
            changefreq: "weekly",
            priority: "0.6",
        });
    }
    // One page per stored IPO (kept after the subscription ends).
    let ipos: Vec<(String, DateTime<Utc>)> =
        sqlx::query_as("SELECT corp_code, max(updated_at) FROM projects_ipoevent GROUP BY corp_code ORDER BY corp_code")
            .fetch_all(db)
            .await?;
    for (corp_code, updated) in &ipos {
        entries.push(Entry {
            section: "finance",
            loc: format!("{site}{}", routes::reverse("ipo_detail", &[corp_code.clone()]).unwrap()),
            lastmod: day(&Some(*updated)),
            changefreq: "weekly",
            priority: "0.6",
        });
    }
    // One page per 청약 notice (kept after it closes).
    let subs: Vec<(String, DateTime<Utc>)> =
        sqlx::query_as("SELECT pblanc_no, fetched_at FROM projects_aptsubscription ORDER BY notice_date DESC NULLS LAST, pblanc_no")
            .fetch_all(db)
            .await?;
    for (id, fetched) in &subs {
        entries.push(Entry {
            section: "real-estate",
            loc: format!("{site}{}", routes::reverse("apt_subscription_detail", std::slice::from_ref(id)).unwrap()),
            lastmod: day(&Some(*fetched)),
            changefreq: "weekly",
            priority: "0.6",
        });
    }
    // One page per 청약 공급지역 with a notice in the last year (others are noindex).
    let areas: Vec<(String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT area_name, max(fetched_at) FROM projects_aptsubscription
         WHERE coalesce(receipt_end, receipt_start, special_end) >= current_date - 365 GROUP BY area_name",
    )
    .fetch_all(db)
    .await?;
    for (slug, name) in crate::handlers::realestate::AREAS {
        if let Some((_, fetched)) = areas.iter().find(|(n, _)| n == name) {
            entries.push(Entry {
                section: "real-estate",
                loc: format!("{site}{}", routes::reverse("apt_subscription_detail", &[slug.to_string()]).unwrap()),
                lastmod: day(&Some(*fetched)),
                changefreq: "daily",
                priority: "0.7",
            });
        }
    }
    // One page per current 시군구 with trades (empty ones are noindex, retired
    // codes redirect or point to their successors).
    let districts: Vec<(String, DateTime<Utc>)> = sqlx::query_as(
        "SELECT m.region_code, max(m.fetched_at) FROM projects_apttrade_month m JOIN projects_region r ON r.code = m.region_code
         WHERE m.trades > 0 AND r.active GROUP BY m.region_code ORDER BY m.region_code",
    )
    .fetch_all(db)
    .await?;
    for (code, fetched) in &districts {
        entries.push(Entry {
            section: "real-estate",
            loc: format!("{site}{}", routes::reverse("apt_trade_region", std::slice::from_ref(code)).unwrap()),
            lastmod: day(&Some(*fetched)),
            changefreq: "daily",
            priority: "0.6",
        });
    }
    // One page per busy 아파트 단지 (`jobs::apt_complex` picks them; the other
    // complex pages are noindex and left out on purpose).
    let complexes: Vec<(String, i32, DateTime<Utc>)> = sqlx::query_as(
        "SELECT c.region_code, c.id, c.changed_at FROM projects_aptcomplex c JOIN projects_region r ON r.code = c.region_code AND r.active
         WHERE c.indexed AND c.summary IS NOT NULL ORDER BY c.trades_12m DESC, c.id",
    )
    .fetch_all(db)
    .await?;
    for (code, id, changed) in &complexes {
        entries.push(Entry {
            section: "apt-complexes",
            loc: format!("{site}{}", crate::handlers::aptcomplex::url(code, *id)),
            lastmod: day(&Some(*changed)),
            changefreq: "weekly",
            priority: "0.6",
        });
    }
    // One 로또 당첨번호 page per collected round, newest first.
    let rounds: Vec<(i32, DateTime<Utc>)> =
        sqlx::query_as("SELECT round, changed_at FROM projects_lottodraw ORDER BY round DESC").fetch_all(db).await?;
    for (i, (round, changed)) in rounds.iter().enumerate() {
        entries.push(Entry {
            section: "lotto-rounds",
            loc: format!("{site}{}", crate::handlers::lotto::round_url(*round)),
            lastmod: day(&Some(*changed)),
            changefreq: if i < 2 { "weekly" } else { "yearly" },
            priority: if i < 4 { "0.7" } else { "0.4" },
        });
    }
    // One page per salary ("연봉 4000 실수령액"), computed without data.
    for manwon in crate::salary::page_amounts() {
        entries.push(Entry {
            section: "salary",
            loc: format!("{site}{}", crate::salary::page_url(manwon)),
            lastmod: None,
            changefreq: "monthly",
            priority: "0.5",
        });
    }
    // One page per 사주 type (일간).
    for dm in &crate::saju::DAY_MASTERS {
        entries.push(Entry {
            section: "originals",
            loc: format!("{site}{}", routes::reverse("saju_type", &[dm.slug.to_string()]).unwrap()),
            lastmod: None,
            changefreq: "monthly",
            priority: "0.6",
        });
    }
    // One 음력 달력 page per solar year, computed without data.
    for year in crate::handlers::lunar::page_years() {
        entries.push(Entry {
            section: "lunar-years",
            loc: format!("{site}{}", crate::handlers::lunar::year_url(year)),
            lastmod: None,
            changefreq: "yearly",
            priority: "0.4",
        });
    }
    // One 경제 출생증명서 page per year that has consumer price data.
    let years: Vec<(i32,)> = sqlx::query_as(
        "SELECT DISTINCT extract(year FROM observed_on)::int4 FROM projects_macroobservation WHERE metric = 'lh_cpi' ORDER BY 1",
    )
    .fetch_all(db)
    .await?;
    let today = crate::util::today_kst();
    for (year,) in years.into_iter().filter(|(y,)| crate::birth::years(today).contains(y)) {
        entries.push(Entry {
            section: "birth-years",
            loc: format!("{site}{}", routes::reverse("birth_economy_year", &[year.to_string()]).unwrap()),
            lastmod: None,
            changefreq: "monthly",
            priority: "0.6",
        });
    }
    // 징크스 연구소: one page per jinx, once daily KOSPI is in. The 366 day pages
    // (/projects/jinx-lab/day/<MM-DD>/) are noindex and left out on purpose.
    let kospi_days: Option<(chrono::NaiveDate,)> =
        sqlx::query_as("SELECT max(observed_on) FROM projects_macroobservation WHERE metric = $1 HAVING max(observed_on) IS NOT NULL")
            .bind(crate::jinx::DAILY_METRIC)
            .fetch_optional(db)
            .await?;
    if let Some((latest,)) = kospi_days {
        for j in crate::jinx::JINXES {
            entries.push(Entry {
                section: "originals",
                loc: format!("{site}{}", routes::reverse("jinx_detail", &[j.slug.to_string()]).unwrap()),
                lastmod: Some(latest.to_string()),
                changefreq: "weekly",
                priority: "0.6",
            });
        }
    }
    for category in catalog::CATEGORIES {
        entries.push(Entry {
            section: "pages",
            loc: format!("{site}{}", category.url()),
            lastmod: None,
            changefreq: "weekly",
            priority: "0.6",
        });
    }

    Ok(entries)
}

const XML_HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";

/// /sitemap.xml: the index of the section sitemaps, each with its newest lastmod.
pub async fn sitemap(app: &Shared, _req: Req) -> HandlerResult {
    let site = &app.config.site_url;
    let entries = collect(&app.db, site).await?;
    let mut xml = format!("{XML_HEAD}<sitemapindex xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    for (slug, _) in SECTIONS {
        let in_section = entries.iter().filter(|e| e.section == *slug);
        if in_section.clone().next().is_none() {
            continue;
        }
        xml.push_str(&format!("<sitemap><loc>{site}/sitemap-{slug}.xml</loc>"));
        if let Some(lastmod) = in_section.filter_map(|e| e.lastmod.as_deref()).max() {
            xml.push_str(&format!("<lastmod>{lastmod}</lastmod>"));
        }
        xml.push_str("</sitemap>\n");
    }
    xml.push_str("</sitemapindex>\n");
    Ok(text("application/xml", xml))
}

/// /sitemap-<section>.xml
pub async fn section(app: &Shared, req: Req) -> HandlerResult {
    let slug = req.route.param("section");
    let Some((slug, _)) = SECTIONS.iter().find(|(s, _)| *s == slug) else {
        return Err(AppError::NotFound);
    };
    let entries = collect(&app.db, &app.config.site_url).await?;
    let mut xml =
        format!("{XML_HEAD}<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n");
    for e in entries.into_iter().filter(|e| e.section == *slug) {
        xml.push_str("<url><loc>");
        xml.push_str(&escape_html(&e.loc));
        xml.push_str("</loc>");
        if let Some(lastmod) = e.lastmod {
            xml.push_str(&format!("<lastmod>{lastmod}</lastmod>"));
        }
        xml.push_str(&format!("<changefreq>{}</changefreq><priority>{}</priority></url>\n", e.changefreq, e.priority));
    }
    xml.push_str("</urlset>\n");
    Ok(text("application/xml", xml))
}

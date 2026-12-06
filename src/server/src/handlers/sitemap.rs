//! /sitemap.xml with the same sections, order and priorities as the old
//! Django sitemaps (blog, category, static, projects, tools).

use chrono::{DateTime, Utc};

use crate::app::{HandlerResult, Req, Shared, text};
use crate::catalog;
use crate::routes::{self, encode_path};
use crate::util::{KST, escape_html};

struct Entry {
    loc: String,
    lastmod: Option<String>,
    changefreq: &'static str,
    priority: &'static str,
}

pub async fn sitemap(app: &Shared, _req: Req) -> HandlerResult {
    let site = &app.config.site_url;
    let mut entries: Vec<Entry> = Vec::new();
    let day = |t: &Option<DateTime<Utc>>| t.map(|t| t.with_timezone(&*KST).format("%Y-%m-%d").to_string());

    let posts: Vec<(i64, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT id::int8, last_modified FROM blog_post WHERE status = 1 ORDER BY created_on DESC, id DESC")
            .fetch_all(&app.db)
            .await?;
    for (id, modified) in &posts {
        entries.push(Entry { loc: format!("{site}/blog/{id}"), lastmod: day(modified), changefreq: "weekly", priority: "0.6" });
    }
    let categories: Vec<(String, Option<DateTime<Utc>>)> =
        sqlx::query_as("SELECT name, last_modified FROM blog_category ORDER BY id").fetch_all(&app.db).await?;
    for (name, modified) in &categories {
        entries.push(Entry {
            loc: format!("{site}/blog/{}", encode_path(name)),
            lastmod: day(modified),
            changefreq: "weekly",
            priority: "0.6",
        });
    }
    for name in
        ["home_index", "home_about", "home_contact", "home_privacy", "project_index", "tools_index", "blog_index", "gallery:gallery_index"]
    {
        entries.push(Entry {
            loc: format!("{site}{}", routes::reverse(name, &[]).unwrap()),
            lastmod: None,
            changefreq: "daily",
            priority: "0.5",
        });
    }
    // project_index is already listed above.
    for name in routes::project_sitemap_routes().into_iter().filter(|n| *n != "project_index") {
        entries.push(Entry {
            loc: format!("{site}{}", routes::reverse(name, &[]).unwrap()),
            lastmod: None,
            changefreq: "weekly",
            priority: "0.7",
        });
    }
    // Per-currency exchange rate pages that have data (empty ones are noindex).
    let rates: Vec<(String, chrono::NaiveDate)> =
        sqlx::query_as("SELECT metric, max(observed_on) FROM projects_macroobservation WHERE metric LIKE 'fx\\_%' GROUP BY metric")
            .fetch_all(&app.db)
            .await?;
    for cur in crate::fx::CURRENCIES {
        if let Some((_, latest)) = rates.iter().find(|(m, _)| *m == cur.metric()) {
            entries.push(Entry {
                loc: format!("{site}{}", cur.view().url),
                lastmod: Some(latest.to_string()),
                changefreq: "daily",
                priority: "0.7",
            });
            for amount in cur.amounts {
                entries.push(Entry {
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
    .fetch_all(&app.db)
    .await?;
    for ix in crate::handlers::markets::INDICES {
        if let Some((_, latest)) = indices.iter().find(|(m, _)| m == ix.metric) {
            entries.push(Entry {
                loc: format!("{site}{}", routes::reverse("stock_index_detail", &[ix.slug.to_string()]).unwrap()),
                lastmod: Some(latest.to_string()),
                changefreq: "daily",
                priority: "0.7",
            });
        }
    }
    // One page per stored IPO (kept after the subscription ends).
    let ipos: Vec<(String, DateTime<Utc>)> =
        sqlx::query_as("SELECT corp_code, max(updated_at) FROM projects_ipoevent GROUP BY corp_code ORDER BY corp_code")
            .fetch_all(&app.db)
            .await?;
    for (corp_code, updated) in &ipos {
        entries.push(Entry {
            loc: format!("{site}{}", routes::reverse("ipo_detail", &[corp_code.clone()]).unwrap()),
            lastmod: day(&Some(*updated)),
            changefreq: "weekly",
            priority: "0.6",
        });
    }
    // One page per salary ("연봉 4000 실수령액"), computed without data.
    for manwon in crate::salary::page_amounts() {
        entries.push(Entry {
            loc: format!("{site}{}", crate::salary::page_url(manwon)),
            lastmod: None,
            changefreq: "monthly",
            priority: "0.5",
        });
    }
    // One page per 사주 type (일간).
    for dm in &crate::saju::DAY_MASTERS {
        entries.push(Entry {
            loc: format!("{site}{}", routes::reverse("saju_type", &[dm.slug.to_string()]).unwrap()),
            lastmod: None,
            changefreq: "monthly",
            priority: "0.6",
        });
    }
    // One 경제 출생증명서 page per year that has consumer price data.
    let years: Vec<(i32,)> = sqlx::query_as(
        "SELECT DISTINCT extract(year FROM observed_on)::int4 FROM projects_macroobservation WHERE metric = 'lh_cpi' ORDER BY 1",
    )
    .fetch_all(&app.db)
    .await?;
    let today = crate::util::today_kst();
    for (year,) in years.into_iter().filter(|(y,)| crate::birth::years(today).contains(y)) {
        entries.push(Entry {
            loc: format!("{site}{}", routes::reverse("birth_economy_year", &[year.to_string()]).unwrap()),
            lastmod: None,
            changefreq: "monthly",
            priority: "0.6",
        });
    }
    // 징크스 연구소: one page per jinx and per calendar day, once daily KOSPI is in.
    let kospi_days: Option<(chrono::NaiveDate,)> =
        sqlx::query_as("SELECT max(observed_on) FROM projects_macroobservation WHERE metric = $1 HAVING max(observed_on) IS NOT NULL")
            .bind(crate::jinx::DAILY_METRIC)
            .fetch_optional(&app.db)
            .await?;
    if let Some((latest,)) = kospi_days {
        for j in crate::jinx::JINXES {
            entries.push(Entry {
                loc: format!("{site}{}", routes::reverse("jinx_detail", &[j.slug.to_string()]).unwrap()),
                lastmod: Some(latest.to_string()),
                changefreq: "weekly",
                priority: "0.6",
            });
        }
        for (m, d) in crate::jinx::all_days() {
            entries.push(Entry {
                loc: format!("{site}{}", routes::reverse("jinx_day", &[crate::jinx::day_slug(m, d)]).unwrap()),
                lastmod: None,
                changefreq: "monthly",
                priority: "0.5",
            });
        }
    }
    for category in catalog::CATEGORIES {
        entries.push(Entry { loc: format!("{site}{}", category.url()), lastmod: None, changefreq: "weekly", priority: "0.6" });
    }

    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" xmlns:xhtml=\"http://www.w3.org/1999/xhtml\">\n",
    );
    for e in entries {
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

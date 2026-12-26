pub mod admin;
pub mod almanac;
pub mod analytics;
pub mod aptcomplex;
pub mod blog;
pub mod cdcode;
pub mod econcalendar;
pub mod etf;
pub mod finance;
pub mod gallery;
pub mod holidays;
pub mod home;
pub mod ipo;
pub mod jobs;
pub mod logins;
pub mod lotto;
pub mod lunar;
pub mod markets;
pub mod monitor;
pub mod myapt;
pub mod posts;
pub mod priceindex;
pub mod products;
pub mod projects;
pub mod rates;
pub mod realestate;
pub mod releases;
pub mod saju;
pub mod salary;
pub mod sitemap;
pub mod system;
pub mod useconomy;
pub mod worldfx;
pub mod worldhousing;

use serde::Serialize;

use crate::app::{AppError, HandlerResult, Req, Shared};

pub async fn route(app: &Shared, req: Req) -> HandlerResult {
    let name = req.route.name;
    if let Some(admin_name) = name.strip_prefix("admin:") {
        return admin::route(app, req, admin_name).await;
    }
    match name {
        "home_index" => home::index(app, req).await,
        "home_about" => home::page(app, req, "about.html").await,
        "home_contact" => home::page(app, req, "contact.html").await,
        "home_privacy" => home::page(app, req, "privacy.html").await,
        "site_search" => home::search(app, req).await,
        "robots_txt" => home::plain(app, "robots.txt", "text/plain"),
        "ads_txt" => home::plain(app, "ads.txt", "text/plain"),
        "sitemap" => sitemap::sitemap(app, req).await,
        "sitemap_section" => sitemap::section(app, req).await,
        "indexnow_key" => {
            if req.route.param("key") == app.config.indexnow_key {
                Ok(crate::app::text("text/plain; charset=utf-8", app.config.indexnow_key.clone()))
            } else {
                Err(AppError::NotFound)
            }
        }

        "blog_index" => blog::list(app, req, None).await,
        "blog_category" => {
            let category = req.route.param("category").to_string();
            blog::list(app, req, Some(category)).await
        }
        "blog_detail" => blog::detail(app, req).await,

        "gallery:gallery_index" => gallery::index(app, req).await,
        "gallery:photo_upload" => gallery::upload(app, req).await,
        "gallery:gallery_detail" => gallery::album(app, req).await,
        "gallery:post_detail" => gallery::post_detail(app, req).await,
        "gallery:post_like" => gallery::post_like(app, req).await,
        "gallery:tagged_photos" => gallery::tagged(app, req).await,
        "gallery:api_photos" => gallery::api_photos(app, req).await,

        "tools_index" => home::page(app, req, "tools_index.html").await,
        "tools_category" => projects::tools_category(app, req).await,
        "project_index" => home::page(app, req, "project_index.html").await,
        "system_monitoring" => projects::system_monitoring_moved(),
        "project_detail" => projects::project_detail(app, req).await,
        "finance_dashboard" => finance::dashboard(app, req).await,
        "finance_monitor" => monitor::moved(),
        "exchange_rate" => finance::exchange_rates(app, req).await,
        "exchange_rate_currency" => finance::exchange_rate(app, req).await,
        "real_exchange_rate" => worldfx::page(app, req).await,
        "world_house_prices" => worldhousing::page(app, req).await,
        "exchange_rate_amount" => finance::exchange_rate_amount(app, req).await,
        "salary_table" => salary::table(app, req).await,
        "salary_amount" => salary::amount(app, req).await,
        "public_holidays" => holidays::page(app, req).await,
        "lotto_number_generator" => lotto::generator(app, req).await,
        "lotto_results" => lotto::results(app, req).await,
        "lunar_converter" => lunar::index(app, req).await,
        "cd_pressing_decoder" => cdcode::index(app, req).await,
        "incoming" => releases::incoming(app, req).await,
        "lunar_converter_year" => lunar::year(app, req).await,
        "moving_days" => almanac::moving_index(app, req).await,
        "moving_days_year" => almanac::moving_year(app, req).await,
        "solar_terms" => almanac::terms_index(app, req).await,
        "solar_terms_year" => almanac::terms_year(app, req).await,
        "saju_test" => saju::index(app, req).await,
        "saju_type" => saju::kind(app, req).await,
        "birth_economy" | "jinx_lab" | "jinx_detail" | "jinx_day" => projects::originals_removed(),
        "birth_economy_year" => projects::birth_year_removed(&req),
        "interest_rates" => rates::page(app, req).await,
        "us_interest_rates" => rates::us_page(app, req).await,
        "us_economy" => useconomy::page(app, req).await,
        "finance_calendar" => econcalendar::page(app, req).await,
        "ipo" => ipo::index(app, req).await,
        "ipo_detail" => ipo::detail(app, req).await,
        "apt_subscription" => realestate::subscriptions(app, req).await,
        "apt_subscription_detail" => realestate::subscription(app, req).await,
        "apt_trade" => realestate::trades_hub(app, req).await,
        "apt_trade_region" => realestate::trades_region(app, req).await,
        "apt_complex" => aptcomplex::page(app, req).await,
        "my_apt" => myapt::page(app, req).await,
        "my_apt_lookup" => myapt::lookup(app, req).await,
        "stock_index" => markets::stock_index(app, req).await,
        "stock_index_detail" => markets::stock_index_detail(app, req).await,
        "oil_price" => markets::oil_price(app, req).await,
        "gold_price" => markets::gold_price(app, req).await,
        "deposit_rates" => products::savings(app, req, &products::DEPOSIT).await,
        "savings_rates" => products::savings(app, req, &products::SAVING).await,
        "mortgage_rates" => products::loans(app, req, &products::MORTGAGE).await,
        "jeonse_loan_rates" => products::loans(app, req, &products::RENT).await,
        "credit_loan_rates" => products::loans(app, req, &products::CREDIT).await,
        "etf" => etf::list(app, req).await,
        "etf_detail" => etf::detail(app, req).await,
        other => match projects::static_template(other) {
            Some(template) => home::page(app, req, template).await,
            None => Err(AppError::NotFound),
        },
    }
}

/// Page of a list, with the attributes the templates use (Django's Page).
#[derive(Serialize, Clone, Debug)]
pub struct PageInfo {
    pub number: i64,
    pub num_pages: i64,
    pub count: i64,
    pub has_previous: bool,
    pub has_next: bool,
    pub has_other_pages: bool,
    pub previous_page_number: i64,
    pub next_page_number: i64,
}

impl PageInfo {
    pub fn new(number: i64, count: i64, per_page: i64) -> Self {
        let num_pages = ((count + per_page - 1) / per_page).max(1);
        PageInfo {
            number,
            num_pages,
            count,
            has_previous: number > 1,
            has_next: number < num_pages,
            has_other_pages: num_pages > 1,
            previous_page_number: number - 1,
            next_page_number: number + 1,
        }
    }
    pub fn offset(&self, per_page: i64) -> i64 {
        (self.number - 1) * per_page
    }
}

/// Django ListView paging: missing page = 1, "last" = last page, anything
/// else that is not a valid page number is a 404.
pub fn strict_page(raw: Option<&str>, count: i64, per_page: i64) -> Result<PageInfo, AppError> {
    let num_pages = ((count + per_page - 1) / per_page).max(1);
    let number = match raw {
        None => 1,
        Some("last") => num_pages,
        Some(p) => p.trim().parse::<i64>().map_err(|_| AppError::NotFound)?,
    };
    if number < 1 || number > num_pages {
        return Err(AppError::NotFound);
    }
    Ok(PageInfo::new(number, count, per_page))
}

/// Django Paginator.get_page(): invalid input = first page, too large = last.
pub fn lenient_page(raw: Option<&str>, count: i64, per_page: i64) -> PageInfo {
    let num_pages = ((count + per_page - 1) / per_page).max(1);
    let number = match raw.and_then(|p| p.trim().parse::<i64>().ok()) {
        Some(n) if n < 1 => num_pages,
        Some(n) if n > num_pages => num_pages,
        Some(n) => n,
        None => 1,
    };
    PageInfo::new(number, count, per_page)
}

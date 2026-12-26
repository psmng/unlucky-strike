use serde_json::json;

use crate::app::{AppError, HandlerResult, Req, Shared, redirect, render};
use crate::catalog;
use crate::handlers::home;

/// Route name -> template for pages without server-side data.
pub fn static_template(name: &str) -> Option<&'static str> {
    Some(match name {
        "puzzle_arcade" => "puzzle-arcade.html",
        "gathering_tools" => "gathering-tools.html",
        "game_2048" => "game-2048.html",
        "game_minesweeper" => "game-minesweeper.html",
        "game_memory" => "game-memory.html",
        "game_solitaire" => "game-solitaire.html",
        "image_compressor" => "image-compressor.html",
        "pdf_tools" => "pdf-tools.html",
        "hwp_converter" => "hwp-converter.html",
        "character_counter" => "character-counter.html",
        "regex_tester" => "regex-tester.html",
        "date_calculator" => "date-calculator.html",
        "unit_converter" => "unit-converter.html",
        "percentage_calculator" => "percentage-calculator.html",
        "loan_calculator" => "loan-calculator.html",
        "bmi_calculator" => "bmi-calculator.html",
        "salary_calculator" => "salary-calculator.html",
        "savings_calculator" => "savings-calculator.html",
        "severance_calculator" => "severance-calculator.html",
        "hourly_wage_calculator" => "hourly-wage-calculator.html",
        "unemployment_benefit_calculator" => "unemployment-benefit-calculator.html",
        "age_calculator" => "age-calculator.html",
        "vat_calculator" => "vat-calculator.html",
        "pyeong_calculator" => "pyeong-calculator.html",
        "prepayment_fee_calculator" => "prepayment-fee-calculator.html",
        "year_end_tax_calculator" => "year-end-tax-calculator.html",
        "rent_conversion_calculator" => "rent-conversion-calculator.html",
        "acquisition_tax_calculator" => "acquisition-tax-calculator.html",
        "car_tax_calculator" => "car-tax-calculator.html",
        "brokerage_fee_calculator" => "brokerage-fee-calculator.html",
        "webcam_test" => "webcam-test.html",
        _ => return None,
    })
}

/// Legacy /projects/<project> pages (no trailing slash).
pub async fn project_detail(app: &Shared, req: Req) -> HandlerResult {
    let project = req.route.param("project").to_string();
    match project.as_str() {
        "cognitive-services"
        | "image-processing"
        | "object-detection"
        | "raspberry-pi-lab"
        | "deep-learning-for-advanced-driver-assistance-system-applications" => {
            let template = format!("{project}.html");
            home::page(app, req, &template).await
        }
        // Old pages moved to keyword URLs with a trailing slash.
        "lottery" => moved("lotto_number_generator"),
        "open-webcam-test" => moved("webcam_test"),
        "exchange-rate" => moved("exchange_rate"),
        "etf" => crate::handlers::etf::list(app, req).await,
        "system-monitoring" => system_monitoring_moved(),
        // `/projects/<slug>` without the slash would otherwise 404 for every
        // tool page (`<project>` matches first, so APPEND_SLASH never runs).
        _ => match crate::routes::resolve(&format!("{}/", req.path)) {
            Some(r) if r.name != "project_detail" => {
                let mut location = format!("{}/", req.raw_path);
                if let Some(q) = &req.raw_query {
                    location.push('?');
                    location.push_str(q);
                }
                Ok(redirect(&location, true))
            }
            _ => Err(AppError::NotFound),
        },
    }
}

fn moved(name: &str) -> HandlerResult {
    Ok(redirect(&crate::routes::reverse(name, &[]).expect("known route"), true))
}

pub async fn tools_category(app: &Shared, req: Req) -> HandlerResult {
    let slug = req.route.param("category");
    // 개발 도구 was merged into 문서·도구 in 2026-12.
    if slug == "developer" {
        return Ok(redirect("/tools/documents/", true));
    }
    let category = catalog::category_by_slug(slug).ok_or(AppError::NotFound)?;
    render(app, &req, "tools_category.html", json!({"category": category.view()})).await
}

/// The old public server status page now lives in the admin
/// (/admin/system/), so host details are no longer public. Visitors and
/// search engines go to the Raspberry Pi project page instead.
pub fn system_monitoring_moved() -> HandlerResult {
    Ok(redirect("/projects/raspberry-pi-lab", true))
}

/// 경제 출생증명서 and 징크스 연구소 were taken down in 2026-12: most of what they
/// showed was index history that a site with ads may not use.
pub fn originals_removed() -> HandlerResult {
    Ok(redirect("/tools/originals/", true))
}

/// Their per-year pages go on to the 음력 달력 of the same year.
pub fn birth_year_removed(req: &Req) -> HandlerResult {
    let year: i32 = req.route.param("year").parse().map_err(|_| AppError::NotFound)?;
    if !(1965..=2050).contains(&year) {
        return Err(AppError::NotFound);
    }
    Ok(redirect(&crate::handlers::lunar::year_url(year), true))
}

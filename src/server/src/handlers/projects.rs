use serde_json::json;

use crate::app::{AppError, HandlerResult, Req, Shared, json as json_response, redirect, render};
use crate::catalog;
use crate::handlers::{finance, home};
use crate::sysinfo;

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
        "capital_gains_tax_calculator" => "capital-gains-tax-calculator.html",
        "brokerage_fee_calculator" => "brokerage-fee-calculator.html",
        "lotto_number_generator" => "lotto-number-generator.html",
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
        "etf" => finance::etf_list(app, req).await,
        "system-monitoring" => system_monitoring(app, req).await,
        _ => Err(AppError::NotFound),
    }
}

fn moved(name: &str) -> HandlerResult {
    Ok(redirect(&crate::routes::reverse(name, &[]).expect("known route"), true))
}

pub async fn tools_category(app: &Shared, req: Req) -> HandlerResult {
    let category = catalog::category_by_slug(req.route.param("category")).ok_or(AppError::NotFound)?;
    render(app, &req, "tools_category.html", json!({"category": category.view()})).await
}

pub async fn system_monitoring(app: &Shared, req: Req) -> HandlerResult {
    let s = sysinfo::snapshot(&app.config.vmstat_log);
    render(
        app,
        &req,
        "system-monitoring.html",
        json!({
            "cpu_percent": sysinfo::round(s.cpu_percent, 1),
            "memory_percent": sysinfo::round(s.memory_percent, 1),
            "memory_used": sysinfo::round(s.memory_used_gb, 2),
            "memory_total": sysinfo::round(s.memory_total_gb, 2),
            "disk_percent": sysinfo::round(s.disk_percent, 1),
            "disk_used": sysinfo::round(s.disk_used_gb, 2),
            "disk_total": sysinfo::round(s.disk_total_gb, 2),
            "net_sent": sysinfo::round(s.net_sent_mb, 2),
            "net_recv": sysinfo::round(s.net_recv_mb, 2),
            "uptime": s.uptime,
        }),
    )
    .await
}

pub async fn system_monitoring_api(app: &Shared, _req: Req) -> HandlerResult {
    let s = sysinfo::snapshot(&app.config.vmstat_log);
    Ok(json_response(&json!({
        "cpu_percent": sysinfo::round(s.cpu_percent, 2),
        "memory_percent": sysinfo::round(s.memory_percent, 2),
        "memory_used": sysinfo::round(s.memory_used_gb, 2),
        "disk_percent": sysinfo::round(s.disk_percent, 2),
        "disk_used": sysinfo::round(s.disk_used_gb, 2),
        "net_sent": sysinfo::round(s.net_sent_mb, 2),
        "net_recv": sysinfo::round(s.net_recv_mb, 2),
    })))
}

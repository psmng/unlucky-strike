//! Financial product job: deposit, savings and loan products from the FSS
//! "금융상품 한눈에" open API (finlife.fss.or.kr), stored in
//! `projects_finproduct`. Each run replaces the products of every
//! (kind, group) it fetched completely; products that left the disclosure
//! are deleted then.

use std::collections::BTreeMap;

use serde_json::{Map, Value};
use sqlx::PgPool;

use super::get_json;

const API_URL: &str = "https://finlife.fss.or.kr/finlifeapi";

/// Product kinds: (kind, endpoint, groups fetched).
pub const KINDS: &[(&str, &str, &[&str])] = &[
    ("deposit", "depositProductsSearch.json", &[BANK, SAVINGS_BANK]),
    ("saving", "savingProductsSearch.json", &[BANK, SAVINGS_BANK]),
    ("mortgage", "mortgageLoanProductsSearch.json", &[BANK]),
    ("rent", "rentHouseLoanProductsSearch.json", &[BANK]),
    ("credit", "creditLoanProductsSearch.json", &[BANK]),
];

/// 권역 codes: banks and savings banks.
pub const BANK: &str = "020000";
pub const SAVINGS_BANK: &str = "030300";

const MAX_PAGES: u32 = 20;

#[derive(Debug, PartialEq)]
pub struct Product {
    pub company_code: String,
    pub product_code: String,
    pub company: String,
    pub name: String,
    pub disclosed_month: String,
    pub base: Value,
    pub options: Vec<Value>,
}

#[derive(Debug, PartialEq)]
pub struct Page {
    pub products: Vec<Product>,
    pub max_page: u32,
}

fn text(row: &Map<String, Value>, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// One page of a product search. Options are joined to their product by
/// (fin_co_no, fin_prdt_cd).
pub fn parse_page(payload: &Map<String, Value>) -> Result<Page, String> {
    let result = payload.get("result").and_then(|r| r.as_object()).ok_or("FINLIFE returned an invalid response.")?;
    let code = text(result, "err_cd");
    if code != "000" {
        let safe: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
        return Err(format!("FINLIFE returned status {}.", if safe.is_empty() { "unknown" } else { &safe }));
    }
    let max_page = text(result, "max_page_no").parse::<u32>().unwrap_or(1).max(1);
    let list = |key: &str| -> Vec<&Map<String, Value>> {
        result.get(key).and_then(|l| l.as_array()).map(|a| a.iter().filter_map(|v| v.as_object()).collect()).unwrap_or_default()
    };
    let mut options: BTreeMap<(String, String), Vec<Value>> = BTreeMap::new();
    for row in list("optionList") {
        options.entry((text(row, "fin_co_no"), text(row, "fin_prdt_cd"))).or_default().push(Value::Object(row.clone()));
    }
    let products = list("baseList")
        .into_iter()
        .filter_map(|row| {
            let key = (text(row, "fin_co_no"), text(row, "fin_prdt_cd"));
            if key.0.is_empty() || key.1.is_empty() {
                return None;
            }
            Some(Product {
                company: text(row, "kor_co_nm"),
                name: text(row, "fin_prdt_nm"),
                disclosed_month: text(row, "dcls_month").chars().take(6).collect(),
                base: Value::Object(row.clone()),
                options: options.remove(&key).unwrap_or_default(),
                company_code: key.0,
                product_code: key.1,
            })
        })
        .collect();
    Ok(Page { products, max_page })
}

async fn fetch_group(http: &reqwest::Client, key: &str, endpoint: &str, group: &str) -> anyhow::Result<Vec<Product>> {
    let url = format!("{API_URL}/{endpoint}");
    let mut products = Vec::new();
    let mut page = 1;
    loop {
        let params = [("auth", key.to_string()), ("topFinGrpNo", group.to_string()), ("pageNo", page.to_string())];
        let payload = get_json(http, &url, &params, "FINLIFE").await.map_err(anyhow::Error::msg)?;
        let parsed = parse_page(&payload).map_err(anyhow::Error::msg)?;
        products.extend(parsed.products);
        if page >= parsed.max_page || page >= MAX_PAGES {
            return Ok(products);
        }
        page += 1;
    }
}

async fn save_group(db: &PgPool, kind: &str, group: &str, products: &[Product]) -> anyhow::Result<()> {
    let mut tx = db.begin().await?;
    let started: (chrono::DateTime<chrono::Utc>,) = sqlx::query_as("SELECT now()").fetch_one(&mut *tx).await?;
    for p in products {
        sqlx::query(
            "INSERT INTO projects_finproduct
                (kind, group_code, company_code, product_code, company, name, disclosed_month, base, options, fetched_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8::jsonb, $9::jsonb, now())
             ON CONFLICT (kind, company_code, product_code) DO UPDATE SET
                group_code = EXCLUDED.group_code, company = EXCLUDED.company, name = EXCLUDED.name,
                disclosed_month = EXCLUDED.disclosed_month, base = EXCLUDED.base, options = EXCLUDED.options,
                fetched_at = EXCLUDED.fetched_at",
        )
        .bind(kind)
        .bind(group)
        .bind(&p.company_code)
        .bind(&p.product_code)
        .bind(&p.company)
        .bind(&p.name)
        .bind(&p.disclosed_month)
        .bind(p.base.to_string())
        .bind(Value::Array(p.options.clone()).to_string())
        .execute(&mut *tx)
        .await?;
    }
    // now() is the transaction start, so rows saved above are not older than it.
    sqlx::query("DELETE FROM projects_finproduct WHERE kind = $1 AND group_code = $2 AND fetched_at < $3")
        .bind(kind)
        .bind(group)
        .bind(started.0)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// sync_financial_products. A group that fails keeps its previous rows.
pub async fn sync(db: &PgPool, http: &reqwest::Client, key: &str) -> anyhow::Result<()> {
    if key.is_empty() {
        anyhow::bail!("Missing required environment variable: FINLIFE_API_KEY");
    }
    let mut saved = 0;
    let mut failures = Vec::new();
    for (kind, endpoint, groups) in KINDS {
        for group in *groups {
            match fetch_group(http, key, endpoint, group).await {
                // An empty answer is more likely an outage than every product
                // disappearing; keep the old rows.
                Ok(products) if products.is_empty() => failures.push(format!("{kind}/{group}: no products returned")),
                Ok(products) => {
                    save_group(db, kind, group, &products).await?;
                    saved += products.len();
                }
                Err(e) => failures.push(format!("{kind}/{group}: {e}")),
            }
        }
    }
    println!("Saved {saved} financial product(s).");
    if !failures.is_empty() {
        anyhow::bail!("Financial product sync failed for {}", failures.join("; "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_products_with_options() {
        let payload = json!({"result": {
            "prdt_div": "D", "total_count": "2", "max_page_no": "1", "now_page_no": "1", "err_cd": "000", "err_msg": "정상",
            "baseList": [
                {"dcls_month": "202611", "fin_co_no": "0010001", "fin_prdt_cd": "WR0001B", "kor_co_nm": "우리은행", "fin_prdt_nm": "WON플러스예금", "join_way": "인터넷,스마트폰"},
                {"dcls_month": "202611", "fin_co_no": "0010002", "fin_prdt_cd": "X1", "kor_co_nm": "B은행", "fin_prdt_nm": "옵션 없음"}
            ],
            "optionList": [
                {"fin_co_no": "0010001", "fin_prdt_cd": "WR0001B", "intr_rate_type": "S", "save_trm": "12", "intr_rate": 2.8, "intr_rate2": 3.1},
                {"fin_co_no": "0010001", "fin_prdt_cd": "WR0001B", "intr_rate_type": "S", "save_trm": "6", "intr_rate": 2.5, "intr_rate2": 2.7}
            ]
        }});
        let page = parse_page(payload.as_object().unwrap()).unwrap();
        assert_eq!(page.max_page, 1);
        assert_eq!(page.products.len(), 2);
        assert_eq!(page.products[0].company, "우리은행");
        assert_eq!(page.products[0].options.len(), 2);
        assert!(page.products[1].options.is_empty());
        assert_eq!(page.products[0].disclosed_month, "202611");
    }

    #[test]
    fn reports_api_errors() {
        let payload = json!({"result": {"err_cd": "010", "err_msg": "미등록 인증키"}});
        assert_eq!(parse_page(payload.as_object().unwrap()).unwrap_err(), "FINLIFE returned status 010.");
        assert!(parse_page(json!({}).as_object().unwrap()).is_err());
    }
}

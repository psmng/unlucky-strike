//! End-to-end checks against a real PostgreSQL database.
//!
//! Set TEST_DATABASE_URL (e.g. postgres://postgres@127.0.0.1/us_test) to run;
//! the tests are skipped without it. The database is reset on every run.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;
use unluckystrike::{MIGRATOR, config::Config, router, state};

async fn app() -> Option<axum::Router> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    let mut config = Config::from_env();
    config.database_url = url;
    config.template_dir = concat!(env!("CARGO_MANIFEST_DIR"), "/templates").into();
    config.site_url = "https://unluckystrike.com".into();
    config.dart_api_key = String::new();
    config.media_dir = std::env::temp_dir().join("us-test-media");
    let db = unluckystrike::connect(&config).await.expect("db");
    for stmt in ["DROP SCHEMA public CASCADE", "CREATE SCHEMA public"] {
        sqlx::query(stmt).execute(&db).await.expect("reset");
    }
    MIGRATOR.run(&db).await.expect("migrate");
    for stmt in [
        "INSERT INTO auth_user (password, username, is_staff, is_superuser) VALUES ('pbkdf2_sha256$1000$salt1234$oFH9SHn1+HNLrYclRBe3YReZy/9STPF7fs8JtOh8qVI=', 'jo', true, true)",
        "INSERT INTO blog_category (name, created_on, last_modified) VALUES ('파이썬', now(), now())",
        "INSERT INTO blog_post (title, slug, author_id, body, created_on, last_modified, status) VALUES ('첫 글', 'first', 1, '<p>안녕하세요 <b>본문</b></p>', now(), now(), 1)",
        "INSERT INTO blog_post (title, slug, author_id, body, created_on, last_modified, status) VALUES ('초안', 'draft', 1, '', now(), now(), 0)",
        "INSERT INTO blog_post_categories (post_id, category_id) VALUES (1, 1)",
        "INSERT INTO projects_ipoevent (receipt_no, corp_code, company_name, subscription_start, subscription_end, payment_date,
           announcement_date, allotment_date, updated_at, corp_cls, details)
         VALUES ('20261201000001', '01234567', '테스트바이오', current_date + 3, current_date + 4, current_date + 6, NULL, current_date + 6, now(), 'E',
           '{\"securities\": [{\"kind\": \"기명식보통주\", \"count\": \"1000000\", \"face_value\": \"500\", \"price\": \"15000\", \"total\": \"15000000000\", \"method\": \"일반공모\"}],
             \"underwriters\": [{\"role\": \"대표\", \"name\": \"한국투자증권\", \"count\": \"700000\", \"amount\": \"10500000000\", \"fee\": \"\", \"method\": \"총액인수\"}],
             \"fund_usage\": [], \"sellers\": []}'),
                ('20250601000002', '07654321', '지난로보틱스', current_date - 200, current_date - 199, current_date - 197, NULL, NULL, now(), 'E', '{}')",
        "INSERT INTO projects_ipoevent (receipt_no, corp_code, company_name, subscription_start, subscription_end, payment_date, updated_at, corp_cls,
           details, withdrawn_on, terms_receipt, terms, result_receipt, result)
         SELECT no, corp, name, current_date + days, current_date + days + 1, current_date + days + 3, now(), 'E',
           '{\"securities\": [{\"kind\": \"보통주\", \"count\": \"2200000\", \"face_value\": \"500\", \"price\": \"8000\", \"total\": \"17600000000\", \"method\": \"일반공모\"}],
             \"underwriters\": [{\"role\": \"대표\", \"name\": \"삼성증권\", \"count\": \"2200000\", \"amount\": \"17600000000\", \"fee\": \"\", \"method\": \"총액인수\"}]}'::jsonb,
           current_date + gone, terms_no, terms::jsonb, result_no, result::jsonb
         FROM (VALUES
           ('20261201000003', '02000001', '확정전자', -9, NULL::int, '20261210000003',
            '{\"final\": true, \"price\": 6000, \"count\": 2000000, \"total\": 12000000000, \"band\": [8000, 11000]}', '20261216000003',
            '{\"price\": 6000, \"offered\": 500000, \"cases\": 31646, \"subscribed\": 20689110, \"allotted\": 500000, \"competition\": 41.38, \"lockup\": 42.93, \"listing\": \"2026-12-22\"}'),
           ('20261201000004', '02000002', '철회기전', 1, -1, '20261201000004', '{\"final\": false, \"price\": 8000, \"band\": [8000, 11000]}', '', '{}'),
           ('20261201000005', '02000003', '희망소재', 5, NULL, '20261201000005', '{\"final\": false, \"price\": 8000, \"band\": [8000, 11000]}', '', '{}')
         ) AS t(no, corp, name, days, gone, terms_no, terms, result_no, result)",
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT m, d::date, v + (d::date - current_date) / 1000.0, now()
         FROM (VALUES ('ir_base', 3.25), ('ir_ktb1', 2.6), ('ir_ktb2', 2.7), ('ir_ktb3', 2.8), ('ir_ktb5', 2.9), ('ir_ktb10', 3.0),
                      ('ir_ktb20', 3.05), ('ir_ktb30', 3.1)) AS t(m, v),
              generate_series(current_date - 399, current_date, interval '1 day') d",
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT 'ir_mortgage', (date_trunc('month', current_date) - make_interval(months => n))::date, 4.0 - n / 100.0, now()
         FROM generate_series(1, 24) n",
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT m, d::date, v + (d::date - current_date) / 1000.0, now()
         FROM (VALUES ('us_fed_upper', 3.75), ('us_fed_lower', 3.5), ('us_effr', 3.64), ('us_t3m', 3.7), ('us_t1y', 3.6),
                      ('us_t2y', 3.5), ('us_t5y', 3.7), ('us_t10y', 4.1), ('us_t30y', 4.7)) AS t(m, v),
              generate_series(current_date - 399, current_date, interval '1 day') d",
        "INSERT INTO projects_aptsubscription (pblanc_no, house_manage_no, category, house_name, area_name, address, house_kind, supply_kind,
           total_supply, notice_date, special_start, special_end, receipt_start, receipt_end, rank1_local, winner_date, move_in, builder,
           flags, models)
         VALUES ('2026000101', '2026000101', 'apt', '테스트 자이', '서울', '서울특별시 강남구 개포동 1', '민영', '분양주택', 120,
           current_date - 5, current_date + 3, current_date + 3, current_date + 3, current_date + 5, current_date + 4, current_date + 12,
           '202903', 'GS건설', '{\"투기과열지구\": true}',
           '[{\"type\": \"84.98A\", \"area\": \"112.5\", \"general\": 40, \"special\": 20, \"price\": 125000}]'),
                ('2026000102', '2026000102', 'remndr', '잔여 힐스', '경기', '경기도 화성시 동탄동 1', '무순위/잔여세대', '',
           5, current_date - 2, NULL, NULL, current_date + 1, current_date + 1, NULL, current_date + 6, '', '', '{}', NULL)",
        "INSERT INTO projects_aptsubscription (pblanc_no, house_manage_no, category, house_name, area_name, address, notice_date,
           receipt_start, receipt_end, rank1_local, winner_date, models, competition, scores, results_fetched_at)
         VALUES ('2026000050', '2026000050', 'apt', '지난 래미안', '서울', '서울특별시 강남구 대치동 1', current_date - 40,
           current_date - 30, current_date - 28, current_date - 29, current_date - 21,
           '[{\"type\": \"59.99A\", \"general\": 10, \"price\": 90000}]',
           '[{\"type\": \"59.99A\", \"supply\": 10, \"rank\": \"1\", \"area\": \"해당지역\", \"applications\": 1234, \"rate\": \"123.4\"}]',
           '[{\"type\": \"59.99A\", \"area\": \"해당지역\", \"low\": \"69\", \"high\": \"79\", \"avg\": \"72.5\"}]', now())",
        "INSERT INTO projects_apttrade (region_code, deal_date, apt_name, dong, jibun, area, floor, price, build_year, cancelled, direct)
         VALUES ('11680', current_date - 3, '은마', '대치동', '316', 84.43, 7, 285000, 1979, false, false),
                ('11680', current_date - 40, '래미안대치팰리스', '대치동', '1', 84.97, 20, 420000, 2015, false, false),
                ('11680', current_date - 41, '은마', '대치동', '316', 76.79, 3, 250000, 1979, true, false)",
        "INSERT INTO projects_apttrade_month (region_code, deal_month, trades, median_price, median_pyeong_price, fetched_at)
         VALUES ('11680', date_trunc('month', current_date)::date, 1, 285000, 11166, now()),
                ('11680', (date_trunc('month', current_date) - interval '1 month')::date, 1, 420000, 16337, now()),
                ('11680', (date_trunc('month', current_date) - interval '2 month')::date, 4, NULL, NULL, now())",
        "INSERT INTO projects_aptrent (region_code, deal_date, apt_name, dong, jibun, area, floor, deposit, monthly_rent, build_year,
           renewal, rr_used, pre_deposit, pre_monthly_rent, term)
         VALUES ('11680', current_date - 2, '래미안대치팰리스', '대치동', '1', 84.97, 12, 210000, 0, 2015, true, true, 200000, 0, '26.12~28.12'),
                ('11680', current_date - 35, '은마', '대치동', '316', 84.43, 5, 60000, 180, 1979, false, false, NULL, NULL, ''),
                ('11680', (date_trunc('month', current_date) - interval '15 days')::date, '은마', '대치동', '316', 76.79, 3, 215000, 0, 1979,
                 false, false, NULL, NULL, '')",
        "INSERT INTO projects_aptrent_month (region_code, deal_month, contracts, jeonse, median_jeonse, median_jeonse_pyeong, wolse,
           median_wolse_deposit, median_monthly_rent, renewals, rr_used, fetched_at)
         VALUES ('11680', date_trunc('month', current_date)::date, 1, 1, 210000, 8167, 0, NULL, NULL, 1, 1, now()),
                ('11680', (date_trunc('month', current_date) - interval '1 month')::date, 3, 2, 215000, 8300, 1, 60000, 180, 1, 0, now())",
        "UPDATE projects_region SET jeonse_ratio = 50.0, jeonse_ratio_pairs = 1 WHERE code = '11680'",
        // A busy complex: 14 trades in a year, so its page is indexable.
        "INSERT INTO projects_apttrade (region_code, deal_date, apt_name, dong, jibun, area, floor, price, build_year, cancelled, direct)
         SELECT '11680', current_date - n * 25, '은마', '대치동', '316', 84.43, n, 260000 + n * 1000, 1979, false, n = 13
         FROM generate_series(1, 13) n",
        // Five years of stored months for 강남구, with old deals of 은마 (the
        // record in the middle) and of a complex that no longer trades.
        "INSERT INTO projects_apttrade_month (region_code, deal_month, trades, fetched_at)
         SELECT '11680', (date_trunc('month', current_date) - make_interval(months => n))::date, 1, now() FROM generate_series(3, 60) n",
        "INSERT INTO projects_apttrade (region_code, deal_date, apt_name, dong, jibun, area, floor, price, build_year, cancelled, direct)
         SELECT '11680', (date_trunc('month', current_date) - make_interval(months => n))::date + 5, '은마', '대치동', '316', 84.43, 11,
                CASE WHEN n = 40 THEN 310000 ELSE 150000 + n * 100 END, 1979, false, false FROM generate_series(26, 60) n
         UNION ALL SELECT '11680', current_date - 1000, '철거된주공', '대치동', '77', 50, 2, 90000, 1980, false, false",
        // And as many of 전월세, 은마 with a 전세 in each month.
        "INSERT INTO projects_aptrent_month (region_code, deal_month, contracts, jeonse, wolse, renewals, rr_used, fetched_at)
         SELECT '11680', (date_trunc('month', current_date) - make_interval(months => n))::date, 1, 1, 0, 0, 0, now() FROM generate_series(2, 60) n",
        "INSERT INTO projects_aptrent (region_code, deal_date, apt_name, dong, jibun, area, floor, deposit, monthly_rent, build_year,
           renewal, rr_used, pre_deposit, pre_monthly_rent, term)
         SELECT '11680', (date_trunc('month', current_date) - make_interval(months => n))::date + 5, '은마', '대치동', '316', 84.43, 5, 77770, 0,
                1979, false, false, NULL, NULL, '' FROM generate_series(14, 60) n",
        // A bulk day: 12 직거래 filed at once (left out of counts and ranks).
        "INSERT INTO projects_apttrade (region_code, deal_date, apt_name, dong, jibun, area, floor, price, build_year, cancelled, direct)
         SELECT '11680', current_date - 10, '일괄단지', '대치동', '9', 59.9, n, 90000, 2024, false, true FROM generate_series(1, 12) n",
        // 2026 행정구역 changes as the 법정동코드 refresh leaves them.
        "INSERT INTO projects_region (code, sido, name) VALUES ('12150', '전남광주통합특별시', '순천시'),
           ('28275', '인천광역시', '서해구'), ('28290', '인천광역시', '검단구')",
        "UPDATE projects_region SET active = false WHERE code IN ('46150', '28260')",
        "INSERT INTO projects_apttrade_month (region_code, deal_month, trades, median_price, median_pyeong_price, fetched_at)
         VALUES ('12150', (date_trunc('month', current_date) - interval '1 month')::date, 2, 22750, 874, now())",
        "INSERT INTO projects_priceindex_area (cls_id, name, full_name, region_code, depth, sort_order)
         VALUES ('500001', '전국', '전국', NULL, 0, 1), ('500003', '서울', '서울', NULL, 0, 2),
                ('510020', '강남구', '서울>강남지역>동남권>강남구', '11680', 3, 3)",
        "INSERT INTO projects_priceindex (kind, cls_id, week, week_label, value)
         SELECT k, c, to_char(2026, 'FM0000') || to_char(w, 'FM00'), '', b * (1 + s * w)
         FROM (VALUES ('sale', '500001', 100.0, 0.0005), ('sale', '500003', 100.0, 0.001), ('sale', '510020', 100.0, 0.002),
                      ('jeonse', '500001', 100.0, 0.0002), ('jeonse', '500003', 100.0, 0.0004), ('jeonse', '510020', 100.0, -0.001)) AS t(k, c, b, s),
              generate_series(1, 49) w",
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT m, (date_trunc('month', current_date) - make_interval(months => n))::date, v * (1 + g * (30 - n)), now()
         FROM (VALUES ('us_cpi', 300.0, 0.002), ('us_cpi_nsa', 300.0, 0.002), ('us_core_cpi', 310.0, 0.0025), ('us_core_cpi_nsa', 310.0, 0.0025),
                      ('us_pce', 120.0, 0.0018), ('us_core_pce', 122.0, 0.002), ('us_payrolls', 159000.0, 0.001)) AS t(m, v, g),
              generate_series(1, 30) n",
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT 'us_unrate', (date_trunc('month', current_date) - make_interval(months => n))::date, 4.0 + n / 100.0, now() FROM generate_series(1, 30) n",
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT 'us_dollar_broad', d::date, 120 + (d::date - current_date) / 100.0, now() FROM generate_series(current_date - 399, current_date, interval '1 day') d",
        r#"INSERT INTO projects_econ_result (kind, period, event_date, outcome) VALUES
         ('bok', '2026-11-26', '2026-11-26', '{"type": "bok", "rate": 3.25, "prev": 3.0}'),
         ('fomc', '2026-12-09', '2026-12-10', '{"type": "fomc", "lower": 4.0, "upper": 4.25, "change": 0.25}'),
         ('cpi', '2026-11', '2026-12-10', '{"type": "prices", "yoy": 3.7, "yoy_prev": null, "mom": -0.1, "core_yoy": 2.9, "core_yoy_prev": null, "core_mom": 0.2}'),
         ('jobs', '2026-11', '2026-12-04', '{"type": "jobs", "unrate": 4.0, "unrate_prev": 4.1, "payrolls": -6, "payrolls_prev": 144}'),
         ('gdp', '2026Q3-2', '2026-12-09', '{"type": "a later version"}')"#,
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT 'fx_usd', d::date, 1400 + (d::date - current_date) / 10.0, now() FROM generate_series(current_date - 399, current_date, interval '1 day') d",
        "INSERT INTO projects_currency (code, name) VALUES ('USD', '미국 달러')",
        "INSERT INTO projects_etf (name, ticker, description) VALUES
           ('JPMorgan Equity Premium Income ETF', 'JEPI', '월배당 커버드콜 ETF'), ('Weekly Test ETF', 'WKLY', ''), ('Empty ETF', 'EMPTY', '')",
        "INSERT INTO projects_dividend (amount, paid_date, record_date, etf_id, currency_id)
         SELECT 0.4 + (n % 3) * 0.01, current_date - n * 30, current_date - n * 30 - 4, 1, 1 FROM generate_series(1, 30) n
         UNION ALL SELECT 0.4512, current_date + 10, current_date + 6, 1, 1
         UNION ALL SELECT 0.1, current_date - n * 7, NULL, 2, 1 FROM generate_series(1, 3) n",
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT m, d::date, v, now() FROM (VALUES ('fx_jpy', 900.5), ('fx_cny', 205.5), ('fx_thb', 43.2)) AS t(m, v),
              generate_series(current_date - 2, current_date, interval '1 day') d",
        // Foreign portfolio flows, million dollars: stocks -1,300 two months ago, -1,400 the month before.
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT m, (date_trunc('month', current_date) - make_interval(months => n))::date, v - n * 100 * s, now()
         FROM (VALUES ('ff_stocks', -1100.0, 1), ('ff_bonds', 250.0, 0)) AS t(m, v, s), generate_series(2, 20) n",
        // Weekly customs rates, each from a Sunday.
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at, source)
         SELECT 'fx_vnd', d::date, 5.13 + (d::date - current_date) / 1000.0, now(), 'customs'
         FROM generate_series(current_date - 399, current_date, interval '1 day') d WHERE extract(isodow FROM d) = 7",
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT m, d::date, v + (d::date - current_date) * s, now()
         FROM (VALUES ('mk_kospi', 2500.0, 1.0), ('mk_kosdaq', 800.0, -0.5), ('mk_kospi_value', 123456.0, 0.0),
                      ('mk_kospi_cap', 33800000.0, 0.0),
                      ('mf_deposit', 850000.0, 100.0), ('mf_margin_loan', 272000.0, 50.0),
                      ('wti_oil', 70.0, 0.01), ('brent_oil', 74.0, 0.01),
                      ('gk_close', 195540.0, 100.0), ('gk_high', 195800.0, 100.0), ('gk_low', 193200.0, 100.0), ('gk_volume', 103290.0, 0.0)) AS t(m, v, s),
              generate_series(current_date - 399, current_date, interval '1 day') d",
        // 신용거래대주 stopped updating 20 days ago: the hub marks it as late.
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at)
         SELECT 'mf_stock_loan', d::date, 50.0, now() FROM generate_series(current_date - 399, current_date - 20, interval '1 day') d",
        "INSERT INTO projects_finproduct (kind, group_code, company_code, product_code, company, name, disclosed_month, base, options, fetched_at)
         VALUES ('deposit', '020000', '0010001', 'D1', '우리은행', 'WON플러스예금', '202611',
                 '{\"join_way\": \"인터넷,스마트폰\", \"spcl_cnd\": \"해당사항 없음\", \"join_deny\": \"1\", \"max_limit\": null}',
                 '[{\"save_trm\": \"12\", \"intr_rate\": 2.8, \"intr_rate2\": 3.1, \"intr_rate_type\": \"S\", \"intr_rate_type_nm\": \"단리\"},
                   {\"save_trm\": \"6\", \"intr_rate\": 2.5, \"intr_rate2\": 2.6, \"intr_rate_type\": \"S\", \"intr_rate_type_nm\": \"단리\"}]', now()),
                ('deposit', '030300', '0030001', 'D2', '테스트저축은행', '회전정기예금', '202611', '{}',
                 '[{\"save_trm\": \"12\", \"intr_rate\": 3.3, \"intr_rate2\": 3.5, \"intr_rate_type\": \"M\", \"intr_rate_type_nm\": \"복리\"}]', now()),
                ('saving', '020000', '0010001', 'S1', '우리은행', '우리 적금', '202611', '{}',
                 '[{\"save_trm\": \"12\", \"intr_rate\": 3.0, \"intr_rate2\": 3.0, \"intr_rate_type\": \"S\", \"intr_rate_type_nm\": \"단리\", \"rsrv_type_nm\": \"정액적립식\"}]', now()),
                ('saving', '020000', '0010002', 'S2', '우대은행', '조건부 적금', '202611', '{\"join_member\": \"반려동물 양육중인 개인고객\", \"max_limit\": 300000}',
                 '[{\"save_trm\": \"12\", \"intr_rate\": 2.0, \"intr_rate2\": 7.0, \"intr_rate_type\": \"S\", \"intr_rate_type_nm\": \"단리\"}]', now()),
                ('saving', '030300', '0030001', 'S3', '테스트저축은행', '저축 적금', '202611', '{\"join_member\": \"제한없음\"}',
                 '[{\"save_trm\": \"12\", \"intr_rate\": 4.5, \"intr_rate2\": 4.5, \"intr_rate_type\": \"S\", \"intr_rate_type_nm\": \"단리\"}]', now()),
                ('saving', '030300', '0030001', 'S4', '테스트저축은행', '2년 적금', '202611', '{}',
                 '[{\"save_trm\": \"24\", \"intr_rate\": 5.0, \"intr_rate2\": 5.0, \"intr_rate_type\": \"S\", \"intr_rate_type_nm\": \"단리\"}]', now()),
                ('mortgage', '020000', '0010001', 'M1', '우리은행', '우리아파트론', '202611', '{\"erly_rpay_fee\": \"1.2%\"}',
                 '[{\"mrtg_type_nm\": \"아파트\", \"rpay_type_nm\": \"분할상환방식\", \"lend_rate_type_nm\": \"고정금리\", \"lend_rate_min\": 3.71, \"lend_rate_max\": 5.11, \"lend_rate_avg\": 4.2}]', now()),
                ('credit', '020000', '0010001', 'C1', '우리은행', '우리 신용대출', '202611', '{\"crdt_prdt_type_nm\": \"일반신용대출\", \"cb_name\": \"KCB\"}',
                 '[{\"crdt_lend_rate_type\": \"A\", \"crdt_grad_1\": 4.5, \"crdt_grad_avg\": 5.9}]', now())",
        // Real exchange rates for ten years: the won and the yen at their
        // lowest, the dollar at its highest. A yen policy rate and futures.
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at, source)
         SELECT m, (date_trunc('month', current_date) - make_interval(months => n))::date, v + n * step, now(), 'bis'
         FROM (VALUES ('reer_kr', 95.09, 0.1), ('reer_jp', 67.18, 0.5), ('reer_us', 109.43, -0.1)) AS t(m, v, step), generate_series(1, 130) n",
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at, source)
         VALUES ('pr_jp', current_date - 500, 0.5, now(), 'bis'), ('pr_jp', current_date - 5, 1.5, now(), 'bis'),
                ('cot_jpy', current_date - 12, 4824, now(), 'cftc'), ('cot_jpy', current_date - 5, 17512, now(), 'cftc')",
        // Fifteen years of house prices and debt: Korea falls, the US rises.
        "INSERT INTO projects_macroobservation (metric, observed_on, value, fetched_at, source)
         SELECT m, (date_trunc('quarter', current_date) - make_interval(months => n * 3))::date, v + n * step, now(), 'bis'
         FROM (VALUES ('hpr_kr', 100, 0.25), ('hpn_kr', 150, -1), ('hpr_us', 160, -0.5), ('hpn_us', 200, -1),
                      ('hhd_kr', 81, 0.3), ('hhd_us', 67, 0.1)) AS t(m, v, step), generate_series(2, 62) n",
        "INSERT INTO projects_disclosure (receipt_no, corp_code, corp_cls, company_name, report_name, receipt_date, fetched_at)
         VALUES ('20261205000123', '00126380', 'Y', '삼성전자', '주요사항보고서', current_date, now())",
        "INSERT INTO analytics_ga_daily (date, users, new_users, sessions, engaged_sessions, views, engagement_seconds, ad_revenue, ad_impressions, ad_clicks, currency, fetched_at)
         SELECT d::date, 100, 60, 120, 80, 300, 9000, 1500.5, 900, 3, 'KRW', now() FROM generate_series(current_date - 60, current_date - 1, interval '1 day') d",
        "INSERT INTO analytics_ga_page (date, page_path, title, views, users, sessions, engagement_seconds, ad_revenue, ad_impressions)
         SELECT d::date, '/projects/loan-calculator/', '대출 이자 계산기', 200, 70, 80, 6000, 1000, 600 FROM generate_series(current_date - 60, current_date - 1, interval '1 day') d",
        "INSERT INTO analytics_ga_source (date, source, medium, sessions, engaged_sessions, users, views)
         SELECT d::date, 'google', 'organic', 90, 60, 80, 250 FROM generate_series(current_date - 60, current_date - 1, interval '1 day') d",
        "INSERT INTO analytics_gsc_daily (date, clicks, impressions, position, fetched_at)
         SELECT d::date, 40, 2000, 8.5, now() FROM generate_series(current_date - 60, current_date - 3, interval '1 day') d",
        "INSERT INTO analytics_gsc_query (date, query, clicks, impressions, position)
         SELECT d::date, q, c, i, p FROM (VALUES ('대출 이자 계산기', 30, 400, 3.2), ('원리금균등 계산', 1, 300, 9.4)) AS t(q, c, i, p),
           generate_series(current_date - 60, current_date - 3, interval '1 day') d",
        "INSERT INTO analytics_gsc_page (date, page, clicks, impressions, position)
         SELECT d::date, 'https://unluckystrike.com/projects/loan-calculator/', 31, 700, 6.0 FROM generate_series(current_date - 60, current_date - 3, interval '1 day') d",
        "INSERT INTO analytics_gsc_page (date, page, clicks, impressions, position)
         SELECT d::date, p, c, 50, 7.0 FROM (VALUES ('https://unluckystrike.com/projects/up/', 1), ('https://www.unluckystrike.com/projects/up/#faq', 0)) AS t(p, c),
           generate_series(current_date - 9, current_date - 3, interval '1 day') d
         UNION ALL SELECT d::date, 'https://unluckystrike.com/projects/down/', 0, 50, 12.0
           FROM generate_series(current_date - 16, current_date - 10, interval '1 day') d",
        "INSERT INTO analytics_sync_status (source, last_run_at, last_success_at, ok, message)
         VALUES ('ga4', now(), now(), true, '수집 완료.'), ('search_console', now(), NULL, false, 'Search Console API 오류: HTTP 403 PERMISSION_DENIED')",
    ] {
        // Pages count days in KST (util::today_kst); seed with the KST date too,
        // or the test fails while the UTC date is still yesterday (00-09 KST).
        let stmt = stmt.replace("current_date", "(now() AT TIME ZONE 'Asia/Seoul')::date");
        sqlx::query(sqlx::AssertSqlSafe(stmt)).execute(&db).await.expect("seed");
    }
    // Every 로또 round drawn so far, with made-up but valid numbers.
    let latest = unluckystrike::lotto::latest_drawn(chrono::Utc::now().with_timezone(&*unluckystrike::util::KST).naive_local());
    let draws: Vec<unluckystrike::lotto::Draw> = (1..=latest).map(test_draw).collect();
    unluckystrike::jobs::lotto::save(&db, &draws).await.expect("lotto seed");
    // Complex pages come from the seeded trades and rents (no API calls).
    unluckystrike::jobs::apt_complex::build_all(&db, unluckystrike::util::today_kst()).await.expect("complexes");
    // A complex page made before its 시군구 code was retired (ids 4 and 5).
    sqlx::query(
        "INSERT INTO projects_aptcomplex (region_code, dong, jibun, apt_name, summary)
         VALUES ('46150', '조례동', '1', '순천자이', '{}'), ('12150', '조례동', '1', '순천자이', '{}')",
    )
    .execute(&db)
    .await
    .expect("complex seed");
    // 내 관심 아파트: a complex (id 6) with a year of old deals, a new record,
    // a new deal below it, a new 직거래, and a deal seen for the first time
    // long after its contract.
    for stmt in [
        "INSERT INTO projects_apttrade_month (region_code, deal_month, trades, fetched_at)
         SELECT '28275', (date_trunc('month', current_date) - make_interval(months => n))::date, 1, now() FROM generate_series(0, 36) n",
        "INSERT INTO projects_apttrade (region_code, deal_date, apt_name, dong, jibun, area, floor, price, build_year, cancelled, direct, first_seen)
         SELECT '28275', current_date - 40 - n * 30, '청라 <호수>', '청라동', '7', 84.9, n, 50000 + n * 100, 2015, false, false, NULL::date
         FROM generate_series(1, 9) n
         UNION ALL VALUES
           ('28275', current_date - 6, '청라 <호수>', '청라동', '7', 84.9, 12, 55900, 2015, false, false, current_date),
           ('28275', current_date - 5, '청라 <호수>', '청라동', '7', 84.7, 3, 52900, 2015, false, false, current_date),
           ('28275', current_date - 5, '청라 <호수>', '청라동', '7', 84.7, 1, 30000, 2015, false, true, current_date),
           ('28275', current_date - 200, '청라 <호수>', '청라동', '7', 59.8, 1, 40000, 2015, false, false, current_date)",
        "INSERT INTO projects_aptrent (region_code, deal_date, apt_name, dong, jibun, area, floor, deposit, monthly_rent, build_year,
           renewal, rr_used, pre_deposit, pre_monthly_rent, term)
         VALUES ('28275', current_date - 20, '청라 <호수>', '청라동', '7', 84.9, 5, 27950, 0, 2015, false, false, NULL, NULL, '')",
    ] {
        let stmt = stmt.replace("current_date", "(now() AT TIME ZONE 'Asia/Seoul')::date");
        sqlx::query(sqlx::AssertSqlSafe(stmt)).execute(&db).await.expect("my-apt seed");
    }
    unluckystrike::jobs::apt_complex::build_region(&db, "28275", unluckystrike::util::today_kst()).await.expect("my-apt complexes");
    Some(router(state(config, db)))
}

/// A valid draw for `round`: the first seven numbers of a seeded shuffle of 1~45.
fn test_draw(round: i32) -> unluckystrike::lotto::Draw {
    let mut pool: Vec<i16> = (1..=45).collect();
    let mut seed = round as u64 * 2_654_435_761 + 12_345;
    for i in (1..pool.len()).rev() {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        pool.swap(i, ((seed >> 33) % (i as u64 + 1)) as usize);
    }
    let mut numbers: [i16; 6] = pool[..6].try_into().unwrap();
    numbers.sort_unstable();
    let winners = [round as i64 % 13, 60 + round as i64 % 40, 2_500, 130_000, 2_200_000];
    let rank1 = if winners[0] == 0 { 0 } else { 24_000_000_000 / winners[0] };
    unluckystrike::lotto::Draw {
        round,
        date: unluckystrike::lotto::draw_date(round),
        numbers,
        bonus: pool[6],
        winners: Some(winners),
        prizes: Some([rank1, 55_000_000, 1_450_000, 50_000, 5_000]),
        total_sales: Some(115_000_000_000),
    }
}

async fn get(app: &axum::Router, path: &str) -> (StatusCode, String, Option<String>) {
    let response = app.clone().oneshot(Request::get(path).body(Body::empty()).unwrap()).await.unwrap();
    let status = response.status();
    let location = response.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_string());
    let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    (status, body, location)
}

/// Pool settings per process: statement time limits (and the scheduler's
/// larger sort memory) reach the server as session settings.
#[tokio::test]
async fn database_roles() {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else { return };
    let mut config = Config::from_env();
    config.database_url = url;
    for (role, timeout, work_mem) in [
        (unluckystrike::DbRole::Web, "15s", None),
        (unluckystrike::DbRole::Jobs, "10min", Some("32MB")),
        (unluckystrike::DbRole::Admin, "0", None),
    ] {
        let db = unluckystrike::connect_as(&config, role).await.unwrap();
        let (t,): (String,) = sqlx::query_as("SHOW statement_timeout").fetch_one(&db).await.unwrap();
        assert_eq!(t, timeout, "{role:?}");
        if let Some(mem) = work_mem {
            let (m,): (String,) = sqlx::query_as("SHOW work_mem").fetch_one(&db).await.unwrap();
            assert_eq!(m, mem, "{role:?}");
        }
        db.close().await;
    }
}

#[tokio::test]
async fn site_end_to_end() {
    let Some(app) = app().await else {
        eprintln!("TEST_DATABASE_URL not set; skipping");
        return;
    };

    // Every public page renders, with Korean lang, canonical and one GA4 tag.
    let pages = [
        "/",
        "/about",
        "/contact",
        "/privacy",
        "/blog/",
        "/blog/1",
        "/blog/%ED%8C%8C%EC%9D%B4%EC%8D%AC",
        "/gallery/",
        "/tools/",
        "/tools/calculators/",
        "/search/?q=%EB%8C%80%EC%B6%9C",
        "/projects/",
        "/projects/finance/",
        "/projects/etf/",
        "/projects/etf/JEPI/",
        "/projects/lotto-number-generator/",
        "/projects/webcam-test/",
        "/projects/puzzle-arcade/2048/",
        "/projects/loan-calculator/",
        "/projects/character-counter/",
    ];
    for path in pages {
        let (status, body, _) = get(&app, path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(body.contains("<html lang=\"ko\">"), "{path}");
        assert!(body.contains("<link rel=\"canonical\" href=\"https://unluckystrike.com/"), "{path}");
        assert_eq!(body.matches("gtag/js?id=G-Q1ZMP076V4").count(), 1, "{path}");
        assert!(body.contains("ca-pub-9643916358036281"), "{path}");
        assert!(body.contains("naver-site-verification"), "{path}");
        assert!(body.contains("data-ad-slot=\"9805113227\""), "{path}");
    }

    // Every indexable /projects/ route (the sitemap list) renders.
    for name in unluckystrike::routes::project_sitemap_routes() {
        let path = unluckystrike::routes::reverse(name, &[]).unwrap();
        let (status, _, _) = get(&app, &path).await;
        assert_eq!(status, StatusCode::OK, "{name} {path}");
    }

    // Error pages carry no ads (AdSense: no ads on screens without publisher content).
    let (status, body, _) = get(&app, "/no-such-page/").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!body.contains("adsbygoogle"));

    // Tool pages carry the phone-only unit for the usage guide; the sidebar unit
    // steps aside on phones there, and the header has the phone 전체 도구 link.
    let (_, body, _) = get(&app, "/projects/loan-calculator/").await;
    assert_eq!(body.matches("class=\"ad-slot ad-mobile-mid\"").count(), 1);
    assert!(body.contains("guide.parentNode.insertBefore(a, guide)"));
    assert!(body.contains("if (phone && guide) { a.hidden = true; return; }"));
    assert!(body.contains("class=\"masthead-all\""));

    // Our CSS/JS carry a content version so a deploy reaches browsers at once;
    // the amount field has its 억/만 line, and wide tables get the focus script.
    assert!(body.contains("href=\"/static/css/style.css?v="));
    assert!(body.contains("src=\"/static/projects/js/loan-calculator.js?v="));
    assert!(body.contains("src=\"/static/js/won-hint.js?v="));
    assert!(body.contains("src=\"/static/js/scroll-focus.js?v="));
    assert!(body.contains("id=\"loan-principal-won\" data-won-for=\"loan-principal\""));
    assert!(body.contains("https://unluckystrike.com/static/images/unluckystrike_og.png\""), "image URLs stay plain");

    // /projects/ lists every catalog tool plus the 2019 research pages, which keep
    // their addresses (no trailing slash), canonical and 200 with Korean titles.
    let (_, body, _) = get(&app, "/projects/").await;
    for category in unluckystrike::catalog::CATEGORIES {
        for tool in category.tools {
            assert!(body.contains(&format!("href=\"{}\"", tool.url())), "{}", tool.url());
        }
    }
    for page in [
        "object-detection",
        "image-processing",
        "raspberry-pi-lab",
        "deep-learning-for-advanced-driver-assistance-system-applications",
        "cognitive-services",
    ] {
        let path = format!("/projects/{page}");
        assert!(body.contains(&format!("href=\"{path}\"")), "{path}");
        let (status, page_body, _) = get(&app, &path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(page_body.contains(&format!("<link rel=\"canonical\" href=\"https://unluckystrike.com{path}\">")), "{path}");
        assert!(page_body.contains("<meta name=\"description\""), "{path}");
        assert!(!page_body.contains("noindex"), "{path}");
        assert!(!page_body.contains("<title>Unlucky Strike</title>"), "{path}");
    }

    // Contact page and blog comment form are in Korean, with labelled fields.
    let (_, body, _) = get(&app, "/contact").await;
    assert!(body.contains("<h1 id=\"contact\">문의</h1>"));
    assert!(!body.contains("disabled"));
    let (_, body, _) = get(&app, "/blog/1").await;
    // Every page opens with the breadcrumb, then the season strip.
    let at = |needle: &str| body.find(needle).unwrap_or_else(|| panic!("{needle} missing"));
    assert!(at("class=\"breadcrumb\"") < at("class=\"season-strip\""), "breadcrumb above the season strip on posts");
    for id in ["id_author", "id_body", "id_verification"] {
        assert!(body.contains(&format!("<label for=\"{id}\">")), "{id}");
    }
    assert!(!body.contains("Your Name"));

    // Tool pages: description, WebApplication JSON-LD, breadcrumb and related tools.
    let (_, body, _) = get(&app, "/projects/loan-calculator/").await;
    assert!(body.contains("<meta name=\"description\""));
    assert!(body.contains("\"@type\": \"WebApplication\""));
    assert!(body.contains("\"@type\": \"BreadcrumbList\""));
    assert!(body.contains("관련 도구"));
    assert!(body.contains("id=\"loan-method\""));

    // Tool pages with a usage guide show it with one matching FAQPage JSON-LD.
    for path in [
        "/projects/character-counter/",
        "/projects/date-calculator/",
        "/projects/loan-calculator/",
        "/projects/percentage-calculator/",
        "/projects/bmi-calculator/",
        "/projects/unit-converter/",
        "/projects/image-compressor/",
        "/projects/pdf-tools/",
        "/projects/gathering-tools/",
        "/projects/hwp-converter/",
        "/projects/salary-calculator/",
        "/projects/savings-calculator/",
        "/projects/severance-calculator/",
        "/projects/hourly-wage-calculator/",
        "/projects/puzzle-arcade/",
        "/projects/puzzle-arcade/2048/",
        "/projects/puzzle-arcade/minesweeper/",
        "/projects/puzzle-arcade/memory/",
        "/projects/puzzle-arcade/solitaire/",
        "/projects/regex-tester/",
        "/projects/lotto-number-generator/",
        "/projects/webcam-test/",
        "/projects/age-calculator/",
        "/projects/vat-calculator/",
        "/projects/pyeong-calculator/",
        "/projects/prepayment-fee-calculator/",
        "/projects/year-end-tax-calculator/",
        "/projects/rent-conversion-calculator/",
        "/projects/exchange-rate/",
        "/projects/exchange-rate/usd/",
        "/projects/ipo/",
        "/projects/ipo/01234567/",
        "/projects/finance/",
        "/projects/interest-rates/",
        "/projects/stock-index/",
        "/projects/stock-index/kospi/",
        "/projects/oil-price/",
        "/projects/gold-price/",
        "/projects/deposit-rates/",
        "/projects/savings-rates/",
        "/projects/mortgage-rates/",
        "/projects/jeonse-loan-rates/",
        "/projects/credit-loan-rates/",
        "/projects/us-interest-rates/",
        "/projects/us-economy/",
        "/projects/apt-subscription/",
        "/projects/apt-subscription/2026000101/",
        "/projects/apt-subscription/2026000050/",
        "/projects/apt-subscription/seoul/",
        "/projects/apt-trade/",
        "/projects/apt-trade/11680/",
        "/projects/apt-trade/11680/2/",
    ] {
        let (_, body, _) = get(&app, path).await;
        assert!(body.contains("class=\"tool-guide\""), "{path}");
        assert_eq!(body.matches("\"@type\": \"FAQPage\"").count(), 1, "{path}");
        assert_eq!(body.matches("\"@type\": \"Question\"").count(), body.matches("class=\"faq-item\"").count(), "{path}");
    }

    // Blog post: text description and BlogPosting JSON-LD; drafts stay out of lists.
    let (_, body, _) = get(&app, "/blog/1").await;
    assert!(body.contains("<meta name=\"description\" content=\"안녕하세요 본문\">"));
    assert!(body.contains("\"@type\": \"BlogPosting\""));
    let (_, body, _) = get(&app, "/blog/").await;
    assert!(body.contains("첫 글") && !body.contains("초안"));

    // Canonical keeps only the page number.
    let (_, body, _) = get(&app, "/blog/?page=1&utm=x").await;
    assert!(body.contains("href=\"https://unluckystrike.com/blog/\""));
    let (_, body, _) = get(&app, "/blog/%ED%8C%8C%EC%9D%B4%EC%8D%AC").await;
    assert!(body.contains("rel=\"canonical\" href=\"https://unluckystrike.com/blog/%ED%8C%8C%EC%9D%B4%EC%8D%AC\""), "encoded canonical");

    // Finance hub: dense dashboard with FX quotes, no placeholder cards.
    let (_, body, _) = get(&app, "/projects/finance/").await;
    assert!(body.contains("id=\"mm-fx\"") && body.contains("href=\"/projects/exchange-rate/usd/\">USD/KRW</a>"));
    assert!(body.contains("한국 기준금리") && body.contains("id=\"fh-dart\""));
    // 증시 자금: balances, the loan/deposit ratio, and a series never collected.
    assert!(
        body.contains("id=\"market-funds\"")
            && body.contains(">85.00조</td>")
            && body.contains(">27.20조</td>")
            && body.contains(">50억</td>")
    );
    assert!(body.contains("예탁금 대비 신용융자 <strong>32.0%</strong>") && body.contains("예탁증권담보융자</th>"));
    assert!(!body.contains("EARLY ACCESS") && !body.contains("sync_finance_calendar") && !body.contains("AI BRIEF"));
    assert_eq!(body.matches("\"@type\": \"FAQPage\"").count(), 1);

    // Interest rates: daily table, yield curve, monthly bank rates.
    let (status, body, _) = get(&app, "/projects/interest-rates/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>오늘 금리 - 기준금리 3.25%"));
    assert!(body.contains("id=\"ir-curve\"") && body.contains("30년<br><b>3.10</b>"));
    assert!(body.contains("주택담보대출") && body.contains("<strong>3.99</strong>"));
    assert!(body.contains("CD 91일") && body.contains("수집된 데이터 없음") && !body.contains("noindex"));

    // US rates: Fed range, Treasury curve, spreads against Korea.
    let (status, body, _) = get(&app, "/projects/us-interest-rates/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>미국 금리 - 미국 기준금리 3.50~3.75%"), "us title");
    assert!(body.contains("id=\"us-curve\"") && body.contains("30년<br><b>4.70</b>"));
    assert!(body.contains("한미 기준금리 차") && body.contains("<strong>-0.50</strong>") && body.contains("<strong>0.60</strong>"));
    assert!(!body.contains("noindex"));
    assert!(body.contains("id=\"us-macro\"") && body.contains("href=\"/projects/us-economy/\">CPI·고용 상세 ›</a>"));

    // US indicators: CPI/PCE/jobs key figures, release schedule in KST, dollar index, BLS and BEA notices.
    let (status, body, _) = get(&app, "/projects/us-economy/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>미국 경제지표 - 미국 CPI 2."), "us economy title");
    assert!(body.contains("소비자물가(CPI) 상승률") && body.contains("근원 PCE 상승률") && body.contains("비농업 고용 증감"));
    assert!(body.contains("실업률") && body.contains(">4.0%</strong>"), "latest unemployment rate");
    assert!(body.contains("밤 ") && !body.contains("일정 미정"), "release schedule");
    assert!(body.contains("달러지수 (광의, 26개 통화)") && body.contains("<strong>120.00</strong>"));
    assert!(body.contains("uses the Bureau of Economic Analysis (BEA) Data API") && body.contains("BLS.gov cannot vouch"));
    assert!(!body.contains("noindex"));

    // Year calendar: every meeting and release, times in Korea, the hub's next events.
    let (status, body, _) = get(&app, "/projects/finance-calendar/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>2027 금융 일정 - 금통위·FOMC 일정") && !body.contains("noindex"));
    assert_eq!(body.matches("data-kind=\"bok\"").count(), 9, "8 rate decisions and the filter button");
    assert_eq!(body.matches("data-kind=\"fomc\"").count(), 8, "7 meetings and the filter button");
    assert!(body.contains("<time datetime=\"2027-01-14\">1월 14일(목)</time>") && body.contains("1월 26~27일"));
    assert!(body.contains("<time datetime=\"2027-03-18\">3월 18일(목)</time> 새벽 3시"), "FOMC in Korean summer time");
    assert!(body.contains("미국 노동통계국") && body.contains("투자 권유가 아닙니다"));
    let latest = &body[body.find("id=\"results\"").unwrap()..];
    let latest = &latest[..latest.find("</section>").unwrap()];
    assert_eq!(latest.matches("<time ").count(), 4, "the latest of each kind; an unreadable row is left out");
    assert!(latest.contains("연 4.00~4.25%") && latest.contains("0.25%p 인상") && latest.contains("href=\"/projects/interest-rates/\""));
    assert!(latest.contains("전년 대비 3.7%") && latest.contains("실업률 4.0%, 고용 -0.6만 명"));
    assert!(body.contains("BLS.gov cannot vouch"), "notice the BLS API asks for");
    assert_eq!(body.matches("\"@type\": \"FAQPage\"").count(), 1);

    // 청약: open notices, 무순위, recent results; detail pages with types, results and the district link.
    let (status, body, _) = get(&app, "/projects/apt-subscription/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("href=\"/projects/apt-subscription/2026000101/\">테스트 자이</a>") && body.contains("12억 5,000만원"));
    assert!(body.contains("id=\"as-remndr\"") && body.contains("잔여 힐스"));
    assert!(body.contains("지난 래미안") && body.contains("123.40 : 1") && body.contains("69점"));
    let (status, body, _) = get(&app, "/projects/apt-subscription/2026000101/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>테스트 자이 청약 일정 · 분양가 12억 5,000만원"));
    assert!(body.contains("접수 예정") && body.contains("투기과열지구") && body.contains("2029년 3월"));
    assert!(body.contains("href=\"/projects/apt-trade/11680/\">서울 강남구 아파트 실거래가"));
    let (_, body, _) = get(&app, "/projects/apt-subscription/2026000050/").await;
    assert!(body.contains("id=\"as-competition\"") && body.contains("1,234") && body.contains("최저 69점"));
    assert_eq!(get(&app, "/projects/apt-subscription/9999/").await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&app, "/projects/apt-subscription/a-b/").await.0, StatusCode::NOT_FOUND);
    // Hub as one market screen: headline strip, FX/equity/rate panels, spreads, curve, Seoul block.
    // The short-lived /projects/finance/monitor/ page redirects here.
    let (status, body, _) = get(&app, "/projects/finance/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h1>금융 정보 허브</h1>") && !body.contains("noindex") && !body.contains("class=\"site-side\""));
    assert!(body.contains("class=\"mm-tile\"") && body.contains("1,400.00") && body.contains("USD/KRW"));
    assert!(body.contains("한미 기준금리 차") && body.contains("국고채 10년") && body.contains("국채 10년"));
    assert!(body.contains("class=\"mm-c0\"") && body.contains("━ 미국 국채"));
    assert!(body.contains("id=\"mm-seoul\"") && body.contains("테스트 자이"));
    assert!(body.contains("WTI") && body.contains("리터당 약") && body.contains("id=\"calendar\""));
    let today = unluckystrike::util::today_kst();
    let next_report = unluckystrike::econ_calendar::events(&Default::default(), today)
        .into_iter()
        .filter(|e| e.date >= today)
        .find_map(|e| unluckystrike::handlers::useconomy::RELEASES.iter().find(|r| Some(r.0) == e.kind.release()).map(|r| r.1))
        .expect("a US report ahead");
    assert!(body.contains("id=\"mm-usmacro\"") && body.contains(&format!("다음 발표: <strong>{next_report}")), "US indicators on the hub");
    assert!(body.contains("전세 중위가") && body.contains("21억 5,000"), "Seoul 전세 on the hub");
    let kv = &body[body.find("class=\"mm-kv\"").unwrap()..];
    let kv = &kv[..kv.find("</dl>").unwrap()];
    assert!(
        kv.contains("신고 진행 중") && kv.contains(" 4건</span>") && kv.contains(">전년 동월 +300.00%</span>"),
        "year on year uses the fully filed month: {kv}"
    );
    assert!(body.contains("예금·적금은 기본금리") && !body.contains("최고 우대금리 기준"));
    assert!(body.contains("주간 2026년 49주") && body.contains("+0.10%"), "weekly index on the hub");
    let events = &body[body.find("id=\"fin-events\"").unwrap()..];
    let events = &events[..events.find("</section>").unwrap()];
    let next = &events[..events.find("id=\"fin-results\"").unwrap()];
    assert_eq!(next.matches("<tr>").count(), 4, "next events on the hub");
    assert!(events.contains("href=\"/projects/finance-calendar/\""));
    assert_eq!(events[events.find("id=\"fin-results\"").unwrap()..].matches("<tr>").count(), 3, "latest results on the hub");
    // Only the series that stopped updating is marked, and its last value stays.
    assert_eq!(body.matches("class=\"mm-late\"").count(), 1, "one late row");
    let row = &body[body.find(">신용거래대주 ").unwrap()..];
    let row = &row[..row.find("</tr>").unwrap()];
    assert!(row.contains("class=\"mm-late\">갱신 지연 ") && row.contains(">50억</td>"), "late row: {row}");
    assert!(body.contains("The New York Fed is not responsible for publication of the EFFR"), "notice the New York Fed asks for");
    let (status, _, location) = get(&app, "/projects/finance/monitor/").await;
    assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/projects/finance/")));
    // Area pages (Seoul only here), area links, and the Seoul block on the finance hub.
    let (status, body, _) = get(&app, "/projects/apt-subscription/seoul/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>서울 아파트 청약 일정") && body.contains("<h1>서울 아파트 청약 일정</h1>"));
    assert!(body.contains("테스트 자이") && body.contains("지난 래미안") && !body.contains("잔여 힐스"));
    assert!(body.contains("<strong aria-current=\"page\">서울</strong>") && !body.contains("noindex"));
    assert!(body.contains("› <span aria-current=\"page\">서울</span>"));
    let (_, body, _) = get(&app, "/projects/apt-subscription/gyeonggi/").await;
    assert!(body.contains("잔여 힐스") && !body.contains("테스트 자이"));
    let (status, body, _) = get(&app, "/projects/apt-subscription/jeju/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("noindex") && body.contains("지금 접수 예정인 제주 아파트 청약이 없습니다."));
    let (_, body, _) = get(&app, "/projects/apt-subscription/").await;
    assert!(body.contains("href=\"/projects/apt-subscription/seoul/\">서울</a> <small class=\"muted\">(1)</small>"));
    let (_, body, _) = get(&app, "/projects/apt-subscription/2026000101/").await;
    assert!(body.contains("href=\"/projects/apt-subscription/seoul/\">서울 청약 일정 ›</a>"));
    let (_, body, _) = get(&app, "/projects/finance/").await;
    assert!(body.contains("id=\"fh-seoul-apt\"") && body.contains("href=\"/projects/apt-subscription/2026000101/\">테스트 자이</a>"));
    assert!(!body[body.find("fh-seoul-apt").unwrap()..].split("</section>").next().unwrap().contains("잔여 힐스"));
    let (_, section, _) = get(&app, "/sitemap-real-estate.xml").await;
    assert!(section.contains("/projects/apt-subscription/seoul/</loc>") && section.contains("/projects/apt-subscription/gyeonggi/</loc>"));
    assert!(!section.contains("/projects/apt-subscription/jeju/</loc>"));

    // 실거래가: hub by 시도 and a district page; districts without data are noindex.
    let (status, body, _) = get(&app, "/projects/apt-trade/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("href=\"/projects/apt-trade/11680/\">서울 강남구</a>") && body.contains("42억"));
    assert!(body.contains("경기도") && body.contains("수원시 장안구"));
    assert!(body.contains("전세 중위") && body.contains("21억 5,000") && body.contains("50.0%"), "전세 columns on the hub");
    assert!(body.contains("id=\"at-weekly\"") && body.contains("2026년 49주") && body.contains("이번 주 많이 오른 곳"));
    assert!(body.contains("href=\"/projects/apt-trade/11680/\">서울 강남구</a></th><td class=\"num fx-up\">+0.18%"), "top mover");
    // The stored weekly index by period: any wider area, and one year week by week.
    assert!(body.contains("전국 아파트 가격지수 기간별 보기") && !body.contains("년 주별 변동률"));
    let (_, body, _) = get(&app, "/projects/apt-trade/?area=%EC%84%9C%EC%9A%B8&year=2026").await;
    assert!(body.contains("서울 아파트 가격지수 기간별 보기") && body.contains("<option selected>서울</option>"));
    assert!(body.contains("2026년 주별 변동률") && body.contains("<th scope=\"row\">2026년 2주</th><td class=\"num fx-up\">+0.10%</td>"));
    assert!(body.contains("rel=\"canonical\" href=\"https://unluckystrike.com/projects/apt-trade/\""), "one address for every choice");
    let (_, body, _) = get(&app, "/projects/apt-trade/11680/?year=2026").await;
    assert!(body.contains("id=\"ar-period\"") && body.contains("2026년 주별 변동률") && !body.contains("name=\"area\""));
    let (status, body, _) = get(&app, "/projects/apt-trade/11680/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>서울 강남구 아파트 실거래가 - "), "trade title");
    assert!(body.contains("은마") && body.contains("28억 5,000") && body.contains("<s>25억</s>"));
    assert!(body.contains("테스트 자이") && body.contains("href=\"/projects/apt-trade/11650/\">서초구</a>"));
    assert!(!body.contains("noindex"));
    assert!(body.contains("· 전세 중위 21억 5,000만원</title>"), "rent in the district title");
    assert!(body.contains("id=\"ar-rents\"") && body.contains("21억") && body.contains("갱신·갱신권") && body.contains("20억"));
    assert!(body.contains("6억/180") && body.contains("전세가율</dt><dd><strong>50.0%</strong>"));
    assert!(!body.contains("7억 7,770"), "contracts of years ago in the recent list");
    assert!(body.contains("id=\"ar-weekly\"") && body.contains("강남구 주간 아파트 가격동향") && body.contains("+0.18%"));
    assert!(body.contains("id=\"ar-ratio\"") && body.contains("래미안대치팰리스"), "complex 전세가율 from matched trade and rent");
    let (status, body, _) = get(&app, "/projects/apt-trade/11110/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("noindex"));
    // Retired codes: one successor redirects, a split links the new districts.
    let (status, _, location) = get(&app, "/projects/apt-trade/46150/").await;
    assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/projects/apt-trade/12150/")));
    let (status, body, _) = get(&app, "/projects/apt-trade/12150/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>전남광주 순천시 아파트 실거래가 - "), "merged 시도 title");
    let (status, body, _) = get(&app, "/projects/apt-trade/28260/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("noindex") && body.contains("행정구역 개편으로"));
    assert!(body.contains("href=\"/projects/apt-trade/28275/\">인천 서해구</a>, <a href=\"/projects/apt-trade/28290/\">인천 검단구</a>"));
    assert_eq!(get(&app, "/projects/apt-trade/99999/").await.0, StatusCode::NOT_FOUND);
    // Complex pages: names on the district and hub pages link to them.
    let (_, body, _) = get(&app, "/projects/apt-trade/11680/").await;
    assert!(body.contains("<a href=\"/projects/apt-trade/11680/2/\">은마</a>"), "complex link in the district tables");
    assert!(body.contains("id=\"ar-complexes\"") && body.contains("<summary>대치동 <small class=\"muted\">(3)</small></summary>"));
    let (_, body, _) = get(&app, "/projects/apt-trade/").await;
    assert!(body.contains("id=\"at-busy\"") && body.contains("<a href=\"/projects/apt-trade/11680/2/\">은마</a>"));
    assert!(
        body.contains(
            "<a href=\"/projects/apt-trade/11680/2/\">은마</a> <small class=\"muted\">대치동</small></th><td class=\"num fx-hide-sm\">84.43"
        ),
        "top price row links its complex"
    );
    assert!(!body[body.find("id=\"at-busy\"").unwrap()..].contains("래미안대치팰리스"), "thin complex in the busy list");
    let (status, body, _) = get(&app, "/projects/apt-trade/11680/2/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>은마 아파트 실거래가·전월세 시세 - 서울 강남구 대치동</title>"), "complex title");
    assert!(body.contains("<h1>은마 아파트 실거래가</h1>") && !body.contains("noindex"));
    assert!(body.contains("1979년 준공") && body.contains("최근 1년 매매 14건"));
    assert!(body.contains("최근 매매 <small>전용 84㎡</small></dt><dd><strong>28억 5,000</strong>"), "latest trade of the main area");
    assert!(body.contains("<s>25억</s> <small>해제</small>") && body.contains("직거래"));
    assert!(body.contains("id=\"ac-chart\"") && body.contains("<circle") && !body.contains("class=\"ac-tabs\""));
    assert!(body.contains("21억 5,000") && body.contains("6억/180"), "rents of the complex");
    assert!(body.contains("\"@type\": \"ApartmentComplex\"") && body.contains("\"streetAddress\": \"대치동 316\""));
    // Long-term prices: the record, the yearly table and the latest deal against it.
    for part in [
        "분기별 전세 중위",
        "<td class=\"num fx-hide-sm\">7억 7,770</td>",
        "전세는 20",
        "id=\"ac-history\"",
        "<dt>최고가 <small>",
        "31억</strong>",
        "최근 중개거래는 -8.1%",
        "이후 최고가는",
        "은마 아파트 최고가는 얼마인가요?",
        "class=\"ac-top\"",
    ] {
        assert!(body.contains(part), "{part}");
    }
    assert!(!body.contains("억만원"), "amounts read naturally");
    assert!(body.contains("id=\"ac-dong\"") && body.contains("<a href=\"/projects/apt-trade/11680/1/\">래미안대치팰리스</a>"));
    assert!(body.contains("› <a href=\"/projects/apt-trade/11680/\">서울 강남구</a> › <span aria-current=\"page\">은마</span>"));
    assert!(body.contains("은마 아파트 전용 84㎡(25.5평)는 최근 1년 동안 14건 거래됐고"), "summary sentence");
    let (_, body, _) = get(&app, "/projects/apt-trade/").await;
    assert!(!body[body.find("id=\"at-busy\"").unwrap()..].contains("일괄단지"), "bulk complex in the busy list");
    let (status, body, _) = get(&app, "/projects/apt-trade/11680/3/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("최근 1년 매매 0건") && body.contains("<small class=\"muted\">일괄</small>") && body.contains("2년간 12건"));
    assert!(body.contains("noindex") && !body.contains("id=\"ac-areas\""), "bulk-only complex");
    let (_, body, _) = get(&app, "/projects/apt-trade/11680/1/").await;
    assert!(body.contains("<meta name=\"robots\" content=\"noindex\">"), "thin complex is noindex");
    assert!(body.contains("전세가율</dt><dd><strong>50.0%</strong>"), "21억 전세 / 42억 매매");
    assert!(!body.contains("id=\"ac-history\""), "every deal is recent");
    let (_, body, _) = get(&app, "/projects/apt-trade/11680/").await;
    assert!(!body.contains("철거된주공"), "old deals alone make no page");
    let (status, _, location) = get(&app, "/projects/apt-trade/11650/2/").await;
    assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/projects/apt-trade/11680/2/")));
    assert_eq!(get(&app, "/projects/apt-trade/11680/999/").await.0, StatusCode::NOT_FOUND);
    let (status, _, location) = get(&app, "/projects/apt-trade/46150/4/").await;
    assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/projects/apt-trade/12150/5/")), "retired district");
    let (_, body, _) = get(&app, "/search/?q=%EC%9D%80%EB%A7%88").await;
    assert!(body.contains("id=\"search-apts\"") && body.contains("<a href=\"/projects/apt-trade/11680/2/\">은마</a>"));
    assert_eq!(get(&app, "/projects/apt-trade/abc/").await.0, StatusCode::NOT_FOUND);

    // 내 관심 아파트: today's new deals, the week's records, lookups by POST.
    let (status, body, _) = get(&app, "/projects/my-apt/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>내 관심 아파트 - 오늘 올라온 아파트 실거래가") && !body.contains("noindex"));
    assert!(body.contains("오늘 새로 올라온 실거래") && body.contains("투자 권유가 아닙니다"));
    let rows = body[body.find("id=\"aw-rows\"").unwrap()..].split("</table>").next().unwrap();
    assert_eq!(rows.matches("<tr data-tabs=\"0 3\">").count(), 2, "직거래 and the late correction are no news");
    assert!(rows.contains("href=\"/projects/apt-trade/28275/6/\">청라 &lt;호수&gt;</a>") && rows.contains("인천 서해구"));
    assert!(
        rows.contains("84㎡ 12층") && rows.contains("<strong>5억 5,900</strong>") && rows.contains("<span class=\"fx-down\">-3,000</span>")
    );
    let records = body[body.find("id=\"aw-top\"").unwrap()..].split("</table>").next().unwrap();
    assert_eq!(records.matches("data-apt=\"6\"").count(), 1);
    assert!(records.contains("5억 900") && records.contains("<span class=\"fx-up\">+9.8%</span>") && records.contains("이후 거래 기준"));
    assert!(body.contains("data-name=\"은마\""), "busy complex to start with");
    let lookup = |form: &'static str| {
        let app = app.clone();
        async move {
            let request = Request::post("/projects/api/my-apt/")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(form))
                .unwrap();
            let response = app.oneshot(request).await.unwrap();
            assert_eq!(
                response.headers().get("cache-control").map(|v| v.to_str().unwrap()),
                response.status().is_success().then_some("no-store")
            );
            (response.status(), String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap())
        }
    };
    let (status, body) = lookup("ids=6,2,9999,x").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.find("data-saved=\"6\"").unwrap() < body.find("data-saved=\"2\"").unwrap(), "in the order asked for");
    assert!(!body.contains("9999") && !body.contains("<html"));
    let mine = body.split("data-saved=\"2\"").next().unwrap();
    assert!(mine.contains("data-main=\"84\"") && mine.contains("인천 서해구 청라동") && mine.contains("<polyline points="));
    assert!(
        mine.contains("<span class=\"aw-v\">5억 2,900</span>") && mine.contains("<span class=\"aw-v fx-down\">-5.4%</span>"),
        "latest against the record"
    );
    assert_eq!(mine.matches("<li data-seen=").count(), 3, "the 직거래 is listed, the late correction is not");
    assert!(mine.contains("<span class=\"muted\">직거래</span>") && mine.contains("직전보다 -3,000"));
    let (_, body) = lookup("q=%EC%B2%AD%EB%9D%BC%ED%98%B8+%EC%9D%B8%EC%B2%9C").await; // 청라호 인천
    assert!(body.contains("이 이름의 단지가 없습니다."), "the name has a sign in between");
    let (_, body) = lookup("q=%EC%9D%B8%EC%B2%9C+%EC%B2%AD%EB%9D%BC").await; // 인천 청라
    assert!(body.contains("data-apt=\"6\"") && body.contains("청라 &lt;호수&gt;"));
    for bad in ["", "q=", "q=%EC%95%84", "other=1"] {
        assert_eq!(lookup(bad).await.0, StatusCode::BAD_REQUEST, "{bad}");
    }
    assert!(lookup("ids=").await.1.trim().is_empty());
    assert_eq!(get(&app, "/projects/api/my-apt/").await.0, StatusCode::NOT_FOUND);
    let (_, body, _) = get(&app, "/projects/apt-trade/11680/2/").await;
    assert!(body.contains("data-apt=\"2\" data-name=\"은마\"") && body.contains("projects/js/my-apt.js"), "save button");

    // IPO calendar and per-offering pages (past offerings stay).
    let (_, body, _) = get(&app, "/projects/ipo/").await;
    assert!(body.contains("href=\"/projects/ipo/01234567/\">테스트바이오</a>") && body.contains("15,000"));
    assert!(body.contains("청약 예정 </span>D-3") && body.contains("지난로보틱스"));
    let (status, body, _) = get(&app, "/projects/ipo/01234567/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>테스트바이오 공모주 청약 일정 · 공모가 15,000원 · 한국투자증권"));
    assert!(body.contains("id=\"ipo-calc\"") && body.contains("1,000,000주") && body.contains("증거금은 약 75,000원"));
    assert!(body.contains("공모주 청약 일정</a> › <span aria-current=\"page\">테스트바이오</span>"));
    let (status, body, _) = get(&app, "/projects/ipo/07654321/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("청약 마감") && !body.contains("id=\"ipo-calc\""));
    // Final price and result, a price range before that, and a withdrawal.
    let (_, body, _) = get(&app, "/projects/ipo/02000001/").await;
    assert!(body.contains("<title>확정전자 공모주 청약 경쟁률 41.38대 1 · 확정 공모가 6,000원 · 상장일 2026-12-22"));
    for want in ["31,646건", "42.93%", "12,000,000,000원", "8,000~11,000원", "하단보다 25.0% 낮음", "rcpNo=20261216000003"] {
        assert!(body.contains(want), "{want}");
    }
    assert!(!body.contains("17,600,000,000"), "nothing from before the price was set");
    let (_, body, _) = get(&app, "/projects/ipo/02000003/").await;
    assert!(body.contains("희망 공모가 8,000~11,000원") && body.contains("공모가 확정 전입니다") && !body.contains("확정 공모가 8,000원"));
    let (_, body, _) = get(&app, "/projects/ipo/02000002/").await;
    assert!(body.contains("<title>철회기전 공모주 청약 철회") && body.contains("공모 철회") && !body.contains("id=\"ipo-calc\""));
    let (_, body, _) = get(&app, "/projects/ipo/").await;
    assert!(body.contains("41.38:1") && body.contains("8,000~11,000"));
    for path in ["/", "/projects/finance/"] {
        let (_, body, _) = get(&app, path).await;
        assert!(body.contains("희망소재") && !body.contains("철회기전"), "{path}");
    }
    assert_eq!(get(&app, "/projects/ipo/99999999/").await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&app, "/projects/ipo/abc/").await.0, StatusCode::NOT_FOUND);
    let (_, body, _) = get(&app, "/projects/finance/").await;
    assert!(body.contains("href=\"/projects/ipo/01234567/\">테스트바이오</a>"));

    // Stock indices: hub cards, per-index page, unknown index.
    let (status, body, _) = get(&app, "/projects/stock-index/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>코스피·코스닥 지수 오늘 2,500.00"));
    assert!(body.contains("href=\"/projects/stock-index/kospi/\"") && body.contains("12조 3,456억원") && body.contains("3,380조원"));
    assert!(body.contains("금융위원회 지수시세정보") && !body.contains("noindex"));
    // Foreign money by month, with its source and how it differs from net buying.
    let month = |n: u32| {
        (unluckystrike::jobs::apt_trade::month_start(unluckystrike::util::today_kst(), 0) - chrono::Months::new(n))
            .format("%Y-%m")
            .to_string()
    };
    assert!(
        body.contains("id=\"foreign-funds\"")
            && body.contains("한국은행 경제통계시스템(ECOS)")
            && body.contains("외국인 순매수와 다릅니다")
    );
    let row = format!(
        "<tr><td>{}</td><td class=\"num fx-down\">-13.0</td><td class=\"num fx-up\">+2.5</td><td class=\"num fx-down\">-10.5</td></tr>",
        month(2)
    );
    assert!(body.contains(&row) && body.contains(&month(13)) && !body.contains(&format!("<td>{}</td>", month(14))));
    let (status, body, _) = get(&app, "/projects/stock-index/kosdaq/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>코스닥 지수 오늘 800.00 (-0.06%)") && body.contains("data-chart-panel=\"1y\""));
    assert!(body.contains("코스피·코스닥</a> › <span aria-current=\"page\">코스닥</span>"));
    assert!(body.contains("href=\"/projects/stock-index/#foreign-funds\"") && !body.contains("ECOS"));
    let (_, body, _) = get(&app, "/projects/finance/").await;
    // Foreign money: the month, the one before, 3 and 12 months added up.
    assert!(
        body.contains("외국인 증권투자 자금")
            && ["-13.0", "-14.0", "-42.0", "-222.0"].iter().all(|v| body.contains(&format!("<td class=\"num fx-down\">{v}</td>")))
            && body.contains("<td class=\"num fx-up\">+30.0</td>")
    );
    assert!(body.contains("<th scope=\"col\" class=\"num\">시가총액</th>") && body.contains("3,380조"));
    assert!(body.contains("uses the Bureau of Economic Analysis (BEA) Data API"));
    assert_eq!(get(&app, "/projects/stock-index/nikkei/").await.0, StatusCode::NOT_FOUND);

    // Oil: both series with won per liter at the stored dollar rate.
    let (status, body, _) = get(&app, "/projects/oil-price/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>국제유가 오늘 WTI 70.00달러"));
    assert!(body.contains("98,000원") && body.contains("616.4원") && body.contains("id=\"oil-chart-brent\""));
    assert!(body.contains("<td class=\"num\">4.00</td>"));

    // Gold: won per gram and per 돈, by weight and purity, and the hub row.
    let (status, body, _) = get(&app, "/projects/gold-price/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>금 시세 오늘 한 돈 733,275원, 1g 195,540원"));
    assert!(body.contains("data-price=\"195540.0\"") && body.contains("id=\"gold-chart\"") && body.contains("projects/js/gold-price.js"));
    assert!(body.contains("<td class=\"num\">549,956</td>") && body.contains("<td class=\"num\">195,540,000</td>"), "18K 한 돈, 1kg");
    assert!(body.contains("103.3") && body.contains("금융위원회·한국거래소") && body.contains("투자 권유가 아닙니다"));
    assert!(!body.contains("name=\"robots\" content=\"noindex\""));
    let (_, body, _) = get(&app, "/projects/finance/").await;
    assert!(body.contains("href=\"/projects/gold-price/\">금 1g</a>") && body.contains(">195,540</td>"));

    // Deposit and loan comparisons.
    let (status, body, _) = get(&app, "/projects/deposit-rates/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("은행 2.80%·저축은행 3.30% 기본금리 순위</title>"));
    // 1,000만원 12개월 at the base rate: 2.8% 단리 세후 236,880원, 3.3% 월복리 세후 283,441원.
    assert!(body.contains("236,880원") && body.contains("283,441원") && body.contains("id=\"pr-calc\""));
    // Banks and savings banks are ranked apart, by base rate: the 7% preferential rate comes second.
    let (_, body, _) = get(&app, "/projects/savings-rates/").await;
    let at = |needle: &str| body.find(needle).unwrap_or_else(|| panic!("{needle} missing"));
    let (bank, savings_bank) = (at("id=\"pr-bank-table\""), at("id=\"pr-savings-bank-table\""));
    assert!(bank < at("<summary>우리 적금") && at("<summary>우리 적금") < at("<summary>조건부 적금"));
    assert!(at("<summary>조건부 적금") < savings_bank && savings_bank < at("<summary>저축 적금"));
    assert!(at("<summary>저축 적금") < at("<summary>2년 적금"), "no 12-month rate goes last");
    assert_eq!(body.matches("' hidden>").count(), 1, "only the product without a 12-month rate is hidden");
    assert!(body.contains("대상 반려동물 양육중인 개인고객 · <span class=\"nowrap\">한도 30만원") && !body.contains("대상 제한없음"));
    assert!(body.contains("최고금리로는 우대은행 조건부 적금 연 7.00%"), "FAQ still names the highest preferential rate");
    // 월 50만원 12개월 3% 단리: 97,500원, 세후 82,485원.
    assert!(body.contains("82,485원") && body.contains("정액적립식"));
    // A 30만원 limit stops the interest there: 월 30만원 2% is 32,994원 after tax, not 54,990원.
    assert!(body.contains("32,994원<small class=\"pr-capped\">월 30만원 기준</small>") && !body.contains("54,990원"));
    assert!(body.contains("data-limit=\"300000\" data-limit-text=\"30만원\""));
    let (_, body, _) = get(&app, "/projects/mortgage-rates/").await;
    assert!(body.contains("최저 연 3.71%") && body.contains("아파트 · 분할상환방식 · 고정금리") && body.contains("1.2%"));
    let (_, body, _) = get(&app, "/projects/credit-loan-rates/").await;
    assert!(body.contains("900점 초과") && body.contains("4.50%") && body.contains("5.90%"));
    let (_, body, _) = get(&app, "/projects/jeonse-loan-rates/").await;
    assert!(body.contains("<meta name=\"robots\" content=\"noindex\">") && body.contains("fx-empty"));

    // Dashboard and home read stored quotes and disclosures.
    let (_, body, _) = get(&app, "/projects/finance/").await;
    assert!(body.contains("href=\"/projects/stock-index/kospi/\">코스피</a>") && body.contains("주요사항보고서"));
    assert!(body.contains("href=\"/projects/deposit-rates/\"") && body.contains("href=\"/projects/oil-price/\">WTI</a>"));
    assert!(body.contains("적금 12개월 기본") && body.contains("우리은행 우리 적금"), "hub names the same product as the ranking");
    // Home portal: market strip, schedule, rates, apartments, directory.
    let (_, body, _) = get(&app, "/").await;
    assert!(body.contains("<title>Unlucky Strike</title>"), "home title is the site name only");
    assert!(
        body.contains("<meta property=\"og:title\" content=\"Unlucky Strike\">")
            && body.contains("<meta name=\"twitter:title\" content=\"Unlucky Strike\">")
    );
    assert!(body.contains("<meta property=\"og:description\" content=\"\">"), "share preview shows no description line");
    assert!(body.contains("<a class=\"hm-tile\" href=\"/projects/exchange-rate/usd/\">") && body.contains("1,400.00"));
    assert!(body.contains("href=\"/projects/stock-index/kospi/\"") && body.contains("2,500.00"));
    assert!(body.contains(">테스트바이오</a>") && body.contains(">[서울] 테스트 자이</a>") && !body.contains("잔여 힐스"));
    assert!(body.contains(">신정(1월 1일)</a>") || body.contains("공휴일</span>"));
    assert!(body.contains("3.25%") && body.contains("2.80%") && body.contains("우리은행 WON플러스예금"));
    assert!(body.contains("2026년 49주") && body.contains("+0.10%"));
    assert!(
        body.contains("action=\"/projects/saju-personality-test/\" method=\"get\"")
            && body.contains("formaction=\"/projects/lunar-converter/\"")
    );
    assert!(body.contains(">솔리테어</a>") && body.contains(">첫 글</a>"));

    // 배당 ETF: list, detail with history/annual/chart/calculator, empty and unknown tickers, hub panel.
    let (status, body, _) = get(&app, "/projects/etf/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>배당 ETF 분배금 정리 - JEPI·WKLY 배당금"));
    assert!(body.contains("href=\"/projects/etf/JEPI/\">JEPI</a>") && body.contains("월배당") && body.contains("주배당"));
    assert!(body.contains("id=\"etf-calc-data\"") && body.contains("<small class=\"etf-tag\">예정</small>"));
    assert!(body.contains("등록된 분배금 없음"), "ETF without payments is listed");
    let (status, body, _) = get(&app, "/projects/etf/JEPI/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>JEPI 배당금 - 최근 분배금 $0."), "title");
    assert!(body.contains("연도별 JEPI 분배금") && body.contains("JEPI 배당 지급 이력") && body.contains("$0.4512"));
    assert!(body.contains("<svg viewBox=\"0 0 600 150\"") && body.contains("1,400.00원") && body.contains("월배당"));
    assert!(body.contains("\"FAQPage\"") && !body.contains("noindex") && !body.contains("cdn.jsdelivr"));
    let (status, body, _) = get(&app, "/projects/etf/EMPTY/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<meta name=\"robots\" content=\"noindex\">") && body.contains("아직 등록된 EMPTY 분배금이 없습니다"));
    assert_eq!(get(&app, "/projects/etf/NOPE/").await.0, StatusCode::NOT_FOUND);
    let (_, body, _) = get(&app, "/projects/finance/").await;
    assert!(body.contains("id=\"mm-etf\"") && body.contains("href=\"/projects/etf/JEPI/\">JEPI</a>"));

    // Exchange rates: hub table, per-currency page, empty and unknown currencies.
    let (_, body, _) = get(&app, "/projects/exchange-rate/").await;
    assert!(body.contains("href=\"/projects/exchange-rate/usd/\">달러 환율</a>"));
    assert!(body.contains("<strong>1,400.00</strong>") && body.contains("<strong>900.50</strong>"));
    assert!(body.contains("id=\"fx-data\"") && !body.contains("noindex"));
    let (status, body, _) = get(&app, "/projects/exchange-rate/usd/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>달러 환율 오늘 1USD 1,400.00원"));
    assert!(body.contains("data-chart-panel=\"1y\"") && body.contains("52주 최고") && body.contains("1,000 USD"));
    assert!(body.contains("환율</a> › <span aria-current=\"page\">달러 환율</span>"));
    assert!(body.contains("매매기준율 · 한국수출입은행") && body.contains("전일 대비") && !body.contains("ECOS"));
    // A currency with weekly rates says so.
    let (_, body, _) = get(&app, "/projects/exchange-rate/vnd/").await;
    assert!(body.contains("주간 고시환율 · 관세청") && body.contains("전주 대비") && body.contains("최근 20주"));
    assert!(!body.contains("전일 대비") && !body.contains("한국수출입은행") && body.contains("data-chart-panel=\"1y\""));
    let (_, body, _) = get(&app, "/projects/exchange-rate/vnd/1000000/").await;
    assert!(body.contains("주간 고시환율로 환산") && body.contains("· 관세청</p>"));
    let (status, body, _) = get(&app, "/projects/exchange-rate/eur/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<meta name=\"robots\" content=\"noindex\">") && body.contains("fx-empty"));
    assert_eq!(get(&app, "/projects/exchange-rate/xyz/").await.0, StatusCode::NOT_FOUND);
    assert!(body.contains("noindex"));
    // 환율 진단: real value, policy gap and futures, only what is stored.
    let (_, body, _) = get(&app, "/projects/exchange-rate/jpy/").await;
    assert!(body.contains("id=\"fx-diag-title\"") && body.contains("하위 1% · 매우 낮은 편") && body.contains("가장 낮은 수준"));
    assert!(body.contains("일본 정책금리(일본은행 자료), 한국은행 기준금리"), "the BIS asks to name the central bank");
    assert!(body.contains("한국보다 1.75%p 낮음") && body.contains("일본 1.50%, 한국 3.25%"));
    assert!(body.contains("순매수 17,512계약") && body.contains("직전 보고보다 +12,688계약"));
    assert!(body.contains("id=\"fx-real-chart\"") && body.contains("BIS 공식 번역이 아니며") && body.contains("투자 권유가 아닙니다"));
    assert!(body.contains("과거와 비교하면 지금 엔화 가치는 낮은 편인가요?"));
    let (_, body, _) = get(&app, "/projects/exchange-rate/usd/").await;
    assert!(body.contains("상위 1% · 매우 높은 편") && body.contains("미국 3.75%(목표 상단)") && !body.contains("투기적 선물 포지션"));
    let (_, body, _) = get(&app, "/projects/exchange-rate/vnd/").await;
    assert!(!body.contains("fx-diag-title") && !body.contains("BIS"), "the BIS has no Vietnamese figures");
    // Ranking of real exchange rates.
    let (status, body, _) = get(&app, "/projects/real-exchange-rate/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h1>실질실효환율 순위</h1>") && !body.contains("noindex"));
    assert!(body.contains("원화 실질실효환율은 95.19로") && body.contains("href=\"/projects/exchange-rate/jpy/\">일본 엔</a>"));
    assert_eq!(body.matches("class=\"rx-pos\"").count(), 3);
    assert!(body.contains("국제결제은행(BIS), Effective exchange rates") && body.contains("BIS 공식 번역이 아니며"));
    // World house prices and household debt.
    let (status, body, _) = get(&app, "/projects/world-house-prices/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h1>세계 집값 상승률 순위</h1>") && !body.contains("noindex"));
    assert!(body.contains("2개국 중 2위") && body.contains("2개국 중 1번째로 높음") && body.contains("<strong>81.6%</strong>"));
    assert!(body.contains("id=\"wh-price-chart\"") && body.contains("id=\"wh-debt-chart\""));
    assert!(
        body.contains("BIS WS_SPP 1.0 (data set)")
            && body.contains("BIS total credit statistics")
            && body.contains("한국(한국은행), ")
            && body.contains("BIS 공식 번역이 아니며")
            && body.contains("투자 권유가 아닙니다")
    );
    // Amount pages ("1만엔 얼마"): listed amounts only.
    let (status, body, _) = get(&app, "/projects/exchange-rate/jpy/10000/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<title>1만엔 환율 90,050원 - 한국 돈으로 얼마?"));
    assert!(body.contains("<h1>1만엔은 한국 돈으로 얼마?</h1>") && body.contains("id=\"fx-fee\""));
    assert!(body.contains("href=\"/projects/exchange-rate/usd/10000/\">1만달러 얼마</a>"));
    assert_eq!(body.matches("\"@type\": \"FAQPage\"").count(), 1);
    let (_, body, _) = get(&app, "/projects/exchange-rate/usd/100/").await;
    assert!(body.contains("<h1>100달러는 한국 돈으로 얼마?</h1>") && body.contains("140,000"));
    assert!(body.contains("href=\"/projects/exchange-rate/usd/1000/\""));
    assert!(!body.contains("name=\"robots\""), "searched amounts stay indexed");
    let (status, body, _) = get(&app, "/projects/exchange-rate/usd/1/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<meta name=\"robots\" content=\"noindex, follow\">"), "other amounts stay out of search");
    assert_eq!(get(&app, "/projects/exchange-rate/jpy/12345/").await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&app, "/projects/exchange-rate/xyz/100/").await.0, StatusCode::NOT_FOUND);
    let (status, body, _) = get(&app, "/projects/exchange-rate/eur/100/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("noindex"));
    let (status, _, location) = get(&app, "/projects/exchange-rate").await;
    assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/projects/exchange-rate/")));

    // Salary table and per-amount pages (computed, no data needed).
    let (status, body, _) = get(&app, "/projects/salary-calculator/table/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("href=\"/projects/salary-calculator/4000/\">4,000만원</a>") && body.contains("2,935,803"));
    let (status, body, _) = get(&app, "/projects/salary-calculator/4000/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h1>연봉 4,000만원 실수령액") && body.contains("2,935,803원"));
    assert!(body.contains("href=\"/projects/salary-calculator/4100/\"") && body.contains("?annual=40000000"));
    assert!(body.contains("\"@type\": \"BreadcrumbList\"") && body.contains("연봉 실수령액 계산기"));
    assert_eq!(body.matches("\"@type\": \"FAQPage\"").count(), 1);
    assert_eq!(get(&app, "/projects/salary-calculator/4050/").await.0, StatusCode::NOT_FOUND);
    let (status, body, _) = get(&app, "/projects/salary-calculator/15000/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("연봉 1억 5,000만원 실수령액"));
    for path in [
        "/projects/unemployment-benefit-calculator/",
        "/projects/acquisition-tax-calculator/",
        "/projects/brokerage-fee-calculator/",
        "/projects/car-tax-calculator/",
        "/projects/hourly-wage-calculator/",
    ] {
        let (status, body, _) = get(&app, path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(body.matches("\"@type\": \"FAQPage\"").count(), 1, "{path}");
        assert!(body.contains("관련 도구"), "{path}");
    }

    // 사주 성격 테스트 and per-type pages (fixed content, no data needed).
    let (status, body, _) = get(&app, "/projects/saju-personality-test/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h1>사주 성격 테스트</h1>") && body.contains("id=\"saju-data\""));
    assert!(body.contains("href=\"/projects/saju-personality-test/gap-mok/\"") && body.contains("images/saju/og.png"));
    assert_eq!(body.matches("\"@type\": \"FAQPage\"").count(), 1);
    let (status, body, _) = get(&app, "/projects/saju-personality-test/gap-mok/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("갑목(甲木) 일간 성격") && body.contains("images/saju/gap-mok.png"));
    assert!(body.contains("href=\"/projects/saju-personality-test/gi-to/\"") && !body.contains("property=\"og:title\""));
    assert!(body.contains("\"@type\": \"BreadcrumbList\"") && body.contains("사주 성격 테스트"));
    let (status, body, _) = get(&app, "/projects/saju-personality-test/gap-mok/?m=water").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("생각이 깊은 큰 나무") && body.contains("충전 모드") && body.contains("property=\"og:title\""));
    assert!(body.contains("rel=\"canonical\" href=\"https://unluckystrike.com/projects/saju-personality-test/gap-mok/\""));
    let (_, body, _) = get(&app, "/projects/saju-personality-test/gap-mok/?m=bogus").await;
    assert!(!body.contains("property=\"og:title\""));
    assert_eq!(get(&app, "/projects/saju-personality-test/nope/").await.0, StatusCode::NOT_FOUND);

    // 경제 출생증명서 and 징크스 연구소 are gone (their KOSPI and price history had
    // no licence for a site with ads): old links go on, nothing links to them.
    for (old, new) in [
        ("birth-economy/", "/tools/originals/"),
        ("birth-economy/?d=1990-05-12", "/tools/originals/"),
        ("birth-economy/1997/", "/projects/lunar-converter/1997/"),
        ("jinx-lab/", "/tools/originals/"),
        ("jinx-lab/santa-rally/", "/tools/originals/"),
        ("jinx-lab/day/12-06/", "/tools/originals/"),
    ] {
        let (status, _, location) = get(&app, &format!("/projects/{old}")).await;
        assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some(new)), "{old}");
    }
    assert_eq!(get(&app, "/projects/birth-economy/3000/").await.0, StatusCode::NOT_FOUND);
    for path in [
        "/",
        "/projects/",
        "/tools/",
        "/tools/originals/",
        "/about",
        "/projects/saju-personality-test/",
        "/projects/saju-personality-test/gap-mok/",
    ] {
        let (status, body, _) = get(&app, path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(!["birth-economy", "jinx-lab", "출생증명서", "징크스"].iter().any(|w| body.contains(w)), "{path}");
    }

    // 로또: generator with the latest draw, and one 당첨번호 page (chosen
    // round, ticket check, statistics, full list). No page per round.
    let now = chrono::Utc::now().with_timezone(&*unluckystrike::util::KST).naive_local();
    let latest = unluckystrike::lotto::latest_drawn(now);
    let last = test_draw(latest);
    let last_text = last.numbers.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ");
    let (status, body, _) = get(&app, "/projects/lotto-number-generator/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(&format!("{latest}회 당첨번호</strong>")) && body.contains("id=\"lotto-gen-data\""));
    assert!(body.contains("href=\"/projects/lotto-results/#lr-stats\""), "generator links to the stats part");
    assert!(body.contains("\"recent\":[") && !body.contains("&quot;recent"), "generator JSON is not escaped");
    assert!(body.contains("value=\"hot\"") && body.contains("id=\"lotto-board\"") && body.contains("FAQPage"));
    let (status, body, _) = get(&app, "/projects/lotto-results/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(&format!("<title>로또 당첨번호 조회 - {latest}회 당첨번호")), "results title");
    assert!(body.contains(&format!("당첨번호는 {last_text}, 보너스 {}", last.bonus)), "results description");
    assert!(!body.contains("noindex") && body.contains("href=\"/projects/lotto-results/?page=2#lr-all\""));
    assert!(body.contains("동행복권 로또6/45 당첨결과"), "source line");
    assert!(body.contains(&format!("aria-label=\"당첨번호 {last_text}, 보너스 {}\"", last.bonus)));
    assert!(body.contains("등수별 당첨금과 당첨자 수") && body.contains("55,000,000원") && body.contains("비과세"));
    assert!(body.contains(&format!("href=\"/projects/lotto-results/?round={}#lr-draw\" rel=\"nofollow\">‹ {}회", latest - 1, latest - 1)));
    assert!(body.contains(&format!("{}회(추첨 전)", latest + 1)), "next round link");
    assert!(body.contains("번호 통계") && body.contains("1등 당첨금 기록"), "statistics part");
    assert_eq!(body.matches("<tr data-n=").count(), 45);
    assert!(body.contains("lotto-results.js"));
    assert_eq!(get(&app, "/projects/lotto-results/?page=2").await.0, StatusCode::OK);
    assert_eq!(get(&app, "/projects/lotto-results/?page=999").await.0, StatusCode::NOT_FOUND);
    // A chosen round shows in the same page, noindex (canonical stays the plain page).
    let (status, body, _) = get(&app, "/projects/lotto-results/?round=5").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("제5회 당첨번호") && body.contains("noindex"), "round 5 in the panel");
    assert!(body.contains("rel=\"canonical\" href=\"https://unluckystrike.com/projects/lotto-results/\""), "canonical");
    let (_, body, _) = get(&app, "/projects/lotto-results/?round=13%ED%9A%8C").await;
    assert!(body.contains("제13회 당첨번호") && body.contains("다음 회차로 이월"), "round without a 1등 winner");
    let (status, body, _) = get(&app, &format!("/projects/lotto-results/?round={}", latest + 1)).await;
    assert_eq!(status, StatusCode::OK, "the coming round");
    assert!(body.contains("noindex") && body.contains("오후 8시 35분</strong>에 추첨"));
    for bad in ["abc".to_string(), "0".to_string(), (latest + 2).to_string()] {
        let (status, body, _) = get(&app, &format!("/projects/lotto-results/?round={bad}")).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains(&format!("1회부터 {latest}회 사이 회차를 입력하세요.")), "round error for {bad}");
    }
    // Checking a ticket: the chosen round plus every draw (the latest numbers win at least once).
    let my = last.numbers.iter().map(|n| n.to_string()).collect::<Vec<_>>().join("+");
    let (status, body, _) = get(&app, &format!("/projects/lotto-results/?my={my}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("1등 당첨</strong>") && body.contains("번 당첨</strong>") && body.contains("noindex"), "ticket check");
    let (_, body, _) = get(&app, &format!("/projects/lotto-results/?round=5&my={my}")).await;
    assert!(body.contains("<strong>5회</strong>") && body.contains("name=\"round\" value=\"5\""), "check against round 5");
    let (_, body, _) = get(&app, "/projects/lotto-results/?my=1+2+3").await;
    assert!(body.contains("번호 6개를 입력하세요."));
    assert_eq!(get(&app, "/projects/lotto-results/5/").await.0, StatusCode::NOT_FOUND, "no page per round");
    assert_eq!(get(&app, "/projects/lotto-statistics/").await.0, StatusCode::NOT_FOUND, "no statistics page");

    // 음력 양력 변환기 and per-year 음력 달력 pages.
    let (status, body, _) = get(&app, "/projects/lunar-converter/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h1>음력 양력 변환기</h1>") && body.contains("js/korean-lunar.js") && body.contains("윤달 있는 해"));
    assert!(body.contains("href=\"/projects/lunar-converter/2027/\"") && body.contains("FAQPage"));
    let (status, body, _) = get(&app, "/projects/lunar-converter/2027/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h1>2027년 음력 달력</h1>") && body.contains("정미년") && body.contains("2027년 2월 7일(일)"));
    assert!(body.contains("음력 양력 변환기</a> › <span aria-current=\"page\">2027년 음력 달력"), "breadcrumb under the converter");
    assert!(
        body.contains("무슨 해? 정미년 양띠") && body.contains("4일 입춘") && body.contains("입춘(2월 4일 10:46)"),
        "year name and solar terms"
    );
    assert!(body.contains("data-year=\"2027\"") && body.contains("projects/js/lunar-converter.js"), "converter on the year page");
    assert!(body.contains("href=\"/projects/moving-days/2027/\"") && body.contains("href=\"/projects/solar-terms/2027/\""));
    let (_, body, _) = get(&app, "/projects/lunar-converter/1967/").await;
    assert!(body.contains("음력 양력 변환, 설날·추석") && body.contains("환갑은 2027년") && !body.contains("/projects/moving-days/1967/"));
    // 손 없는 날 and 24절기·복날, one page per year.
    let (status, body, _) = get(&app, "/projects/moving-days/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h1>손 없는 날</h1>") && body.contains("href=\"/projects/moving-days/2027/\"") && body.contains("FAQPage"));
    let (status, body, _) = get(&app, "/projects/moving-days/2027/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h1>2027년 손 없는 날</h1>") && body.contains("1월은 6일(수), 7일(목), 16일(토), 17일(일), 26일(화), 27일(수)"));
    let (status, body, _) = get(&app, "/projects/solar-terms/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h1>24절기 날짜와 뜻</h1>") && body.contains("다음 절기는"));
    let (status, body, _) = get(&app, "/projects/solar-terms/2027/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("2월 4일(목) 10:46") && body.contains("7월 20일(화)") && body.contains("8월 9일(월)"), "입춘 and 복날");
    for path in ["moving-days/2025", "moving-days/2030", "solar-terms/2025", "solar-terms/2030"] {
        assert_eq!(get(&app, &format!("/projects/{path}/")).await.0, StatusCode::NOT_FOUND, "{path}");
    }
    assert_eq!(get(&app, "/projects/lunar-converter/1900/").await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&app, "/projects/lunar-converter/2051/").await.0, StatusCode::NOT_FOUND);

    // CD 판본 해독기: tables rendered on the page, data JSON for the script.
    let (status, body, _) = get(&app, "/projects/cd-pressing-decoder/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("<h1>CD 판본 해독기</h1>") && body.contains("id=\"cdp-data\"") && body.contains("FAQPage"));
    assert!(body.contains("IFPI 98xx") && body.contains("IFPI L551~L560") && body.contains("MADE IN W. GERMANY BY PDO"));
    assert!(body.contains("projects/js/cd-pressing-decoder.js") && body.contains("href=\"/tools/originals/\""));

    // incoming: says so without releases, then follows the table.
    let (status, body, _) = get(&app, "/projects/incoming/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("<h1>incoming</h1>")
            && body.contains("릴리스 정보를 아직 가져오지 못했습니다")
            && body.contains("brew install incoming")
    );
    sqlx::raw_sql(
        r#"INSERT INTO projects_softwarerelease (project, tag, published_at, notes, assets) VALUES
           ('incoming', '9.1.0', '2026-12-30T16:00:00Z', '* <b>새 기능</b> by @psmng in https://github.com/o/r/pull/1', '[]'),
           ('incoming', '9.0.0', '2026-12-29T00:00:00Z', '', '[{"name":"incoming_9.0.0-1_amd64.deb","size":133838,"url":"https://github.com/week-end-manufacture/incoming/releases/download/9.0.0/incoming_9.0.0-1_amd64.deb"}]')"#,
    )
    .execute(&sqlx::PgPool::connect(&std::env::var("TEST_DATABASE_URL").unwrap()).await.unwrap())
    .await
    .unwrap();
    let (_, body, _) = get(&app, "/projects/incoming/").await;
    assert!(body.contains("<strong>9.1.0</strong>") && body.contains("2026-12-31") && body.contains("\"softwareVersion\": \"9.1.0\""));
    assert!(body.contains("&lt;b&gt;새 기능&lt;") && !body.contains("<b>새 기능"), "notes are escaped");
    assert!(body.contains("9.1.0 패키지는 아직 올라오지 않아 9.0.0 파일을") && body.contains("/download/9.0.0/incoming_9.0.0-1_amd64.deb"));
    assert!(body.contains("앱·프로그램</a> › <span aria-current=\"page\">incoming"), "breadcrumb");
    let (status, _, location) = get(&app, "/tools/developer/").await;
    assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/tools/documents/")));
    let (_, body, _) = get(&app, "/tools/documents/").await;
    assert!(body.contains("<title>무료 문서·도구 모음 -") && body.contains("정규식 테스터") && body.contains("웹캠 테스트"));
    let (_, body, _) = get(&app, "/tools/apps/").await;
    assert!(body.contains("<title>무료 앱·프로그램 모음 -"));
    assert!(body.contains("href=\"/projects/incoming/\""));

    let (status, body, _) = get(&app, "/tools/originals/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("CD 판본 해독기") && body.contains("사주 성격 테스트"));
    let (_, body, _) = get(&app, "/projects/saju-personality-test/gap-mok/").await;
    assert!(body.contains("id=\"new-year\"") && body.contains("href=\"/projects/lunar-converter/\""));
    let (_, body, _) = get(&app, "/projects/saju-personality-test/").await;
    assert!(
        body.contains("href=\"/projects/saju-personality-test/gye-su/#new-year\"")
            && body.contains("data-lunar-url=\"/projects/lunar-converter/\"")
    );
    let (_, body, _) = get(&app, "/projects/salary-calculator/").await;
    assert!(
        body.contains("class=\"box side-originals\"")
            && body.contains("<li><a href=\"/projects/year-end-tax-calculator/\">연말정산 계산기</a></li>")
    );
    let (_, body, _) = get(&app, "/projects/year-end-tax-calculator/").await;
    assert!(body.contains("href=\"/tools/calculators/\"") && body.contains("id=\"year-end-checklist\""), "year-end tax in catalog");
    // Law changes that start with 2027 income must not read as part of this settlement.
    assert!(
        body.contains("id=\"yt-changes\"")
            && body.contains("연 1,400만 원")
            && body.contains("9세 이상, 2017년생 제외")
            && body.contains("1월 15일(금)"),
        "year-end tax law changes"
    );
    // FRED's terms allow neither commercial use nor storing its data.
    for path in ["/", "/projects/finance/", "/projects/oil-price/", "/projects/us-economy/", "/projects/us-interest-rates/"] {
        let (_, body, _) = get(&app, path).await;
        assert!(!body.contains("FRED"), "no FRED data on {path}");
    }
    let (_, body, _) = get(&app, "/projects/car-tax-calculator/").await;
    assert!(
        body.contains("<h1>자동차세 계산기 (연납 할인)</h1>")
            && body.contains("519,740원")
            && body.contains("href=\"/tools/calculators/\"")
    );
    let (_, body, _) = get(&app, "/projects/hourly-wage-calculator/").await;
    assert!(body.contains("<h1>시급 계산기 (주휴수당 포함)</h1>") && body.contains("id=\"reverse-wage\""));
    let (status, body, _) = get(&app, "/projects/public-holidays/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("연차 꿀팁") && body.contains("대체공휴일(설날)") && body.contains("href=\"/tools/calculators/\""));
    assert!(
        body.contains("<title>2027 공휴일·빨간날 총정리")
            && body.contains("12월 31일은 공휴일인가요?")
            && body.contains("1월 1일부터 3일까지 사흘")
    );
    assert!(
        body.contains("2027년 월별 빨간날과 근무일수")
            && body.contains("<strong>246일</strong>")
            && body.contains("2027년 설날 연휴: 2월 6일(토)~9일(화), 4일")
            && body.contains("2027년 추석 연휴: 9월 14일(화)~16일(목), 3일")
            && body.contains("href=\"/projects/lunar-converter/2027/\"")
            && body.contains("설날 연휴 2월 6일(토)~9일(화) 4일,"),
        "holiday season sections"
    );
    let (_, body, _) = get(&app, "/projects/vat-calculator/").await;
    assert!(body.contains("2027년 지급분부터 2.2%"), "freelancer withholding rate from 2027");
    assert!(
        body.contains("금액별 부가세 표")
            && body.contains("909,091원")
            && body.contains("2027년 1월 25일(월)")
            && body.contains("100만 원 부가세는 얼마인가요?"),
        "vat guide sections"
    );

    // Sitemap index and section sitemaps, robots, ads.txt, IndexNow key.
    let (status, index, _) = get(&app, "/sitemap.xml").await;
    assert_eq!(status, StatusCode::OK);
    assert!(index.contains("<sitemapindex"), "sitemap.xml is an index");
    let mut body = String::new();
    // The gallery section is empty until the upload checks add photo posts
    // (see gallery_site_checks); an empty section is left out of the index.
    assert!(!index.contains("sitemap-gallery.xml"), "empty gallery section listed");
    for (slug, _) in unluckystrike::handlers::sitemap::SECTIONS.iter().filter(|(s, _)| *s != "gallery") {
        let loc = format!("https://unluckystrike.com/sitemap-{slug}.xml");
        assert!(index.contains(&format!("<loc>{loc}</loc>")), "index lists {slug}");
        let (status, section, _) = get(&app, &format!("/sitemap-{slug}.xml")).await;
        assert_eq!(status, StatusCode::OK, "sitemap-{slug}.xml");
        assert!(section.contains("<urlset") && section.contains("<url><loc>"), "sitemap-{slug}.xml has URLs");
        body.push_str(&section);
    }
    let (_, section, _) = get(&app, "/sitemap-lunar-years.xml").await;
    assert!(
        section.contains("/projects/lunar-converter/1901/<") && section.contains("/projects/lunar-converter/2050/<"),
        "lunar years section"
    );
    assert!(section.contains("<lastmod>"), "year pages have lastmod");
    let (_, section, _) = get(&app, "/sitemap-almanac-years.xml").await;
    assert!(section.contains("/projects/moving-days/2027/<") && section.contains("/projects/solar-terms/2029/<"), "almanac section");
    assert_eq!(get(&app, "/sitemap-jinx-days.xml").await.0, StatusCode::NOT_FOUND, "jinx day pages are noindex");
    let (_, section, _) = get(&app, "/sitemap-exchange-amounts.xml").await;
    assert!(section.contains("/projects/exchange-rate/jpy/10000/<") && !section.contains("/projects/exchange-rate/jpy/<"));
    assert!(
        section.contains("/projects/exchange-rate/usd/500/<") && !section.contains("/projects/exchange-rate/usd/1/<"),
        "noindex amounts out"
    );
    for (path, indexed) in [("cny/10", true), ("thb/500", true), ("thb/5000", false)] {
        assert_eq!(section.contains(&format!("/projects/exchange-rate/{path}/<")), indexed, "{path} in the sitemap");
        let (status, body, _) = get(&app, &format!("/projects/exchange-rate/{path}/")).await;
        assert_eq!((status, body.contains("noindex")), (StatusCode::OK, !indexed), "{path}");
    }
    let (status, _, _) = get(&app, "/sitemap-nope.xml").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let key = Config::from_env().indexnow_key;
    let (status, key_body, _) = get(&app, &format!("/{key}.txt")).await;
    assert_eq!((status, key_body.as_str()), (StatusCode::OK, key.as_str()), "IndexNow key file");
    let (status, _, _) = get(&app, "/0000000000000000.txt").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for loc in [
        "/blog/1<",
        "/blog/%ED%8C%8C%EC%9D%B4%EC%8D%AC<",
        "/privacy<",
        "/tools/games/<",
        "/projects/loan-calculator/<",
        "/projects/salary-calculator/<",
        "/projects/lotto-number-generator/<",
        "/projects/lotto-results/<",
        "/projects/webcam-test/<",
        "/projects/vat-calculator/<",
        "/projects/etf/<",
        "/projects/etf/JEPI/<",
        "/projects/etf/WKLY/<",
        "/projects/exchange-rate/<",
        "/projects/exchange-rate/usd/<",
        "/projects/exchange-rate/jpy/<",
        "/projects/exchange-rate/jpy/10000/<",
        "/projects/exchange-rate/usd/500/<",
        "/projects/ipo/<",
        "/projects/ipo/01234567/<",
        "/projects/ipo/07654321/<",
        "/projects/stock-index/<",
        "/projects/stock-index/kospi/<",
        "/projects/stock-index/kosdaq/<",
        "/projects/oil-price/<",
        "/projects/gold-price/<",
        "/projects/deposit-rates/<",
        "/projects/credit-loan-rates/<",
        "/projects/salary-calculator/table/<",
        "/projects/salary-calculator/4000/<",
        "/projects/salary-calculator/30000/<",
        "/projects/unemployment-benefit-calculator/<",
        "/projects/acquisition-tax-calculator/<",
        "/projects/brokerage-fee-calculator/<",
        "/projects/saju-personality-test/<",
        "/projects/saju-personality-test/gye-su/<",
        "/tools/originals/<",
        "/projects/public-holidays/<",
        "/projects/year-end-tax-calculator/<",
        "/projects/car-tax-calculator/<",
        "/projects/us-interest-rates/<",
        "/projects/apt-subscription/<",
        "/projects/apt-subscription/2026000101/<",
        "/projects/apt-subscription/2026000050/<",
        "/projects/apt-trade/<",
        "/projects/my-apt/<",
        "/projects/apt-trade/11680/<",
        "/projects/apt-trade/11680/2/<",
    ] {
        assert!(body.contains(&format!("https://unluckystrike.com{loc}")), "sitemap {loc}");
    }
    assert_eq!(body.matches("https://unluckystrike.com/projects/<").count(), 1, "project index listed once");
    assert!(!body.contains("/projects/api/"));
    assert!(!body.contains("jinx-lab") && !body.contains("birth-economy"), "removed pages in sitemap");
    assert!(!body.contains("/projects/exchange-rate/usd/1/<"), "noindex amount page in sitemap");
    assert!(!body.contains("/projects/etf/EMPTY/"), "ETF without payments in sitemap");
    assert!(!body.contains("/projects/exchange-rate/eur/"), "currency without data in sitemap");
    assert!(!body.contains("/projects/apt-trade/11110/"), "district without trades in sitemap");
    assert!(body.contains("/projects/apt-trade/12150/<") && !body.contains("/projects/apt-trade/46150/"), "current code in sitemap");
    assert!(!body.contains("/blog/2<"), "draft in sitemap");
    assert!(!body.contains("/projects/apt-trade/11680/1/"), "thin complex in sitemap");
    let (_, body, _) = get(&app, "/robots.txt").await;
    assert!(body.contains("Disallow: /admin/") && body.contains("Sitemap: https://unluckystrike.com/sitemap.xml"));
    let (status, _, _) = get(&app, "/ads.txt").await;
    assert_eq!(status, StatusCode::OK);

    // Django APPEND_SLASH redirects and 404s.
    let (status, _, location) = get(&app, "/projects/lottery").await;
    assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/projects/lotto-number-generator/")));
    let (status, _, location) = get(&app, "/projects/open-webcam-test").await;
    assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/projects/webcam-test/")));
    // Tool pages without the slash (matched by `<project>` first).
    let (status, _, location) = get(&app, "/projects/car-tax-calculator?y=1").await;
    assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/projects/car-tax-calculator/?y=1")));
    let (status, _, location) = get(&app, "/projects/finance").await;
    assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/projects/finance/")));
    let (status, _, location) = get(&app, "/tools?x=1").await;
    assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/tools/?x=1")));
    assert_eq!(get(&app, "/about/").await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&app, "/tools/nope/").await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&app, "/blog/999").await.0, StatusCode::NOT_FOUND);
    assert_eq!(get(&app, "/blog/?page=9").await.0, StatusCode::NOT_FOUND);
    let (status, body, _) = get(&app, "/projects/nope").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("<html lang=\"ko\">"), "404 page renders");

    // The public server status page moved to /admin/system/.
    for path in ["/projects/system-monitoring/", "/projects/system-monitoring"] {
        let (status, _, location) = get(&app, path).await;
        assert_eq!((status, location.as_deref()), (StatusCode::MOVED_PERMANENTLY, Some("/projects/raspberry-pi-lab")), "{path}");
    }
    assert_eq!(get(&app, "/projects/api/system-monitoring/").await.0, StatusCode::NOT_FOUND);

    // API JSON.
    assert_eq!(get(&app, "/gallery/api/photos/").await.1, "[]");

    // Admin needs a login; POST without CSRF is refused.
    let (status, _, location) = get(&app, "/admin/").await;
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(location.as_deref(), Some("/admin/login/?next=/admin/"));
    // Analytics dashboard: login required; renders stored GA4 / Search Console data.
    let (status, _, location) = get(&app, "/admin/analytics/").await;
    assert_eq!((status, location.as_deref()), (StatusCode::FOUND, Some("/admin/login/?next=/admin/analytics/")));
    for path in ["/admin/system/", "/admin/system/live/", "/admin/system/jobs/", "/admin/system/jobs/sync_apt_trades/"] {
        let (status, _, location) = get(&app, path).await;
        assert_eq!((status, location.as_deref()), (StatusCode::FOUND, Some(format!("/admin/login/?next={path}").as_str())), "{path}");
    }
    // Server status: host samples and job outcomes as the scheduler writes them.
    let seed = {
        let mut config = Config::from_env();
        config.database_url = std::env::var("TEST_DATABASE_URL").unwrap();
        unluckystrike::connect(&config).await.unwrap()
    };
    for stmt in [
        "INSERT INTO server_metric (taken_at, cpu_percent, load1, load5, load15, mem_used, mem_total, swap_used, swap_total, disk_used, disk_total, temp_c)
         SELECT now() - make_interval(mins => n * 5), 20 + n % 30, 0.5, 0.6, 0.7, 1000000000, 4000000000, 0, 0, 10000000000, 30000000000, 48.5 + n % 10
         FROM generate_series(0, 300) n",
        "INSERT INTO process_metric (process, taken_at, rss, threads)
         SELECT 'scheduler', now() - make_interval(mins => n * 5), (90 + n % 5) * 1048576, 5 FROM generate_series(0, 300) n",
        "INSERT INTO scheduler_job_status (job, last_started_at, last_finished_at, last_success_at, ok, duration_ms, failures, message) VALUES
           ('sync_exchange_rates', now() - interval '1 hour', now() - interval '59 minutes', now() - interval '59 minutes', true, 1234, 0, '완료'),
           ('sync_disclosures', now() - interval '30 minutes', now() - interval '29 minutes', now() - interval '3 days', false, 800, 3, 'OpenDART request failed.')",
        "INSERT INTO scheduler_job_status (job, last_started_at, ok, failures, message) VALUES
           ('sync_apt_trades', now() - interval '25 minutes', NULL, 0, '')",
        "INSERT INTO scheduler_job_run (job, trigger, started_at, finished_at, ok, duration_ms, message) VALUES
           ('sync_apt_trades', 'schedule', now() - interval '25 minutes', NULL, NULL, NULL, ''),
           ('sync_apt_trades', 'schedule', now() - interval '1 day', now() - interval '23 hours', true, 3720000, '완료'),
           ('sync_apt_trades', 'manual', now() - interval '2 days', NULL, NULL, NULL, ''),
           ('sync_exchange_rates', 'schedule', now() - interval '1 hour', now() - interval '59 minutes', true, 1234, '완료'),
           ('sync_disclosures', 'retry', now() - interval '30 minutes', now() - interval '29 minutes', false, 800, 'OpenDART request failed.')",
        "INSERT INTO server_alert (key, title, detail, started_at, last_sent_at) VALUES ('temp', 'SoC 온도 높음', '15분 평균 81.2°C', now() - interval '1 hour', NULL)",
    ] {
        sqlx::query(stmt).execute(&seed).await.expect("seed server status");
    }
    let admin = unluckystrike::auth::User {
        id: 1,
        username: "jo".into(),
        is_staff: true,
        is_superuser: true,
        password: "pbkdf2_sha256$1000$salt1234$oFH9SHn1+HNLrYclRBe3YReZy/9STPF7fs8JtOh8qVI=".into(),
    };
    let cookie =
        format!("{}={}", unluckystrike::auth::SESSION_COOKIE, unluckystrike::auth::session_value(&Config::from_env().secret_key, &admin));
    // 40 days against the 40 before, of which 20 are stored.
    let today = unluckystrike::util::today_kst();
    let partial = format!("/admin/analytics/?from={}&to={}", today - chrono::Duration::days(40), today - chrono::Duration::days(1));
    for (path, expect) in [
        (partial.as_str(), vec!["12,000", "비교 주의:", "직접 지정"]),
        (
            "/admin/analytics/",
            vec!["방문·검색·광고 분석", "8,400", "대출 이자 계산기", "google / organic", "₩42,014", "PERMISSION_DENIED", "원리금균등 계산"],
        ),
        ("/admin/analytics/?days=7", vec!["2,100", "일별 페이지뷰"]),
        // Rising and falling pages: www and #section addresses count as one page.
        (
            "/admin/analytics/?days=7",
            vec![
                "오르고 내린 페이지",
                "aria-current=\"page\">노출",
                "/projects/up/</a> <span class=\"adm-badge b-ok\">새로 노출",
                "<td>700<small class=\"an-delta an-up\">+700</small></td>",
                "/projects/down/</a> <span class=\"adm-badge b-warn\">노출 끊김",
                "<td>0<small class=\"an-delta an-down\">-350</small></td>",
            ],
        ),
        ("/admin/analytics/?days=7&by=clicks", vec!["aria-current=\"page\">클릭", "<small class=\"an-delta an-up\">+7</small>"]),
        ("/admin/analytics/?days=90", vec!["비교할 기간(", "저장된 데이터가 없어"]),
        ("/admin/analytics/?days=28&vs=year", vec!["aria-current=\"page\">작년 같은 기간과 비교", "저장된 데이터가 없어"]),
        // All stored days are summed; a long range is listed by month.
        ("/admin/analytics/?period=all", vec!["18,000", "일별 페이지뷰", "계속 보관합니다", "<optgroup label=\"월\">"]),
        (
            "/admin/analytics/?from=2020-01-01&to=2099-01-01&by=clicks",
            vec!["18,000", "월별 페이지뷰", "월별 표", "from=2020-01-01&amp;to="],
        ),
        (
            "/admin/",
            vec![
                "/admin/analytics/",
                "/admin/system/",
                "확인할 일",
                "서버 알림: SoC 온도 높음",
                "수집 작업 공시 (OpenDART) 실패 3회 연속",
                "/admin/system/jobs/sync_disclosures/",
                "최근 수정한 글",
                "/admin/posts/1/change/",
                "임시저장 1개",
                "2,100",
                "admin.js",
            ],
        ),
        ("/admin/posts/", vec!["첫 글", "adm-badge b-off\">임시저장", "1–2 / 2", "aria-current=\"page\">블로그 글"]),
        ("/admin/posts/?saved=1", vec!["저장했습니다."]),
        ("/admin/posts/?q=nothing-matches", vec!["검색 결과가 없습니다"]),
        ("/admin/macro-observations/", vec!["거시지표 관측값"]),
        (
            "/admin/posts/1/change/",
            vec![
                "adm-form-wide",
                "tinymce.min.js",
                "admin-form.js",
                "type=\"checkbox\" name=\"categories\" value=\"1\" checked",
                "사이트에서 보기",
            ],
        ),
        ("/admin/currencies/add/", vec!["adm-sticky-bar", "admin-form.js"]),
        ("/admin/posts/2/delete/", vec!["이 글을 휴지통으로 옮길까요?", "초안", "복구할 수 있습니다"]),
        ("/admin/categories/1/delete/", vec!["이 항목을 삭제할까요?", "되돌릴 수 없습니다"]),
        ("/admin/password/", vec!["새 비밀번호 확인", "aria-current=\"page\">비밀번호 변경"]),
        (
            "/admin/system/",
            vec![
                "서버 상태",
                "확인이 필요한 항목",
                "스케줄 작업",
                "/admin/system/jobs/sync_disclosures/",
                "공시 (OpenDART)",
                "실행 중 · 25분째",
                "실패 3회 연속",
                "OpenDART request failed.",
                "SoC 온도",
                "평균",
                "Nginx",
                "큰 테이블",
                "server_metric",
                "admin-system.js",
                "Discord 알림",
                "SoC 온도 높음",
                "15분 평균 81.2°C",
                "80°C 이상 (풀림 75°C 미만)",
                "웹 서버 메모리",
                "스케줄러 메모리 <span class=\"adm-help\">평균 92.0 MB",
                "메모리 90.0 MB, 스레드 5",
            ],
        ),
        ("/admin/system/?hours=168", vec!["aria-current=\"page\">7일", "<polyline class=\"sm-line\" points=\""]),
        ("/admin/system/live/", vec!["\"time\": ", "\"cpu_total\": "]),
        (
            "/admin/system/jobs/",
            vec![
                "확인이 필요한 작업",
                "공시 (OpenDART)",
                "OpenDART request failed.",
                "docker compose run --rm scheduler sync-disclosures",
                "환율 (한국수출입은행, 관세청)",
                "매일 03·10·16시",
                "1.2초",
                "실행 중 · 25분째",
                "보통 1시간 2분",
                "jb-run jb-running",
                "jb-run jb-stopped",
                "아파트 실거래가 (국토교통부)",
                "IndexNow 제출",
                "기록 없음",
                "다음 24시간 일정",
                "aria-current=\"page\">스케줄 작업",
            ],
        ),
        ("/admin/system/jobs/?show=problem", vec!["aria-current=\"page\">문제 1", "공시 (OpenDART)"]),
        ("/admin/system/jobs/?show=running&group=%EB%B6%80%EB%8F%99%EC%82%B0", vec!["아파트 실거래가", "aria-current=\"page\">부동산 5"]),
        (
            "/admin/system/jobs/sync_apt_trades/",
            vec!["아파트 실거래가 (국토교통부)", "sync-apt-trades", "실행 기록", "중단됨", "수동", "1시간 2분", "매일 02시"],
        ),
        ("/admin/system/jobs/sync_disclosures/", vec!["실패 3회 연속", "다음 재시도", "재시도", "OpenDART request failed."]),
    ] {
        let response = app.clone().oneshot(Request::get(path).header(header::COOKIE, &cookie).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
        for text in expect {
            assert!(body.contains(text), "{path} should contain {text}");
        }
    }

    // A job that is neither registered nor recorded is a 404.
    let response = app
        .clone()
        .oneshot(Request::get("/admin/system/jobs/no_such_job/").header(header::COOKIE, &cookie).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // "지금 실행": the button queues one request per job for the scheduler.
    {
        let csrf = "abcdefghijklmnopqrstuvwxyz0123456789ABCD";
        let post = |path: &'static str, token: &'static str| {
            let app = app.clone();
            let cookies = format!("{cookie}; csrftoken={csrf}");
            async move {
                let response = app
                    .oneshot(
                        Request::post(path)
                            .header(header::COOKIE, cookies)
                            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                            .body(Body::from(format!("csrfmiddlewaretoken={token}")))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                let location = response.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_string());
                (response.status(), location)
            }
        };
        let page = |path: &'static str| {
            let app = app.clone();
            let cookie = cookie.clone();
            async move {
                let response = app.oneshot(Request::get(path).header(header::COOKIE, cookie).body(Body::empty()).unwrap()).await.unwrap();
                assert_eq!(response.status(), StatusCode::OK, "{path}");
                String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
            }
        };
        let body = page("/admin/system/jobs/sync_lotto/").await;
        assert!(body.contains("지금 실행") && body.contains("/admin/system/jobs/sync_lotto/run/"), "run button");
        assert!(!body.contains("http-equiv=\"refresh\""), "idle job page does not reload itself");
        assert!(page("/admin/system/jobs/sync_apt_trades/").await.contains("실행 중에는 요청할 수 없습니다."));
        assert_eq!(post("/admin/system/jobs/sync_lotto/run/", "wrong").await.0, StatusCode::FORBIDDEN);
        assert_eq!(post("/admin/system/jobs/no_such_job/run/", csrf).await.0, StatusCode::NOT_FOUND);
        for _ in 0..2 {
            let (status, location) = post("/admin/system/jobs/sync_lotto/run/", csrf).await;
            assert_eq!((status, location.as_deref()), (StatusCode::FOUND, Some("/admin/system/jobs/sync_lotto/?requested=1")));
        }
        let pending: (i64, String) =
            sqlx::query_as("SELECT count(*), max(requested_by) FROM scheduler_job_request WHERE job = 'sync_lotto' AND picked_at IS NULL")
                .fetch_one(&seed)
                .await
                .unwrap();
        assert_eq!(pending, (1, "jo".to_string()), "a second tap adds nothing");
        let body = page("/admin/system/jobs/sync_lotto/?requested=1").await;
        for text in [
            "실행을 요청했습니다.",
            "scheduler가 10초 안에 시작합니다.",
            "요청을 처리하는 중입니다.",
            " disabled>지금 실행",
            "http-equiv=\"refresh\"",
        ] {
            assert!(body.contains(text), "requested page should contain {text}");
        }
        sqlx::query("UPDATE scheduler_job_request SET picked_at = now(), outcome = 'busy' WHERE job = 'sync_lotto'")
            .execute(&seed)
            .await
            .unwrap();
        let body = page("/admin/system/jobs/sync_lotto/").await;
        assert!(body.contains("요청은 이미 실행 중이라 건너뛰었습니다.") && !body.contains(" disabled>지금 실행"));
    }

    // A scheduler restart closes the runs it cut off; a manual sync-* run
    // (its own process) is left alone and still blocks another sync-*.
    {
        use unluckystrike::jobs::{monitor, scheduler};
        assert!(monitor::running_since(&seed, "sync_apt_trades").await.unwrap().is_some());
        sqlx::raw_sql(
            "INSERT INTO scheduler_job_status (job, last_started_at, ok, failures, message) VALUES ('sync_lotto', now() - interval '3 minutes', NULL, 0, '');
             INSERT INTO scheduler_job_run (job, trigger, started_at) VALUES ('sync_lotto', 'manual', now() - interval '3 minutes')",
        )
        .execute(&seed)
        .await
        .unwrap();
        assert_eq!(scheduler::close_interrupted(&seed, scheduler::INTERRUPTED).await.unwrap(), 1);
        assert!(monitor::running_since(&seed, "sync_apt_trades").await.unwrap().is_none());
        assert!(monitor::running_since(&seed, "sync_lotto").await.unwrap().is_some(), "manual run untouched");
        let response = app
            .clone()
            .oneshot(Request::get("/admin/system/jobs/sync_apt_trades/").header(header::COOKIE, &cookie).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
        for text in ["scheduler가 다시 시작되어 실행이 끊겼습니다.", scheduler::INTERRUPTED, "\">지금 실행"] {
            assert!(body.contains(text), "interrupted job page should contain {text}");
        }
        let open: (i64,) = sqlx::query_as("SELECT count(*) FROM scheduler_job_run WHERE finished_at IS NULL AND trigger <> 'manual'")
            .fetch_one(&seed)
            .await
            .unwrap();
        assert_eq!(open.0, 0, "only manual runs stay open");
        sqlx::raw_sql("DELETE FROM scheduler_job_status WHERE job = 'sync_lotto'; DELETE FROM scheduler_job_run WHERE job = 'sync_lotto'")
            .execute(&seed)
            .await
            .unwrap();
    }

    // Server alerts: state is kept even without a Discord webhook (nothing
    // is sent, so the alert stays "unsent" and is retried), and a resolved
    // alert is removed.
    {
        use unluckystrike::jobs::alerts::{Finding, apply};
        let mut config = Config::from_env();
        config.server_alert_webhook_url = String::new();
        let http = unluckystrike::jobs::http_client();
        let found = |t: &str| Some(Finding { title: t.into(), detail: "d".into() });
        apply(&seed, &http, &config, &[("disk".into(), found("디스크 공간 부족")), ("temp".into(), None)]).await.unwrap();
        let rows: Vec<(String, Option<chrono::DateTime<chrono::Utc>>)> =
            sqlx::query_as("SELECT key, last_sent_at FROM server_alert ORDER BY key").fetch_all(&seed).await.unwrap();
        assert_eq!(rows, [("disk".to_string(), None)]);
        apply(&seed, &http, &config, &[("disk".into(), None)]).await.unwrap();
        let left: (i64,) = sqlx::query_as("SELECT count(*) FROM server_alert").fetch_one(&seed).await.unwrap();
        assert_eq!(left.0, 0);
    }

    // Late data: the scheduler's check finds the series that stopped.
    {
        use unluckystrike::{freshness, jobs::alerts};
        let latest = freshness::latest(&seed).await.unwrap();
        let outcomes = alerts::data_outcomes(&latest, |_| true, unluckystrike::util::today_kst());
        let late: Vec<&str> = outcomes.iter().filter(|(_, f)| f.is_some()).map(|(k, _)| k.as_str()).collect();
        assert_eq!(late, ["data:funds"]);
        assert!(outcomes.iter().any(|(k, f)| k == "data:fx" && f.is_none()));
    }

    // The analytics job's storage, with parsed API responses (no network).
    let mut config = Config::from_env();
    config.database_url = std::env::var("TEST_DATABASE_URL").unwrap();
    let db = unluckystrike::connect(&config).await.unwrap();
    use unluckystrike::jobs::analytics::{GaData, parse_ga_report, store_ga, store_gsc};
    let report =
        |rows: serde_json::Value| parse_ga_report(&serde_json::json!({"rows": rows, "metadata": {"currencyCode": "KRW"}})).unwrap();
    let row = |dims: &[&str], metrics: &[&str]| {
        serde_json::json!({
            "dimensionValues": dims.iter().map(|d| serde_json::json!({"value": d})).collect::<Vec<_>>(),
            "metricValues": metrics.iter().map(|m| serde_json::json!({"value": m})).collect::<Vec<_>>(),
        })
    };
    let (d1, d2) = (chrono::NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(), chrono::NaiveDate::from_ymd_opt(2020, 1, 2).unwrap());
    for with_ads in [true, false] {
        let data = GaData {
            totals: report(serde_json::json!([
                row(&["20200101"], &["10", "4", "12", "8", "30", "456.7"]),
                row(&["20200102"], &["5", "1", "6", "3", "9", "60"])
            ])),
            pages: report(serde_json::json!([
                row(&["20200101", "/projects/a/", "A 계산기"], &["20", "8", "9", "300"]),
                row(&["20200101", "/projects/a/", "A"], &["1", "1", "1", "5"]),
                row(&["20200101", "/", "홈"], &["10", "6", "6", "100"]),
            ])),
            sources: report(serde_json::json!([row(&["20200101", "google", "organic"], &["7", "5", "6", "20"])])),
            daily_ads: Some(report(if with_ads {
                serde_json::json!([row(&["20200101"], &["123.4567", "50", "2"])])
            } else {
                serde_json::json!([])
            })),
            page_ads: with_ads.then(|| report(serde_json::json!([row(&["20200101", "/projects/a/"], &["100", "30", "1"])]))),
        };
        store_ga(&db, d1, d2, &data).await.unwrap();
    }
    let rows: Vec<(chrono::NaiveDate, i64, Option<rust_decimal::Decimal>, String)> =
        sqlx::query_as("SELECT date, views, ad_revenue, currency FROM analytics_ga_daily WHERE date <= $1 ORDER BY date")
            .bind(d2)
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(rows.len(), 2, "re-run replaces the range");
    assert_eq!((rows[0].1, rows[0].2, rows[0].3.as_str()), (30, None, "KRW"), "no ad rows -> NULL, not 0");
    let pages: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT page_path, title, views FROM analytics_ga_page WHERE date = $1 ORDER BY page_path")
            .bind(d1)
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(pages, vec![("/".into(), "홈".into(), 10), ("/projects/a/".into(), "A 계산기".into(), 21)]);
    let gsc = |date: &str, key: &str, c: i64, i: i64, p: f64| (vec![date.to_string(), key.to_string()], c, i, p);
    store_gsc(
        &db,
        d1,
        d2,
        vec![(vec!["2020-01-01".into()], 5, 100, 7.5)],
        vec![gsc("2020-01-01", "대출 계산기", 3, 40, 4.0), gsc("2020-01-02", "대출 계산기", 1, 10, 9.0)],
        vec![gsc("2020-01-01", "https://unluckystrike.com/projects/a/", 5, 100, 7.5)],
    )
    .await
    .unwrap();
    let (clicks, impressions): (i64, i64) =
        sqlx::query_as("SELECT sum(clicks)::int8, sum(impressions)::int8 FROM analytics_gsc_query WHERE date <= $1")
            .bind(d2)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!((clicks, impressions), (4, 50));

    gallery_upload_checks(&app, &db, &cookie).await;
    gallery_site_checks(&app, &db, &cookie).await;
    post_protection_checks(&app, &db, &cookie).await;
    comment_and_login_checks(&app, &db, &cookie).await;
    old_post_checks(&app, &db).await;
    year_end_post_checks(&app, &db).await;

    let response = app
        .clone()
        .oneshot(
            Request::post("/blog/1")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("author=a&body=b&verification=1&current_comment_validator=1"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

/// New comments and sign-ins leave notices that go to Discord in one message,
/// comments can be deleted several at a time, and every sign-in attempt is
/// kept.
async fn comment_and_login_checks(app: &axum::Router, db: &sqlx::PgPool, session_cookie: &str) {
    let csrf = "abcdefghijklmnopqrstuvwxyz0123456789ABCD";
    let visitor = format!("csrftoken={csrf}");
    let admin = format!("{session_cookie}; {visitor}");
    let send = async |path: &str, cookie: &str, fields: &[(&str, &str)]| {
        let mut fields = fields.to_vec();
        fields.push(("csrfmiddlewaretoken", csrf));
        let request = Request::post(path)
            .header(header::COOKIE, cookie)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header("x-forwarded-for", "10.9.9.9, 203.0.113.7")
            .header(header::USER_AGENT, "curl/8.9")
            .body(Body::from(serde_urlencoded::to_string(&fields).unwrap()))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let (status, location) = (response.status(), response.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_string()));
        let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
        (status, location.unwrap_or(body))
    };
    let page = async |path: &str| {
        let request = Request::get(path).header(header::COOKIE, &admin).body(Body::empty()).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
    };
    let notices = async || -> Vec<(String, String)> {
        sqlx::query_as("SELECT kind::text, text FROM admin_notice ORDER BY id").fetch_all(db).await.unwrap()
    };
    let count = async |sql: &'static str| sqlx::query_as::<_, (i64,)>(sql).fetch_one(db).await.unwrap().0;
    sqlx::raw_sql("DELETE FROM admin_notice; DELETE FROM admin_login_event").execute(db).await.unwrap();

    // A visitor's comment leaves a notice, the admin's own does not.
    for (cookie, body) in [(&visitor, "spam-x 1"), (&visitor, "spam-x 2"), (&admin, "spam-x 3"), (&visitor, "keep")] {
        let fields = [("author", "방문자*"), ("body", body), ("verification", "1"), ("current_comment_validator", "1")];
        assert_eq!(send("/blog/1", cookie, &fields).await, (StatusCode::FOUND, "/blog/1#comments-title".into()));
    }
    let waiting = notices().await;
    assert_eq!(waiting.len(), 3, "{waiting:?}");
    assert!(waiting[0].0 == "comment" && waiting[0].1.starts_with("방문자\\*: spam-x 1 (글: "), "{waiting:?}");

    // Bulk deletion: nothing ticked, a page naming the rows, then the delete.
    let listed = page("/admin/comments/?q=spam-x").await;
    assert!(listed.contains("data-bulk") && listed.matches("name=\"id\"").count() == 3);
    assert!(!page("/admin/categories/").await.contains("data-bulk"));
    let url = "/admin/comments/delete/";
    assert_eq!(send(url, &admin, &[("q", "spam-x")]).await.1, "/admin/comments/?unselected=1&q=spam-x");
    let ids: Vec<(String,)> =
        sqlx::query_as("SELECT id::text FROM blog_comment WHERE body LIKE 'spam-x%' ORDER BY id").fetch_all(db).await.unwrap();
    let mut fields: Vec<(&str, &str)> = ids.iter().map(|(id,)| ("id", id.as_str())).collect();
    fields.push(("q", "spam-x"));
    let (status, body) = send(url, &admin, &fields).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("선택한 3개를 삭제할까요?") && body.contains("spam-x 2") && !body.contains("keep"));
    let spam = "SELECT count(*) FROM blog_comment WHERE body LIKE 'spam-x%'";
    assert_eq!(count(spam).await, 3, "asking deletes nothing");
    fields.push(("confirm", "1"));
    assert!(send(url, &visitor, &fields).await.1.starts_with("/admin/login/"));
    let forged = Request::post(url)
        .header(header::COOKIE, &admin)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(serde_urlencoded::to_string(&fields).unwrap()))
        .unwrap();
    assert_eq!(app.clone().oneshot(forged).await.unwrap().status(), StatusCode::FORBIDDEN);
    assert_eq!(count(spam).await, 3);
    assert_eq!(send(url, &admin, &fields).await.1, "/admin/comments/?deleted=3&q=spam-x");
    assert_eq!((count(spam).await, count("SELECT count(*) FROM blog_comment WHERE body = 'keep'").await), (0, 1));
    assert!(page("/admin/comments/?deleted=3").await.contains("3개를 삭제했습니다."));
    assert_eq!(send("/admin/posts/delete/", &admin, &[("id", "1"), ("confirm", "1")]).await.0, StatusCode::NOT_FOUND);

    // Sign-ins: an unknown name is not kept (it may be a password), the
    // fifth failure raises one notice, a success another.
    sqlx::raw_sql("DELETE FROM admin_notice").execute(db).await.unwrap();
    let login = async |name: &str, password: &str| send("/admin/login/", &visitor, &[("username", name), ("password", password)]).await;
    assert_eq!(login("my-secret-typed-here", "x").await.0, StatusCode::OK);
    sqlx::raw_sql("INSERT INTO admin_login_event (outcome) SELECT 'failed' FROM generate_series(1, 3)").execute(db).await.unwrap();
    assert!(notices().await.is_empty(), "four failures are quiet");
    let (name,): (String,) = sqlx::query_as("SELECT username::text FROM auth_user WHERE id = 1").fetch_one(db).await.unwrap();
    for _ in 0..2 {
        assert_eq!(login(&name, "wrong").await.0, StatusCode::OK);
    }
    let waiting = notices().await;
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    assert!(waiting[0].1.contains("로그인 실패 5회") && waiting[0].1.contains("203.0.113.7, curl/8.9"), "{waiting:?}");
    let hash = unluckystrike::auth::make_password("right-password");
    let (old,): (String,) = sqlx::query_as("SELECT password::text FROM auth_user WHERE id = 1").fetch_one(db).await.unwrap();
    let set = async |hash: &str| sqlx::query("UPDATE auth_user SET password = $1 WHERE id = 1").bind(hash).execute(db).await.unwrap();
    set(&hash).await;
    for _ in 0..2 {
        assert_eq!(login(&name, "right-password").await, (StatusCode::FOUND, "/admin/".into()));
    }
    set(&old).await;
    let waiting = notices().await;
    assert!(waiting[1].1.contains("처음 보는 주소") && !waiting[2].1.contains("처음 보는 주소"), "{waiting:?}");
    let history = page("/admin/logins/").await;
    for text in ["(없는 아이디)", "203.0.113.7", "curl/8.9", "성공", "실패", "비밀번호 변경"] {
        assert!(history.contains(text), "history should show {text}");
    }
    assert!(!history.contains("my-secret-typed-here") && !history.contains("10.9.9.9") && !history.contains("name=\"id\""));
    assert!(page("/admin/").await.contains("최근 24시간 로그인 실패 6회"));
    assert!(get(app, "/admin/login/").await.1.contains("로그인은 30일 동안 유지됩니다."));
    assert!(get(app, "/admin/logins/").await.2.unwrap().starts_with("/admin/login/"), "sign-in needed");

    // The scheduler's side: kept while Discord refuses, one message, then gone.
    use unluckystrike::jobs::notices::send_pending;
    let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
    let store = sent.clone();
    let hook = axum::Router::new()
        .route(
            "/ok",
            axum::routing::post(move |axum::Json(body): axum::Json<serde_json::Value>| async move {
                store.lock().unwrap().push(body);
                StatusCode::NO_CONTENT
            }),
        )
        .route("/busy", axum::routing::post(|| async { StatusCode::TOO_MANY_REQUESTS }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, hook).await });
    let http = unluckystrike::jobs::http_client();
    let site = "https://unluckystrike.com";
    assert!(!send_pending(db, &http, "", site).await.unwrap(), "no webhook, nothing sent");
    assert!(send_pending(db, &http, &format!("{base}/busy"), site).await.unwrap_err().to_string().contains("429"));
    assert_eq!(notices().await.len(), 3, "kept until accepted");
    assert!(send_pending(db, &http, &format!("{base}/ok"), site).await.unwrap());
    assert!(!send_pending(db, &http, &format!("{base}/ok"), site).await.unwrap());
    let sent = sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert!(sent[0]["content"].as_str().unwrap().contains("관리자 로그인 3건"), "{sent:?}");
    assert_eq!(sent[0]["allowed_mentions"], serde_json::json!({"parse": []}));
}

/// Blog posts: drafts open only for admins, deleting goes through the trash,
/// and every change keeps the version before it.
async fn post_protection_checks(app: &axum::Router, db: &sqlx::PgPool, session_cookie: &str) {
    let csrf = "abcdefghijklmnopqrstuvwxyz0123456789ABCD";
    let cookies = format!("{session_cookie}; csrftoken={csrf}");
    let send = |path: String, form: Option<Vec<(&'static str, String)>>, cookie: String| {
        let app = app.clone();
        async move {
            let request = match form {
                None => Request::get(path.as_str()).header(header::COOKIE, cookie).body(Body::empty()).unwrap(),
                Some(mut fields) => {
                    fields.push(("csrfmiddlewaretoken", csrf.to_string()));
                    Request::post(path.as_str())
                        .header(header::COOKIE, cookie)
                        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                        .body(Body::from(serde_urlencoded::to_string(&fields).unwrap()))
                        .unwrap()
                }
            };
            let response = app.oneshot(request).await.unwrap();
            let status = response.status();
            let headers = response.headers().clone();
            let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
            (status, headers, body)
        }
    };
    let admin = |path: &str| send(path.to_string(), None, cookies.clone());
    let post = |path: String, fields: Vec<(&'static str, String)>| {
        let sent = send(path, Some(fields), cookies.clone());
        async move {
            let (status, headers, body) = sent.await;
            (status, headers.get(header::LOCATION).map(|v| v.to_str().unwrap().to_string()).unwrap_or(body))
        }
    };
    let fields = |title: &str, body: &str, status: &str| {
        vec![
            ("title", title.to_string()),
            ("slug", "history-post".to_string()),
            ("author_id", "1".to_string()),
            ("status", status.to_string()),
            ("categories", "1".to_string()),
            ("body", body.to_string()),
        ]
    };

    // Draft 2: 404 for visitors and signed-out comments, a preview for admins.
    assert_eq!(get(app, "/blog/2").await.0, StatusCode::NOT_FOUND, "draft is not public");
    let comment = vec![("author", "a".to_string()), ("body", "b".to_string())];
    assert_eq!(send("/blog/2".into(), Some(comment), format!("csrftoken={csrf}")).await.0, StatusCode::NOT_FOUND);
    let (status, headers, body) = admin("/blog/2").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
    assert!(body.contains("미리보기") && body.contains("임시저장") && body.contains("content=\"noindex, nofollow\""));
    for text in ["adsbygoogle", "googletagmanager", "rel=\"canonical\"", "BlogPosting", "comment-form"] {
        assert!(!body.contains(text), "preview should not contain {text}");
    }
    assert!(admin("/admin/posts/2/change/").await.2.contains(">미리보기<"));

    // A published post: edits are kept as versions, a save without edits is not.
    let (status, location) = post("/admin/posts/add/".into(), fields("이력 글", "<p>첫 줄</p>\n<p>둘째 줄</p>", "1")).await;
    assert_eq!((status, location.as_str()), (StatusCode::FOUND, "/admin/posts/?saved=1"));
    let (id,): (i64,) = sqlx::query_as("SELECT id::int8 FROM blog_post WHERE slug = 'history-post'").fetch_one(db).await.unwrap();
    let public = format!("/blog/{id}");
    let state = || async {
        let row: (i64, chrono::DateTime<chrono::Utc>, String, i32) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM blog_post_revision r WHERE r.post_id = p.id), last_modified, body, status::int4 FROM blog_post p WHERE id = $1",
        )
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap();
        row
    };
    let created = state().await;
    let change = format!("/admin/posts/{id}/change/");
    assert_eq!(post(change.clone(), fields("이력 글", "<p>첫 줄</p>\r\n<p>둘째 줄</p>", "1")).await.0, StatusCode::FOUND);
    assert_eq!(state().await, created, "saving without edits leaves lastmod and history alone");
    assert_eq!(post(change.clone(), fields("이력 글", "<p>첫 줄</p><p>고친 줄</p>", "1")).await.0, StatusCode::FOUND);
    let edited = state().await;
    assert_eq!((edited.0, edited.1 > created.1), (1, true));
    assert!(admin(&change).await.2.contains("수정 이력 1"));
    let (rev,): (i64,) = sqlx::query_as("SELECT id FROM blog_post_revision WHERE post_id = $1").bind(id).fetch_one(db).await.unwrap();
    let version = format!("/admin/posts/{id}/history/{rev}/");
    assert!(admin(&format!("/admin/posts/{id}/history/")).await.2.contains(&version));
    let (_, _, body) = admin(&version).await;
    for text in ["둘째 줄</p>", "고친 줄</p>", "pv-line pv-old", "pv-line pv-new", "<iframe class=\"pv-frame\" sandbox "] {
        assert!(body.contains(text), "version page should contain {text}");
    }
    assert_eq!(admin(&format!("/admin/posts/1/history/{rev}/")).await.0, StatusCode::NOT_FOUND, "version of another post");
    assert_eq!(admin(&format!("{version}revert/")).await.0, StatusCode::FOUND, "GET does not revert");
    assert_eq!(state().await, edited);

    // Going back keeps the current text as a version and stays published.
    let (status, location) = post(format!("{version}revert/"), vec![]).await;
    assert_eq!((status, location), (StatusCode::FOUND, format!("{change}?reverted=1")));
    let back = state().await;
    assert_eq!((back.0, back.2.contains("둘째 줄"), back.3), (2, true, 1));
    let (cats,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM blog_post_categories WHERE post_id = $1").bind(id).fetch_one(db).await.unwrap();
    assert_eq!(cats, 1, "categories come back too");

    // Trash: off the site, restorable with its comments, same lastmod.
    sqlx::query("INSERT INTO blog_comment (author, body, created_on, post_id) VALUES ('손님', '남긴 댓글', now(), $1)")
        .bind(id)
        .execute(db)
        .await
        .unwrap();
    let purge = format!("/admin/posts/{id}/purge/");
    assert_eq!(admin(&purge).await.0, StatusCode::NOT_FOUND, "only posts in the trash can be purged");
    let (status, location) = post(format!("/admin/posts/{id}/delete/"), vec![]).await;
    assert_eq!((status, location.as_str()), (StatusCode::FOUND, "/admin/posts/?deleted=1"));
    assert_eq!(get(app, &public).await.0, StatusCode::NOT_FOUND);
    for path in ["/blog/", "/sitemap-blog.xml", "/"] {
        assert!(
            !get(app, path).await.1.contains(&format!("{public}\"")) && !get(app, path).await.1.contains(&format!("{public}<")),
            "{path}"
        );
    }
    let (_, _, body) = admin("/admin/posts/?deleted=1").await;
    assert!(body.contains("휴지통으로 옮겼습니다") && body.contains("휴지통 1") && !body.contains("이력 글"));
    let (_, _, body) = admin("/admin/posts/trash/").await;
    assert!(body.contains("이력 글") && body.contains(&format!("/admin/posts/{id}/restore/")));
    assert_eq!(admin(&change).await.0, StatusCode::FOUND, "a post in the trash is not editable");
    assert_eq!(post(change.clone(), fields("몰래 수정", "", "1")).await.1, "/admin/posts/trash/");
    let (status, body) = post("/admin/posts/add/".into(), fields("이력 글", "", "1")).await;
    assert!(status == StatusCode::OK && body.contains("휴지통에 있는 글과도"), "title clash is explained");
    assert_eq!(post(format!("/admin/posts/{id}/restore/"), vec![]).await.1, "/admin/posts/?restored=1");
    assert_eq!(state().await, back, "restored as it was");
    let (status, body, _) = get(app, &public).await;
    assert!(status == StatusCode::OK && body.contains("남긴 댓글"));

    // Visitors cannot reach any of it.
    for path in ["/admin/posts/trash/".to_string(), version.clone(), purge.clone()] {
        assert_eq!(get(app, &path).await.0, StatusCode::FOUND, "{path}");
    }

    // Deleting for good, from the trash only.
    assert_eq!(post(purge.clone(), vec![]).await.0, StatusCode::NOT_FOUND);
    post(format!("/admin/posts/{id}/delete/"), vec![]).await;
    assert!(admin(&purge).await.2.contains("댓글 1개"));
    assert_eq!(post(purge, vec![]).await.1, "/admin/posts/trash/?purged=1");
    let (left,): (i64,) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM blog_post WHERE id = $1) + (SELECT count(*) FROM blog_post_revision WHERE post_id = $1)
              + (SELECT count(*) FROM blog_comment WHERE post_id = $1)",
    )
    .bind(id)
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!(left, 0);
}

/// Old posts: what the page adds around them, the 0021 content corrections,
/// and moving embedded photos to files.
async fn old_post_checks(app: &axum::Router, db: &sqlx::PgPool) {
    let signature = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(padded_png(500))
    };
    let embedded = format!("<p>사진</p><p><img src=\"data:image/png;base64,{signature}\" style=\"height:1px\"></p>");
    // Stored with CRLF, as the old editor saved it.
    let process = include_str!("fixtures/post-306-before.html").replace('\n', "\r\n");
    let posts: [(i32, &str, &str); 7] = [
        (3, "[백준 15469번] N과 M (1)", "<h2>Problem</h2><h2>Solution</h2><pre>import itertools</pre>"),
        (52, "[백준 9905번] 1, 2, 3 더하기", "<pre>고친 뒤에도 그대로</pre>"),
        (305, "double free or corruption (out)", "<p>관리자가 그 사이 고친 본문</p>"),
        (306, "[리눅스] pid로 프로세스 확인", &process),
        (900, "[여행기] 동유럽 여행 1일차", &embedded),
        (
            901,
            "[여행기] 동유럽 여행 2일차",
            "<h1>2일차</h1><p>둘째 날</p><p><img src=\"/media/a.jpg\"></p><p><img src=\"/media/b.jpg\"></p>",
        ),
        (902, "[여행기] 동유럽 여행 3일차", "<p>셋째 날</p>"),
    ];
    sqlx::query("INSERT INTO blog_category (name, created_on, last_modified) VALUES ('euro-vision:노랑풍선', now(), now())")
        .execute(db)
        .await
        .unwrap();
    for (id, title, body) in posts {
        sqlx::query(
            "INSERT INTO blog_post (id, title, slug, author_id, body, created_on, last_modified, status)
             VALUES ($1, $2, 'old-' || $1, 1, $3, timestamptz '2020-01-01' + make_interval(days => $1), '2020-01-01', 1)",
        )
        .bind(id)
        .bind(title)
        .bind(body)
        .execute(db)
        .await
        .unwrap();
        sqlx::query("INSERT INTO blog_post_categories (post_id, category_id) SELECT $1, id FROM blog_category WHERE name = $2")
            .bind(id)
            .bind(if id >= 900 { "euro-vision:노랑풍선" } else { "파이썬" })
            .execute(db)
            .await
            .unwrap();
    }

    // The corrections, run again now that there is something to correct.
    let correct = || async {
        let mut conn = db.acquire().await.unwrap();
        sqlx::raw_sql(include_str!("../migrations/0021_legacy_post_fixes.sql")).execute(&mut *conn).await.unwrap();
        conn.close().await.unwrap(); // drops the pg_temp functions
    };
    let post = |id: i32| async move {
        let row: (String, String, i64, bool) = sqlx::query_as(
            "SELECT title, body, (SELECT count(*) FROM blog_post_revision r WHERE r.post_id = p.id), last_modified > '2020-01-02'
             FROM blog_post p WHERE id = $1",
        )
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap();
        row
    };
    correct().await;
    assert_eq!(post(3).await.0, "[백준 15649번] N과 M (1)");
    let (title, body, versions, modified) = post(52).await;
    assert_eq!((title.as_str(), body.as_str()), ("[백준 9095번] 1, 2, 3 더하기", "<pre>고친 뒤에도 그대로</pre>"));
    assert_eq!((versions, modified), (1, true));
    assert_eq!(post(305).await.1, "<p>관리자가 그 사이 고친 본문</p>", "a post edited meanwhile is left alone");
    assert_eq!(post(305).await.2, 0);
    let fixed = post(306).await;
    assert!(fixed.1.contains("<h2>반환값 읽는 법</h2>") && !fixed.1.contains('`') && fixed.2 == 1, "{}", fixed.1);
    let (old,): (String,) = sqlx::query_as("SELECT body FROM blog_post_revision WHERE post_id = 306").fetch_one(db).await.unwrap();
    assert_eq!(old, process, "the old text is in the edit history");
    correct().await;
    assert_eq!(post(306).await, fixed, "running it again changes nothing");

    // Embedded photos: one file, same lastmod, old text kept, nothing left to do.
    let media = std::env::temp_dir().join("us-test-media");
    let moved = unluckystrike::post_html::store_inline_images(db, &media).await.unwrap();
    assert_eq!((moved.0, moved.1), (1, 1));
    let (_, body, versions, modified) = post(900).await;
    assert_eq!((versions, modified), (1, false));
    let src = body.split("src=\"/media/").nth(1).unwrap().split('"').next().unwrap();
    assert!(src.starts_with("uploads/inline/") && media.join(src).is_file(), "{body}");
    assert_eq!(unluckystrike::post_html::store_inline_images(db, &media).await.unwrap(), (0, 0, 0));

    // The page: one h1, alt text, lazy photos, a readable category and the posts around it.
    let (status, body, _) = get(app, "/blog/901").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.matches("<h1").count(), 1);
    assert!(body.contains("<h2>2일차</h2>") && body.contains("alt=\"[여행기] 동유럽 여행 2일차 2\""), "{body}");
    assert!(body.contains("loading=\"lazy\""));
    assert!(body.contains("동유럽 여행</a>") && !body.contains(">euro-vision:노랑풍선<"));
    assert!(body.contains("이어서 볼 글") && body.contains("href=\"/blog/900\"") && body.contains("href=\"/blog/902\""));
    assert!(body.contains("property=\"og:image\" content=\"https://unluckystrike.com/media/a.jpg\""));
    let (_, body, _) = get(app, "/blog/3").await;
    assert!(body.contains("백준 15649번 &#x27;N과 M (1)&#x27; 문제의") || body.contains("백준 15649번 'N과 M (1)' 문제의"), "{body}");

    // The 2019 research notes are part of the page, not fetched by a script.
    for path in ["/projects/object-detection", "/projects/deep-learning-for-advanced-driver-assistance-system-applications"] {
        let (status, body, _) = get(app, path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(body.contains("class=\"rs-notes\"") && !body.contains("zero-md") && !body.contains("jsdelivr"), "{path}");
        assert_eq!(body.matches("<h1").count(), 1, "{path}");
    }
}

/// A small valid PNG padded to `size` bytes: phone-photo sized without
/// encoding a real photo. The server only reads the header.
fn padded_png(size: usize) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(4, 3).write_to(&mut out, image::ImageFormat::Png).unwrap();
    let mut bytes = out.into_inner();
    bytes.resize(size.max(bytes.len()), 0);
    bytes
}

fn multipart_body(fields: &[(&str, &str)], files: &[(&str, &[u8])]) -> (String, Vec<u8>) {
    let boundary = "----usTestBoundary7MA4YWxkTrZu0gW";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes());
    }
    for (filename, data) in files {
        body.extend(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"images\"; filename=\"{filename}\"\r\nContent-Type: image/jpeg\r\n\r\n")
                .as_bytes(),
        );
        body.extend(*data);
        body.extend(b"\r\n");
    }
    body.extend(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

/// The gallery around uploaded posts: the home page photos (posts without an
/// album used to leave it saying there were no photos), album links with a
/// Korean slug, structured data, the sitemap, comment limits, and photo
/// files removed with their post in admin.
async fn gallery_site_checks(app: &axum::Router, db: &sqlx::PgPool, session_cookie: &str) {
    let csrf = "abcdefghijklmnopqrstuvwxyz0123456789ABCD";
    let cookies = format!("{session_cookie}; csrftoken={csrf}");
    let post_form = |path: String, body: String| {
        let request = Request::post(path.as_str())
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header(header::COOKIE, cookies.clone())
            .body(Body::from(body))
            .unwrap();
        let app = app.clone();
        async move { app.oneshot(request).await.unwrap().status() }
    };
    let (newest,): (i64,) = sqlx::query_as(
        "SELECT p.id::int8 FROM gallery_post p WHERE p.is_public AND EXISTS (SELECT 1 FROM gallery_photo ph WHERE ph.post_id = p.id)
         ORDER BY p.created_at DESC, p.id DESC LIMIT 1",
    )
    .fetch_one(db)
    .await
    .unwrap();
    let post_url = format!("/gallery/post/{newest}/");

    // Home: newest photo posts as tiles, not the album list.
    let (status, home, _) = get(app, "/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(home.contains("class=\"hm-photos\"") && home.contains(&format!("href=\"{post_url}\"")), "home photos");
    assert!(!home.contains("아직 사진이 없습니다"), "home should not say there are no photos");
    // A private post stays off the home page and the sitemap.
    let (hidden,): (i64,) = sqlx::query_as(
        "INSERT INTO gallery_post (caption, is_public, created_at, updated_at) VALUES ('비공개 글', false, now(), now()) RETURNING id::int8",
    )
    .fetch_one(db)
    .await
    .unwrap();
    sqlx::query(r#"INSERT INTO gallery_photo (post_id, image, "order", created_at) VALUES ($1, 'gallery/hidden.png', 0, now())"#)
        .bind(hidden)
        .execute(db)
        .await
        .unwrap();
    let (_, home, _) = get(app, "/").await;
    assert!(!home.contains(&format!("/gallery/post/{hidden}/")), "private post on home");

    // An album with a Korean slug (admin keeps Korean letters in slugs).
    let (album,): (i64,) = sqlx::query_as(
        "INSERT INTO gallery_gallery (title, slug, description, created_at) VALUES ('여행', '여행-사진', '', now()) RETURNING id::int8",
    )
    .fetch_one(db)
    .await
    .unwrap();
    sqlx::query("UPDATE gallery_post SET gallery_id = $1 WHERE id = $2").bind(album).bind(newest).execute(db).await.unwrap();
    let album_url = "/gallery/album/%EC%97%AC%ED%96%89-%EC%82%AC%EC%A7%84/";
    let (_, index, _) = get(app, "/gallery/").await;
    assert!(index.contains("class=\"gp-albums\"") && index.contains(album_url), "album links on the gallery page");
    let (status, page, _) = get(app, album_url).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains(&format!("href=\"{post_url}\"")), "album lists its post");

    // Post page: breadcrumb through the album, structured data.
    let (_, page, _) = get(app, &post_url).await;
    for text in [
        "class=\"breadcrumb\"",
        album_url,
        "\"@type\": \"ImageGallery\"",
        "\"@type\": \"BreadcrumbList\"",
        "contentUrl",
        "og:type\" content=\"article",
    ] {
        assert!(page.contains(text), "post page should contain {text}");
    }

    // Sitemap: public photo posts and their album, not the private post.
    let (_, index_xml, _) = get(app, "/sitemap.xml").await;
    assert!(index_xml.contains("/sitemap-gallery.xml"), "{index_xml}");
    let (status, xml, _) = get(app, "/sitemap-gallery.xml").await;
    assert_eq!(status, StatusCode::OK);
    assert!(xml.contains(&format!("{post_url}</loc>")) && xml.contains(&format!("{album_url}</loc>")), "{xml}");
    assert!(!xml.contains(&format!("/gallery/post/{hidden}/")), "private post in sitemap");

    // Comments: a normal one is kept, an over-long one refused.
    let comments = || async {
        sqlx::query_as::<_, (i64,)>("SELECT count(*) FROM gallery_comment WHERE post_id = $1").bind(newest).fetch_one(db).await.unwrap().0
    };
    assert_eq!(
        post_form(post_url.clone(), format!("csrfmiddlewaretoken={csrf}&text=%EC%A2%8B%EC%95%84%EC%9A%94")).await,
        StatusCode::FOUND
    );
    assert_eq!(comments().await, 1);
    let long = "a".repeat(1001);
    assert_eq!(post_form(post_url.clone(), format!("csrfmiddlewaretoken={csrf}&text={long}")).await, StatusCode::BAD_REQUEST);
    assert_eq!(comments().await, 1);

    // Deleting the post in admin also deletes its photo files and copies.
    let media = std::env::temp_dir().join("us-test-media");
    let (image,): (String,) =
        sqlx::query_as("SELECT image FROM gallery_photo WHERE post_id = $1 LIMIT 1").bind(newest).fetch_one(db).await.unwrap();
    let copy = media.join(unluckystrike::thumbs::variant_path(&image, unluckystrike::thumbs::SMALL));
    std::fs::write(&copy, b"copy").unwrap();
    assert!(media.join(&image).exists());
    let status = post_form(format!("/admin/gallery-posts/{newest}/delete/"), format!("csrfmiddlewaretoken={csrf}")).await;
    assert_eq!(status, StatusCode::FOUND);
    assert!(!media.join(&image).exists() && !copy.exists(), "photo files removed with the post");
    let (_, home, _) = get(app, "/").await;
    assert!(!home.contains(&format!("href=\"{post_url}\"")), "deleted post gone from home");
}

/// /gallery/upload/ the way phones use it: photos well over axum's 2 MB
/// default (the cause of the failed uploads), JSON answers for the page's
/// script, clear errors for HEIC and oversized files, nothing stored on error.
async fn gallery_upload_checks(app: &axum::Router, db: &sqlx::PgPool, session_cookie: &str) {
    let csrf = "abcdefghijklmnopqrstuvwxyz0123456789ABCD";
    let cookies = format!("{session_cookie}; csrftoken={csrf}");
    let post = |content_type: String, body: Vec<u8>, ajax: bool, with_login: bool| {
        let mut request = Request::post("/gallery/upload/").header(header::CONTENT_TYPE, content_type);
        request = request.header(header::COOKIE, if with_login { cookies.clone() } else { format!("csrftoken={csrf}") });
        if ajax {
            request = request.header("x-requested-with", "XMLHttpRequest");
        }
        let app = app.clone();
        async move {
            let response = app.oneshot(request.body(Body::from(body)).unwrap()).await.unwrap();
            let status = response.status();
            let location = response.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_string());
            let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
            (status, body, location)
        }
    };
    let posts = || async { sqlx::query_as::<_, (i64,)>("SELECT count(*) FROM gallery_post").fetch_one(db).await.unwrap().0 };

    // The form page.
    let response =
        app.clone().oneshot(Request::get("/gallery/upload/").header(header::COOKIE, &cookies).body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let page = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    for text in [
        "<h1>사진 올리기</h1>",
        "photo-prep.js",
        "photo-upload.js",
        "noindex",
        "한 장 40MB",
        "id=\"id_shrink\"",
        "data-max-file=\"41943040\"",
    ] {
        assert!(page.contains(text), "upload page should contain {text}");
    }

    // A 6 MB camera photo through the page's script: saved, JSON answer.
    let photo = padded_png(6 * 1024 * 1024);
    let fields = [
        ("csrfmiddlewaretoken", csrf),
        ("caption", "바다"),
        ("taken_date", "2026-12-01"),
        ("tags_text", "여행, 바다"),
        ("is_public", "on"),
    ];
    let (ct, body) = multipart_body(&fields, &[("IMG_0001.JPG", &photo)]);
    let (status, body, _) = post(ct, body, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(json["ok"], true);
    let url = json["url"].as_str().unwrap().to_string();
    assert!(url.starts_with("/gallery/post/"), "{url}");
    let (image,): (String,) = sqlx::query_as("SELECT image FROM gallery_photo ORDER BY id DESC LIMIT 1").fetch_one(db).await.unwrap();
    let stored = std::env::temp_dir().join("us-test-media").join(&image);
    assert_eq!(std::fs::metadata(&stored).unwrap().len(), photo.len() as u64, "{image}");
    assert!(image.starts_with("gallery/") && image.ends_with(".jpg"), "{image}");
    let (status, html, _) = get(app, &url).await;
    assert_eq!(status, StatusCode::OK);
    for text in ["게시물 #", "gp-track", "바다", "#여행", "gallery.js", "summary_large_image", "갤러리 목록"] {
        assert!(html.contains(text), "post page should contain {text}");
    }
    // The viewer's JSON for the same post.
    let response =
        app.clone().oneshot(Request::get(&url).header("x-requested-with", "XMLHttpRequest").body(Body::empty()).unwrap()).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(json["url"], url.as_str());
    assert_eq!(json["photos"].as_array().unwrap().len(), 1);
    assert!(json["photos"][0]["original"].as_str().unwrap().starts_with("/media/gallery/"));
    assert_eq!(json["comments"], serde_json::json!([]));
    assert_eq!(json["tags"], serde_json::json!(["바다", "여행"]));
    // The grid links to it, with the viewer.
    let (_, grid, _) = get(app, "/gallery/").await;
    assert!(grid.contains(&format!("class=\"gp-tile\" href=\"{url}\"")) && grid.contains("id=\"gp-viewer\""), "grid");

    // A camera JPEG with GPS: stored at original quality without the location.
    let mut jpeg = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(64, 48, image::Rgb([200, 100, 50])).write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
    let jpeg = jpeg.into_inner();
    let mut tiff = b"II*\0\x08\0\0\0\x02\0".to_vec();
    tiff.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]); // Orientation 6
    tiff.extend([0x25, 0x88, 4, 0, 1, 0, 0, 0, 38, 0, 0, 0]); // GPS IFD at 38
    tiff.extend([0, 0, 0, 0]);
    tiff.extend([1, 0, 0x02, 0, 5, 0, 3, 0, 0, 0, 56, 0, 0, 0, 0, 0, 0, 0]); // GPSLatitude
    tiff.extend([37, 0, 0, 0, 1, 0, 0, 0, 33, 0, 0, 0, 1, 0, 0, 0, 12, 0, 0, 0, 1, 0, 0, 0]);
    let mut with_gps = jpeg[..2].to_vec();
    with_gps.extend([0xff, 0xe1]);
    with_gps.extend(((tiff.len() + 8) as u16).to_be_bytes());
    with_gps.extend(b"Exif\0\0");
    with_gps.extend(&tiff);
    with_gps.extend(&jpeg[2..]);
    assert!(unluckystrike::photometa::has_location(&with_gps));
    let (ct, body) = multipart_body(&fields, &[("IMG_0005.JPG", &with_gps)]);
    let (status, body, _) = post(ct, body, true, true).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (image,): (String,) = sqlx::query_as("SELECT image FROM gallery_photo ORDER BY id DESC LIMIT 1").fetch_one(db).await.unwrap();
    let stored = std::fs::read(std::env::temp_dir().join("us-test-media").join(&image)).unwrap();
    assert_eq!(stored.len(), with_gps.len(), "same size: only the GPS block is zeroed");
    assert!(!unluckystrike::photometa::has_location(&stored), "GPS removed");
    assert_eq!(&stored[stored.len() - 200..], &with_gps[with_gps.len() - 200..], "picture data untouched");
    assert_eq!(image::load_from_memory(&stored).unwrap().width(), 64);

    // Plain form post (no script): several photos, redirect to the post.
    let (ct, body) = multipart_body(&fields, &[("a.png", &padded_png(3 * 1024 * 1024)), ("b.png", &padded_png(100))]);
    let (status, _, location) = post(ct, body, false, true).await;
    assert_eq!(status, StatusCode::FOUND);
    let location = location.unwrap();
    let pk: i64 = location.trim_start_matches("/gallery/post/").trim_end_matches('/').parse().unwrap();
    let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM gallery_photo WHERE post_id = $1").bind(pk).fetch_one(db).await.unwrap();
    assert_eq!(n, 2);

    // HEIC (Galaxy/iPhone "high efficiency"), and a non-image next to a good
    // photo: clear message, nothing saved.
    let before = posts().await;
    let mut heic = vec![0, 0, 0, 24];
    heic.extend(b"ftypheic\0\0\0\0mif1heic");
    heic.resize(4096, 0);
    let (ct, body) = multipart_body(&fields, &[("ok.png", &padded_png(100)), ("IMG_0002.HEIC", &heic), ("memo.txt", b"hello")]);
    let (status, body, _) = post(ct, body, true, true).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let json: serde_json::Value = serde_json::from_str(&body).unwrap();
    let errors = json["errors"].to_string();
    assert!(errors.contains("IMG_0002.HEIC: HEIC/AVIF") && errors.contains("memo.txt: 이미지 파일이 아닙니다"), "{errors}");
    assert_eq!(posts().await, before);

    // Without the script, errors come back on the form with the values kept.
    let (ct, body) = multipart_body(&fields, &[("IMG_0002.HEIC", &heic)]);
    let (status, body, _) = post(ct, body, false, true).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("HEIC/AVIF 사진은 올릴 수 없습니다") && body.contains(">바다</textarea>"), "form re-rendered");

    // One file over the per-file limit.
    let (ct, body) = multipart_body(&fields, &[("huge.png", &padded_png(41 * 1024 * 1024))]);
    let (status, body, _) = post(ct, body, true, true).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("사진 한 장이 너무 큽니다"), "{body}");
    assert_eq!(posts().await, before);

    // No photo, or a signed-out phone: answers the script can show.
    let (ct, body) = multipart_body(&fields, &[]);
    let (status, body, _) = post(ct, body, true, true).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("사진을 한 장 이상 고르세요"), "{body}");
    let (ct, body) = multipart_body(&fields, &[("a.png", &padded_png(100))]);
    let (status, body, _) = post(ct, body, true, false).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(body.contains("로그인"), "{body}");
    // Wrong CSRF token is still refused.
    let (ct, body) = multipart_body(&[("csrfmiddlewaretoken", "wrong")], &[("a.png", &padded_png(100))]);
    assert_eq!(post(ct, body, true, true).await.0, StatusCode::FORBIDDEN);
    assert_eq!(posts().await, before);
}

/// The 연말정산 posts of migration 0022, and the links between posts and tools.
async fn year_end_post_checks(app: &axum::Router, db: &sqlx::PgPool) {
    let tool = "/projects/year-end-tax-calculator/";
    assert!(!get(app, tool).await.1.contains("side-guides"), "no box without posts");
    let add = || async { sqlx::raw_sql(include_str!("../migrations/0022_year_end_tax_posts.sql")).execute(db).await.unwrap() };
    let count = || async {
        let (n,): (i64,) = sqlx::query_as("SELECT count(*) FROM blog_post WHERE slug LIKE 'year-end-tax-%'").fetch_one(db).await.unwrap();
        n
    };
    add().await;
    assert_eq!(count().await, 0, "left alone without post 391");

    sqlx::query("INSERT INTO blog_category (name, created_on, last_modified) SELECT 'Finance', now(), now() WHERE NOT EXISTS (SELECT 1 FROM blog_category WHERE lower(name) = 'finance')")
        .execute(db)
        .await
        .unwrap();
    for (id, title) in [(390, "만 나이 통일 이후에도 '연 나이'를 쓰는 곳"), (391, "2027년 국민연금 인상")] {
        sqlx::query(
            "INSERT INTO blog_post (id, title, slug, author_id, body, created_on, last_modified, status)
             VALUES ($1, $2, 'dec-' || $1, 1, '<p>원래 본문</p>', '2026-12-06', '2026-12-06', 1)",
        )
        .bind(id)
        .bind(title)
        .execute(db)
        .await
        .unwrap();
    }
    add().await;
    add().await;
    assert_eq!(count().await, 2, "added once");

    let posts: Vec<(i64, String, i64)> = sqlx::query_as(
        "SELECT p.id::int8, p.body, (SELECT count(*) FROM blog_post_categories c WHERE c.post_id = p.id)
         FROM blog_post p WHERE slug LIKE 'year-end-tax-%' ORDER BY slug DESC",
    )
    .fetch_all(db)
    .await
    .unwrap();
    let (documents, dependents) = (posts[0].0, posts[1].0);
    let (_, sitemap, _) = get(app, "/sitemap-blog.xml").await;
    for ((id, body, categories), other) in posts.iter().zip([dependents, documents]) {
        assert_eq!(*categories, 1);
        assert!(!body.contains("{{") && body.contains(&format!("/blog/{other}\"")), "{id}");
        assert!(sitemap.contains(&format!("/blog/{id}<")), "{id} in the sitemap");
        let (status, page, _) = get(app, &format!("/blog/{id}")).await;
        assert_eq!(status, StatusCode::OK);
        assert!(page.split("함께 쓰는 도구").nth(1).unwrap().contains(tool), "{id} leads to the calculator");
    }
    for (id, link) in [(390, dependents), (391, documents)] {
        let (body, versions): (String, i64) =
            sqlx::query_as("SELECT body, (SELECT count(*) FROM blog_post_revision WHERE post_id = p.id) FROM blog_post p WHERE id = $1")
                .bind(id)
                .fetch_one(db)
                .await
                .unwrap();
        assert!(body.starts_with("<p>원래 본문</p>") && body.matches(&format!("/blog/{link}\"")).count() == 1, "{body}");
        assert_eq!(versions, 1);
    }

    let (_, page, _) = get(app, tool).await;
    assert!(page.contains("side-guides") && page.contains(&format!("href=\"/blog/{documents}\"")));
    sqlx::query("UPDATE blog_post SET status = 0 WHERE id = $1").bind(documents as i32).execute(db).await.unwrap();
    assert!(!get(app, tool).await.1.contains(&format!("href=\"/blog/{documents}\"")), "unpublished posts are not linked");
    sqlx::query("UPDATE blog_post SET status = 1 WHERE id = $1").bind(documents as i32).execute(db).await.unwrap();
}

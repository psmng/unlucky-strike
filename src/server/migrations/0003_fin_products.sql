-- Deposit, savings and loan products from the FSS "금융상품 한눈에" open API,
-- refreshed daily by sync_financial_products. `base` and `options` keep the
-- API's baseList row and optionList rows as they came.
CREATE TABLE IF NOT EXISTS projects_finproduct (
    id bigserial PRIMARY KEY,
    kind varchar(16) NOT NULL,
    group_code varchar(6) NOT NULL,
    company_code varchar(20) NOT NULL,
    product_code varchar(100) NOT NULL,
    company varchar(100) NOT NULL,
    name varchar(200) NOT NULL,
    disclosed_month varchar(6) NOT NULL DEFAULT '',
    base jsonb NOT NULL DEFAULT '{}'::jsonb,
    options jsonb NOT NULL DEFAULT '[]'::jsonb,
    fetched_at timestamptz NOT NULL,
    UNIQUE (kind, company_code, product_code)
);
CREATE INDEX IF NOT EXISTS projects_finproduct_company_idx ON projects_finproduct (company_code);

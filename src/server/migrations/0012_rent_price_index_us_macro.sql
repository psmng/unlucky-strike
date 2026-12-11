-- 아파트 전월세 실거래 (국토교통부, 공공데이터포털 이용허락 제한 없음),
-- 한국부동산원 주간 아파트 가격지수 (R-ONE, 출처 표시 조건 자유 이용)
-- and US economic release dates (FRED). New tables only, plus two nullable
-- columns on projects_region; nothing existing is changed.

-- 전월세 계약 (rolling 13 months). Money in 만원, area in ㎡ (전용).
-- monthly_rent = 0 is 전세.
CREATE TABLE IF NOT EXISTS projects_aptrent (
    id bigserial PRIMARY KEY,
    region_code varchar(5) NOT NULL,
    deal_date date NOT NULL,
    apt_name varchar(200) NOT NULL,
    dong varchar(60) NOT NULL DEFAULT '',
    jibun varchar(40) NOT NULL DEFAULT '',
    area numeric(8, 2) NOT NULL,
    floor smallint,
    deposit integer NOT NULL,
    monthly_rent integer NOT NULL DEFAULT 0,
    build_year smallint,
    renewal boolean NOT NULL DEFAULT false,   -- 계약구분 갱신
    rr_used boolean NOT NULL DEFAULT false,   -- 계약갱신요구권 사용
    pre_deposit integer,                      -- 종전 보증금 (갱신 계약)
    pre_monthly_rent integer,
    term varchar(20) NOT NULL DEFAULT ''      -- 계약기간 "26.01~28.01"
);
CREATE INDEX IF NOT EXISTS projects_aptrent_region_date_idx ON projects_aptrent (region_code, deal_date DESC);
CREATE INDEX IF NOT EXISTS projects_aptrent_date_idx ON projects_aptrent (deal_date);

-- What was fetched per 시군구 and month, with that month's statistics.
CREATE TABLE IF NOT EXISTS projects_aptrent_month (
    region_code varchar(5) NOT NULL,
    deal_month date NOT NULL,
    contracts integer NOT NULL DEFAULT 0,
    jeonse integer NOT NULL DEFAULT 0,
    median_jeonse integer,
    median_jeonse_pyeong integer,     -- 만원 per 3.3㎡ (전용)
    wolse integer NOT NULL DEFAULT 0,
    median_wolse_deposit integer,
    median_monthly_rent integer,
    renewals integer NOT NULL DEFAULT 0,
    rr_used integer NOT NULL DEFAULT 0,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (region_code, deal_month)
);

-- 전세가율: median over complexes of (전세 median / 매매 median) for the
-- same complex and 전용면적 in the last six months; set by sync_apt_rents.
ALTER TABLE projects_region ADD COLUMN IF NOT EXISTS jeonse_ratio numeric(5, 1);
ALTER TABLE projects_region ADD COLUMN IF NOT EXISTS jeonse_ratio_pairs integer;

-- 주간 아파트 가격동향 areas (전국, 시도, 권역, 시군구) as R-ONE lists them.
CREATE TABLE IF NOT EXISTS projects_priceindex_area (
    cls_id varchar(20) PRIMARY KEY,
    name varchar(60) NOT NULL,
    full_name varchar(200) NOT NULL DEFAULT '',
    region_code varchar(5),            -- matching 시군구 in projects_region
    depth smallint NOT NULL DEFAULT 0, -- parts in full_name minus one
    sort_order integer NOT NULL DEFAULT 0,
    updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS projects_priceindex_area_region_idx ON projects_priceindex_area (region_code);

-- Weekly index values. kind: sale (매매) | jeonse (전세); week: YYYYWW.
CREATE TABLE IF NOT EXISTS projects_priceindex (
    kind varchar(10) NOT NULL,
    cls_id varchar(20) NOT NULL,
    week varchar(6) NOT NULL,
    week_label varchar(40) NOT NULL DEFAULT '',
    value numeric(14, 6) NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (kind, cls_id, week)
);
CREATE INDEX IF NOT EXISTS projects_priceindex_week_idx ON projects_priceindex (kind, week);

-- Scheduled US releases (CPI, jobs report, PCE) from FRED release dates.
CREATE TABLE IF NOT EXISTS projects_econ_release (
    release varchar(16) NOT NULL,
    release_date date NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (release, release_date)
);

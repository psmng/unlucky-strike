-- 아파트 단지 pages (/projects/apt-trade/<시군구>/<id>/): one row per
-- complex seen in the 매매 or 전월세 실거래 tables, with the page data built
-- by the sync_apt_complexes job. Rows are never deleted, so a complex keeps
-- its id (and URL); a complex without recent deals has summary NULL.
-- New table only; nothing existing is changed.
CREATE TABLE IF NOT EXISTS projects_aptcomplex (
    id serial PRIMARY KEY,
    region_code varchar(5) NOT NULL,
    dong varchar(60) NOT NULL DEFAULT '',
    jibun varchar(40) NOT NULL DEFAULT '',
    apt_name varchar(200) NOT NULL,
    build_year smallint,
    trades_12m integer NOT NULL DEFAULT 0,      -- 매매, 해제 제외, 최근 12개월(이번 달 포함)
    trades_3m integer NOT NULL DEFAULT 0,
    rents_12m integer NOT NULL DEFAULT 0,       -- 전월세 계약
    median_pyeong integer,                      -- 만원 per 3.3㎡ (전용), 최근 12개월 매매
    jeonse_ratio numeric(5, 1),                 -- 거래 가장 많은 면적의 전세가율
    last_deal date,
    indexed boolean NOT NULL DEFAULT false,     -- in the sitemap and indexable
    summary jsonb,
    changed_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (region_code, dong, jibun, apt_name)
);
CREATE INDEX IF NOT EXISTS projects_aptcomplex_dong_idx ON projects_aptcomplex (region_code, dong);
CREATE INDEX IF NOT EXISTS projects_aptcomplex_indexed_idx ON projects_aptcomplex (trades_3m DESC) WHERE indexed;

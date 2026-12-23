-- 내 관심 아파트 (/projects/my-apt/): the brokered 매매 first seen in the last
-- seven days, each with the deal before it, and the previous record price
-- when it is a new record. Rebuilt per 시군구 every day by the
-- sync_apt_complexes job from projects_apttrade, so it holds nothing that
-- cannot be made again. New table only; nothing existing is changed.
CREATE TABLE IF NOT EXISTS projects_aptnews (
    id bigserial PRIMARY KEY,
    complex_id integer NOT NULL REFERENCES projects_aptcomplex (id) ON DELETE CASCADE,
    region_code varchar(5) NOT NULL,
    first_seen date NOT NULL,       -- day (KST) our collection first had the deal
    deal_date date NOT NULL,
    area numeric(8, 2) NOT NULL,
    floor smallint,
    price integer NOT NULL,         -- 만원
    prev_price integer,             -- the brokered deal before it, same 전용면적 (whole ㎡)
    prev_date date,
    top_price integer,              -- the record it broke; NULL when it is not a record
    top_date date,
    top_from date                   -- first month the record is taken over
);
CREATE INDEX IF NOT EXISTS projects_aptnews_seen_idx ON projects_aptnews (first_seen);
CREATE INDEX IF NOT EXISTS projects_aptnews_region_idx ON projects_aptnews (region_code);

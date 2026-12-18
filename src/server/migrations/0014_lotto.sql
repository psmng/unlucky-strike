-- 로또 6/45 당첨번호 (/projects/lotto-results/, /projects/lotto-statistics/,
-- latest draw on /projects/lotto-number-generator/): one row per round,
-- filled by the sync_lotto job from 동행복권. New table only; nothing
-- existing is changed. Revert: DROP TABLE projects_lottodraw.
CREATE TABLE IF NOT EXISTS projects_lottodraw (
    round integer PRIMARY KEY,
    draw_date date NOT NULL,
    numbers smallint[] NOT NULL,   -- 6 winning numbers, ascending
    bonus smallint NOT NULL,
    winners bigint[],              -- 1~5등 당첨 게임 수, NULL until announced
    prizes bigint[],               -- 1~5등 1게임당 당첨금 (원)
    total_sales bigint,            -- 총 판매금액 (원)
    fetched_at timestamptz NOT NULL DEFAULT now(),   -- last time the job read it
    changed_at timestamptz NOT NULL DEFAULT now(),   -- last time its values changed (sitemap lastmod)
    CHECK (cardinality(numbers) = 6)
);
CREATE INDEX IF NOT EXISTS projects_lottodraw_date_idx ON projects_lottodraw (draw_date);

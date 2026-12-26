-- ECOS tables made by 한국거래소 and 국가데이터처 need their approval for
-- commercial use. The pages that used these rows are gone or no longer show
-- them: 외국인 순매수 (stock index pages), KOSPI and consumer price history
-- (징크스 연구소, 경제 출생증명서).
-- Undo: fetch ECOS 802Y001 (0030000, 0113000, 0001000), 901Y014 (1070000) and
-- 901Y009 (0) again.
DELETE FROM projects_macroobservation
WHERE metric IN ('mk_kospi_foreign', 'mk_kosdaq_foreign', 'lh_kospi', 'lh_kospi_y', 'lh_kospi_d', 'lh_cpi');

-- The job behind those two pages is gone, so its status row would stay red.
DELETE FROM scheduler_job_status WHERE job = 'sync_history_data';

-- Exchange rates and index closes from ECOS are replaced by the jobs
-- themselves (jobs/fx.rs, stock_index.rs, macro_data.rs) once the new source
-- has answered, so the pages never go empty.

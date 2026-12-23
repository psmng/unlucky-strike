-- What the later filings of an offering say. OpenDART's structured API stops
-- at the last filing before the price is set, so sync_finance_calendar reads
-- these from the filings themselves.
-- withdrawn_on: day of the withdrawal (철회신고서), if any.
-- terms: price range and final price, read from filing terms_receipt.
-- result: competition and listing day, read from the 증권발행실적보고서 result_receipt.
ALTER TABLE projects_ipoevent ADD COLUMN IF NOT EXISTS withdrawn_on date;
ALTER TABLE projects_ipoevent ADD COLUMN IF NOT EXISTS terms_receipt varchar(14) NOT NULL DEFAULT '';
ALTER TABLE projects_ipoevent ADD COLUMN IF NOT EXISTS terms jsonb NOT NULL DEFAULT '{}'::jsonb;
ALTER TABLE projects_ipoevent ADD COLUMN IF NOT EXISTS result_receipt varchar(14) NOT NULL DEFAULT '';
ALTER TABLE projects_ipoevent ADD COLUMN IF NOT EXISTS result jsonb NOT NULL DEFAULT '{}'::jsonb;

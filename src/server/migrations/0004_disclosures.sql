-- Recent OpenDART disclosures, collected by sync_disclosures (hourly in
-- Korean business hours) so the finance dashboard no longer calls OpenDART
-- per request. Rows older than 30 days are pruned by the job.
CREATE TABLE IF NOT EXISTS projects_disclosure (
    receipt_no varchar(14) PRIMARY KEY,
    corp_code varchar(8) NOT NULL DEFAULT '',
    corp_cls varchar(1) NOT NULL DEFAULT '',
    company_name varchar(200) NOT NULL,
    report_name varchar(300) NOT NULL,
    receipt_date date NOT NULL,
    fetched_at timestamptz NOT NULL
);
CREATE INDEX IF NOT EXISTS projects_disclosure_date_idx ON projects_disclosure (receipt_date);

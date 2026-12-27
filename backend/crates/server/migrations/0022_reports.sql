-- How far the answers to reports are read (docu/reports.md).
ALTER TABLE installation ADD COLUMN answers_read bigint NOT NULL DEFAULT 0;

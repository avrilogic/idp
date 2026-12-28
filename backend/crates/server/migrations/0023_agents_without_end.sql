-- A key that its owner makes for an agent may go on until somebody ends it, like
-- one for a script. An app that connected itself still has an end (FR-501).
ALTER TABLE agents DROP CONSTRAINT agents_check3;
ALTER TABLE agents ADD CONSTRAINT agents_app_ends CHECK (until IS NOT NULL OR client IS NULL);

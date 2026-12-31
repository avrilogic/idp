-- Several changes in a row go out in one mail (docu/mail.md).

-- A mail that has a name grows as long as nobody has begun to send it: whoever
-- takes it, tries again or is done with it moves next_at. An older idp does so
-- as well, and finds the mail written out as every other one.
ALTER TABLE mails
    ADD COLUMN name bytea, -- hash of whom it tells and where
    ADD COLUMN grows_until timestamptz,
    ADD CONSTRAINT mails_grow CHECK ((name IS NULL) = (grows_until IS NULL));
CREATE INDEX mails_named ON mails (tenant_id, name) WHERE name IS NOT NULL;

-- So many minutes without another change; 0: a mail for each at once.
ALTER TABLE tenants ADD COLUMN gather_minutes integer NOT NULL DEFAULT 3
    CHECK (gather_minutes BETWEEN 0 AND 10);

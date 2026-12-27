-- What people see of each other and of programs (specs/010-looks).

-- The photo somebody chose. Beside the account and not in it: that one is read
-- with every call, the photo on one page.
CREATE TABLE photos (
    tenant_id  uuid NOT NULL,
    account_id uuid NOT NULL,
    data       bytea NOT NULL CHECK (length(data) BETWEEN 1 AND 200000),
    PRIMARY KEY (tenant_id, account_id),
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE
);
ALTER TABLE photos ENABLE ROW LEVEL SECURITY;
ALTER TABLE photos FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant ON photos USING (tenant_id = current_setting('idp.tenant')::uuid);

-- The name of a picture that the web app has; empty: its first letter.
ALTER TABLE clients ADD COLUMN icon text NOT NULL DEFAULT '';

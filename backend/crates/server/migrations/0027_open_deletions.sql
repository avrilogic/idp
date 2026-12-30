-- Where something may be left of people who are gone for good
-- (specs/018-open-deletions/plan.md).

-- Nothing but ids. A program that names one of them once more, because an old
-- backup was put back there, hears again that they are gone.
CREATE TABLE gone_accounts (
    tenant_id  uuid NOT NULL REFERENCES tenants,
    account_id uuid NOT NULL,
    at         timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, account_id)
);

-- The row of somebody who is gone stays until the program has cleared up; the
-- version before drops it as soon as the program was told.
ALTER TABLE client_accounts ADD COLUMN told_gone boolean NOT NULL DEFAULT false;
-- Whether the last comparison named all accounts: then whoever is missing there
-- is cleared up after.
ALTER TABLE streams ADD COLUMN names_all boolean NOT NULL DEFAULT false;

-- The log knows who is gone already.
DO $$
DECLARE t uuid;
BEGIN
    FOR t IN SELECT id FROM tenants LOOP
        PERFORM set_config('idp.tenant', t::text, true);
        INSERT INTO gone_accounts (tenant_id, account_id, at)
        SELECT tenant_id, substr(object, 9)::uuid, min(at) FROM audit
        WHERE tenant_id = t AND action = 'account.purge' AND object ~ '^account:[0-9a-f-]{36}$'
        GROUP BY tenant_id, object;
    END LOOP;
    PERFORM set_config('idp.tenant', '', true);
END $$;

ALTER TABLE gone_accounts ENABLE ROW LEVEL SECURITY;
ALTER TABLE gone_accounts FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant ON gone_accounts USING (tenant_id = current_setting('idp.tenant')::uuid);

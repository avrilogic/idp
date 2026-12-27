-- Programs that connect themselves (specs/012-pairing).

-- A key that works once, and what became of it. Kept for a day after its end,
-- because the page that made it asks.
CREATE TABLE pairings (
    tenant_id    uuid NOT NULL REFERENCES tenants,
    id           uuid NOT NULL,
    key          bytea NOT NULL, -- hash
    name         text NOT NULL,
    host         text NOT NULL, -- empty: anywhere
    renews       text, -- a program that gets a new key
    made_by      uuid, -- an account; none: the command line
    made_at      timestamptz NOT NULL,
    ends_at      timestamptz NOT NULL,
    used_at      timestamptz,
    client_id    text, -- the program that has connected
    withdrawn_at timestamptz,
    refused_at   timestamptz,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, key),
    CHECK ((used_at IS NULL) = (client_id IS NULL)),
    CHECK (num_nonnulls(used_at, withdrawn_at) <= 1),
    FOREIGN KEY (tenant_id, renews) REFERENCES clients ON DELETE CASCADE
);
ALTER TABLE pairings ENABLE ROW LEVEL SECURITY;
ALTER TABLE pairings FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant ON pairings USING (tenant_id = current_setting('idp.tenant')::uuid);

-- What a program said about itself then. Nobody has checked it.
ALTER TABLE clients ADD COLUMN software text NOT NULL DEFAULT '';
ALTER TABLE clients ADD COLUMN software_version text NOT NULL DEFAULT '';
ALTER TABLE clients ADD COLUMN software_accounts text[] NOT NULL DEFAULT '{}';
ALTER TABLE clients ADD COLUMN connected_at timestamptz;
-- Somebody signed in there since.
ALTER TABLE clients ADD COLUMN proved_at timestamptz;

-- A program is found by its key.
CREATE INDEX client_secrets_key ON client_secrets (tenant_id, key) WHERE key IS NOT NULL;

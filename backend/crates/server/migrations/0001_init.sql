-- Every table that holds something of a tenant has the tenant first in its
-- primary key and in its foreign keys, and row level security that is forced
-- for the owner of the table too. A test reads the catalogue and fails for a
-- table without (db.rs).
--
-- current_setting without a second argument fails if nothing is set. So a
-- query outside of Db::tenant fails instead of finding everything.

-- One row about the database as a whole. `proof` is sealed with the active
-- key: if it does not open, the sealing key belongs to another database.
CREATE TABLE installation (
    only_one boolean PRIMARY KEY DEFAULT true CHECK (only_one),
    proof    bytea NOT NULL
);

CREATE TABLE tenants (
    id         uuid PRIMARY KEY,
    name       text NOT NULL,
    created_at timestamptz NOT NULL
);

-- One table for both names of a tenant, so that no host can be two things.
CREATE TABLE tenant_hosts (
    host      text PRIMARY KEY CHECK (host = lower(host)),
    tenant_id uuid NOT NULL REFERENCES tenants,
    internal  boolean NOT NULL,
    UNIQUE (tenant_id, internal)
);

CREATE TABLE accounts (
    tenant_id         uuid NOT NULL REFERENCES tenants,
    id                uuid NOT NULL,
    version           bigint NOT NULL,
    state             text NOT NULL CHECK (state IN ('active', 'suspended')),
    name              text NOT NULL,
    password          bytea, -- sealed
    password_set_at   timestamptz,
    is_admin          boolean NOT NULL,
    created_at        timestamptz NOT NULL,
    -- Beside the version: strangers count it up, and that must not disturb
    -- somebody who edits the account.
    failures_in_a_row bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (tenant_id, id)
);

CREATE TABLE addresses (
    tenant_id    uuid NOT NULL,
    id           uuid NOT NULL,
    account_id   uuid NOT NULL,
    email        text NOT NULL,
    confirmed_at timestamptz,
    is_primary   boolean NOT NULL,
    PRIMARY KEY (tenant_id, id),
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE
);
CREATE UNIQUE INDEX addresses_confirmed ON addresses (tenant_id, email) WHERE confirmed_at IS NOT NULL;
CREATE UNIQUE INDEX addresses_primary ON addresses (tenant_id, account_id) WHERE is_primary;

-- Somebody is signing in. `browser` is the hash of a cookie.
CREATE TABLE attempts (
    tenant_id  uuid NOT NULL REFERENCES tenants,
    id         uuid NOT NULL,
    browser    bytea NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, id)
);

CREATE TABLE sessions (
    tenant_id  uuid NOT NULL,
    id         uuid NOT NULL,
    account_id uuid NOT NULL,
    token      bytea NOT NULL, -- hash
    created_at timestamptz NOT NULL,
    used_at    timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    browser    text NOT NULL,
    address    text NOT NULL,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, token),
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE
);
CREATE INDEX sessions_account ON sessions (tenant_id, account_id);

-- Browsers that were signed in to an account before; they count their wrong
-- passwords for themselves.
CREATE TABLE known_browsers (
    tenant_id         uuid NOT NULL,
    account_id        uuid NOT NULL,
    browser           bytea NOT NULL, -- hash
    first_seen        timestamptz NOT NULL,
    failures_in_a_row bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (tenant_id, account_id, browser),
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE
);

-- Wrong passwords of the last hour. `who` is a hash of account (or what was
-- typed) and place.
CREATE TABLE failures (
    tenant_id uuid NOT NULL REFERENCES tenants,
    id        uuid NOT NULL,
    who       bytea NOT NULL,
    network   text NOT NULL,
    at        timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, id)
);
CREATE INDEX failures_who ON failures (tenant_id, who, at);
CREATE INDEX failures_network ON failures (tenant_id, network, at);

-- What happened. Insert only. No foreign key to accounts: the entries outlive
-- them.
CREATE TABLE audit (
    tenant_id  uuid NOT NULL REFERENCES tenants,
    number     bigint GENERATED ALWAYS AS IDENTITY,
    at         timestamptz NOT NULL,
    actor_kind text NOT NULL CHECK (actor_kind IN ('person', 'command', 'stranger')),
    actor      uuid,
    address    text NOT NULL,
    action     text NOT NULL,
    object     text NOT NULL,
    before     text,
    after      text,
    PRIMARY KEY (tenant_id, number)
);

-- Once a minute: a hash over the new entries and the seal before.
CREATE TABLE audit_seals (
    tenant_id uuid NOT NULL REFERENCES tenants,
    up_to     bigint NOT NULL,
    at        timestamptz NOT NULL,
    hash      bytea NOT NULL,
    PRIMARY KEY (tenant_id, up_to)
);

CREATE FUNCTION refuse_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION '% is insert only', TG_TABLE_NAME;
END $$;

CREATE TRIGGER insert_only BEFORE UPDATE OR DELETE OR TRUNCATE ON audit
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_change();
CREATE TRIGGER insert_only BEFORE UPDATE OR DELETE OR TRUNCATE ON audit_seals
    FOR EACH STATEMENT EXECUTE FUNCTION refuse_change();

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['accounts', 'addresses', 'attempts', 'sessions', 'known_browsers',
                                'failures', 'audit', 'audit_seals'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY tenant ON %I USING (tenant_id = current_setting(''idp.tenant'')::uuid)', name);
    END LOOP;
END $$;

-- What programs hear of: that somebody is signed in, that it is over, and what
-- becomes of the accounts they know (specs/002-confirmed-sign-in/plan.md).

-- Events are signed with keys of their own, so that nobody takes one for an ID
-- token. The default is for the version before, which knows of no purpose and runs
-- on these tables if somebody goes back to it (FR-1309).
ALTER TABLE signing_keys ADD COLUMN purpose text NOT NULL DEFAULT 'tokens' CHECK (purpose IN ('tokens', 'events'));
DROP INDEX signing_keys_one;
CREATE UNIQUE INDEX signing_keys_one ON signing_keys (tenant_id, purpose, algorithm, state) WHERE state <> 'old';

-- A program calls for itself, not for somebody.
CREATE TABLE program_tokens (
    tenant_id  uuid NOT NULL,
    token      bytea NOT NULL, -- hash
    client_id  text NOT NULL,
    scopes     text[] NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, token),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);

-- Who has been at which program, and what it was told of them last. No foreign
-- key to accounts: that one is gone has to be told, too.
CREATE TABLE client_accounts (
    tenant_id  uuid NOT NULL,
    client_id  text NOT NULL,
    account_id uuid NOT NULL,
    scopes     text[] NOT NULL, -- of the last sign-in
    since      timestamptz NOT NULL,
    told_open  boolean NOT NULL DEFAULT true,
    told       text, -- a hash of name and addresses; NULL: nothing yet
    PRIMARY KEY (tenant_id, client_id, account_id),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);
CREATE INDEX client_accounts_account ON client_accounts (tenant_id, account_id);

-- One for each program that asks.
CREATE TABLE streams (
    tenant_id   uuid NOT NULL,
    client_id   text NOT NULL,
    id          uuid NOT NULL,
    last        bigint NOT NULL, -- number of the last event
    opened_at   timestamptz NOT NULL,
    asked_at    timestamptz NOT NULL,
    verified_at timestamptz,
    PRIMARY KEY (tenant_id, client_id),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);

-- What a program has not taken yet. It gets its number when the program asks:
-- so whoever writes one waits for nobody (P3).
CREATE TABLE events (
    tenant_id  uuid NOT NULL,
    client_id  text NOT NULL,
    id         bigint GENERATED ALWAYS AS IDENTITY,
    number     bigint,
    kind       text NOT NULL CHECK (kind IN ('established', 'ended', 'closed', 'opened', 'gone', 'changed', 'check')),
    at         timestamptz NOT NULL,
    account_id uuid,
    sid        uuid,
    detail     jsonb NOT NULL DEFAULT '{}',
    PRIMARY KEY (tenant_id, client_id, id),
    FOREIGN KEY (tenant_id, client_id) REFERENCES streams ON DELETE CASCADE
);
CREATE UNIQUE INDEX events_number ON events (tenant_id, client_id, number);
CREATE INDEX events_account ON events (tenant_id, account_id);

-- Whoever is signed in somewhere has been there.
DO $$
DECLARE t uuid;
BEGIN
    FOR t IN SELECT id FROM tenants LOOP
        PERFORM set_config('idp.tenant', t::text, true);
        INSERT INTO client_accounts (tenant_id, client_id, account_id, scopes, since)
        SELECT tenant_id, client_id, account_id, '{openid}', min(created_at) FROM service_sessions
        WHERE tenant_id = t AND live GROUP BY tenant_id, client_id, account_id;
    END LOOP;
    PERFORM set_config('idp.tenant', '', true);
END $$;

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['program_tokens', 'client_accounts', 'streams', 'events'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY tenant ON %I USING (tenant_id = current_setting(''idp.tenant'')::uuid)', name);
    END LOOP;
END $$;

-- The announcement: in the transaction that offers the session. The stream is held
-- meanwhile: one that is being closed is waited for and then left out, and nobody
-- fails to sign in because of it.
CREATE FUNCTION announce_session() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO events (tenant_id, client_id, kind, at, account_id, sid, detail)
    SELECT s.tenant_id, s.client_id, 'established', s.created_at, s.account_id, s.id,
           jsonb_strip_nulls(jsonb_build_object('txn', NEW.nonce, 'acr', s.acr, 'amr', to_jsonb(s.amr)))
    FROM service_sessions s JOIN streams r USING (tenant_id, client_id)
    WHERE s.tenant_id = NEW.tenant_id AND s.id = NEW.sid
    FOR KEY SHARE OF r;
    IF FOUND THEN
        PERFORM pg_notify('events', NEW.tenant_id::text);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER announce_session AFTER INSERT ON codes FOR EACH ROW EXECUTE FUNCTION announce_session();

-- The end of a session: as before, and into the stream. There it counts also if
-- nobody redeemed the code.
CREATE OR REPLACE FUNCTION tell_program() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO logouts (tenant_id, sid, account_id, client_id, address, algorithm)
    SELECT g.tenant_id, g.id, g.account_id, c.id, c.backchannel_logout, c.algorithm
    FROM gone g JOIN clients c ON c.tenant_id = g.tenant_id AND c.id = g.client_id
    WHERE g.live AND c.backchannel_logout IS NOT NULL;
    IF FOUND THEN
        -- Heard after the commit (db.rs), so that nobody waits for the minute.
        PERFORM pg_notify('logouts', current_setting('idp.tenant'));
    END IF;
    INSERT INTO events (tenant_id, client_id, kind, at, account_id, sid)
    SELECT g.tenant_id, g.client_id, 'ended', now(), g.account_id, g.id
    FROM gone g JOIN streams r USING (tenant_id, client_id)
    ORDER BY g.client_id
    FOR KEY SHARE OF r;
    IF FOUND THEN
        PERFORM pg_notify('events', current_setting('idp.tenant'));
    END IF;
    RETURN NULL;
END $$;

-- What becomes of accounts is found out when a program asks (P2). These say that
-- it is worth asking.
CREATE FUNCTION account_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('events', (CASE TG_OP WHEN 'DELETE' THEN OLD.tenant_id ELSE NEW.tenant_id END)::text);
    RETURN NULL;
END $$;
CREATE TRIGGER account_changed AFTER DELETE ON accounts FOR EACH ROW EXECUTE FUNCTION account_changed();
CREATE TRIGGER account_changed_by_update AFTER UPDATE ON accounts FOR EACH ROW
    WHEN ((OLD.state, OLD.name, OLD.username) IS DISTINCT FROM (NEW.state, NEW.name, NEW.username))
    EXECUTE FUNCTION account_changed();
CREATE TRIGGER account_changed AFTER INSERT OR UPDATE OF is_primary ON addresses
    FOR EACH ROW WHEN (NEW.is_primary) EXECUTE FUNCTION account_changed();

CREATE OR REPLACE FUNCTION rights_changed() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    -- A restore writes rows without having entered a tenant.
    tenant uuid := CASE TG_OP WHEN 'DELETE' THEN OLD.tenant_id ELSE NEW.tenant_id END;
    done   text := tenant || ' ' || pg_current_xact_id();
BEGIN
    IF current_setting('idp.rights_changed', true) IS DISTINCT FROM done THEN
        UPDATE tenants SET rights_state = rights_state + 1 WHERE id = tenant;
        -- Heard after the commit: programs wait for it.
        PERFORM pg_notify('rights', tenant::text);
        PERFORM pg_notify('events', tenant::text);
        PERFORM set_config('idp.rights_changed', done, true);
    END IF;
    RETURN NULL;
END $$;

-- What a program may know of the accounts it knows, as it is now. open: it may
-- go on there.
CREATE FUNCTION known_accounts(tenant uuid, client text)
RETURNS TABLE (account_id uuid, is_there boolean, open boolean, claims jsonb) LANGUAGE sql STABLE AS $$
    SELECT k.account_id, a.id IS NOT NULL,
           coalesce(a.state = 'active' AND may_use(k.tenant_id, k.client_id, k.account_id), false),
           jsonb_strip_nulls(jsonb_build_object(
               'name', CASE WHEN 'profile' = ANY(k.scopes) THEN a.name END,
               'preferred_username', CASE WHEN 'profile' = ANY(k.scopes) THEN a.username END,
               'email', CASE WHEN 'email' = ANY(k.scopes) THEN e.email END,
               'email_verified', CASE WHEN 'email' = ANY(k.scopes) AND e.email IS NOT NULL THEN true END))
    FROM client_accounts k
    LEFT JOIN accounts a ON a.tenant_id = k.tenant_id AND a.id = k.account_id
    LEFT JOIN addresses e ON e.tenant_id = k.tenant_id AND e.account_id = k.account_id AND e.is_primary
    WHERE k.tenant_id = $1 AND k.client_id = $2
$$;

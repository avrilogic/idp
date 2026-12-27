-- Programs that let people sign in with idp, and what they get for it.

-- A migration sees no tenant, so it cannot copy created_at row by row. Whoever
-- is signed in at this moment counts as fresh once.
ALTER TABLE sessions ADD COLUMN signed_in_at timestamptz NOT NULL DEFAULT now();
ALTER TABLE sessions ALTER COLUMN signed_in_at DROP DEFAULT;

ALTER TABLE audit DROP CONSTRAINT audit_actor_kind_check;
ALTER TABLE audit ADD CONSTRAINT audit_actor_kind_check
    CHECK (actor_kind IN ('person', 'command', 'stranger', 'clockwork'));

CREATE TABLE signing_keys (
    tenant_id  uuid NOT NULL REFERENCES tenants,
    id         uuid NOT NULL,
    algorithm  text NOT NULL CHECK (algorithm IN ('ES256', 'RS256')),
    state      text NOT NULL CHECK (state IN ('next', 'active', 'old')),
    changes_at timestamptz NOT NULL,
    public     text NOT NULL,
    private    bytea NOT NULL, -- sealed
    PRIMARY KEY (tenant_id, id)
);
-- One that signs, one that is announced.
CREATE UNIQUE INDEX signing_keys_one ON signing_keys (tenant_id, algorithm, state) WHERE state <> 'old';

CREATE TABLE clients (
    tenant_id     uuid NOT NULL REFERENCES tenants,
    id            text NOT NULL,
    version       bigint NOT NULL,
    name          text NOT NULL,
    redirects     text[] NOT NULL,
    after_logout  text[] NOT NULL,
    everybody     boolean NOT NULL,
    algorithm     text NOT NULL CHECK (algorithm IN ('ES256', 'RS256')),
    proof         text NOT NULL CHECK (proof IN ('nothing', 'secret', 'key')),
    pkce_optional boolean NOT NULL,
    created_at    timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, id)
);

-- How a program proves itself: the hash of a secret, or a public key.
CREATE TABLE client_secrets (
    tenant_id  uuid NOT NULL,
    id         uuid NOT NULL,
    client_id  text NOT NULL,
    hash       bytea,
    key        text,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, id),
    CHECK ((hash IS NULL) <> (key IS NULL)),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);

CREATE TABLE client_access (
    tenant_id  uuid NOT NULL,
    client_id  text NOT NULL,
    account_id uuid NOT NULL,
    PRIMARY KEY (tenant_id, client_id, account_id),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE
);

-- Requests that wait: pushed by a program, or while somebody signs in.
CREATE TABLE requests (
    tenant_id  uuid NOT NULL,
    reference  bytea NOT NULL, -- hash
    client_id  text NOT NULL,
    params     jsonb NOT NULL,
    pushed     boolean NOT NULL,
    expires_at timestamptz NOT NULL,
    opened_at  timestamptz,
    browser    bytea, -- hash
    used_at    timestamptz,
    PRIMARY KEY (tenant_id, reference),
    CHECK ((opened_at IS NULL) = (browser IS NULL)),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);

-- Somebody is signed in at a program. Whatever ends the browser's session, or
-- the account, or the program, ends this and everything below it (FR-061).
CREATE TABLE service_sessions (
    tenant_id    uuid NOT NULL,
    id           uuid NOT NULL,
    session_id   uuid NOT NULL,
    account_id   uuid NOT NULL,
    client_id    text NOT NULL,
    live         boolean NOT NULL,
    acr          text NOT NULL,
    amr          text[] NOT NULL,
    signed_in_at timestamptz NOT NULL,
    created_at   timestamptz NOT NULL,
    expires_at   timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, id),
    FOREIGN KEY (tenant_id, session_id) REFERENCES sessions ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);
CREATE INDEX service_sessions_session ON service_sessions (tenant_id, session_id);
CREATE INDEX service_sessions_account ON service_sessions (tenant_id, account_id);
CREATE INDEX service_sessions_client ON service_sessions (tenant_id, client_id);

CREATE TABLE codes (
    tenant_id  uuid NOT NULL,
    code       bytea NOT NULL, -- hash
    sid        uuid NOT NULL,
    redirect   text NOT NULL,
    challenge  text,
    nonce      text,
    scopes     text[] NOT NULL,
    expires_at timestamptz NOT NULL,
    used_at    timestamptz,
    PRIMARY KEY (tenant_id, code),
    FOREIGN KEY (tenant_id, sid) REFERENCES service_sessions ON DELETE CASCADE
);
CREATE INDEX codes_sid ON codes (tenant_id, sid);

CREATE TABLE access_tokens (
    tenant_id  uuid NOT NULL,
    token      bytea NOT NULL, -- hash
    sid        uuid NOT NULL,
    scopes     text[] NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, token),
    FOREIGN KEY (tenant_id, sid) REFERENCES service_sessions ON DELETE CASCADE
);
CREATE INDEX access_tokens_sid ON access_tokens (tenant_id, sid);

-- What programs signed counts once (RFC 7523, jti).
CREATE TABLE seen_assertions (
    tenant_id  uuid NOT NULL REFERENCES tenants,
    assertion  bytea NOT NULL, -- hash
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, assertion)
);

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['signing_keys', 'clients', 'client_secrets', 'client_access', 'requests',
                                'service_sessions', 'codes', 'access_tokens', 'seen_assertions'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY tenant ON %I USING (tenant_id = current_setting(''idp.tenant'')::uuid)', name);
    END LOOP;
END $$;

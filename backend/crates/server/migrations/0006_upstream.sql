-- Signing in with Google and the like (docu/accounts.md, "Ways to sign in").

CREATE TABLE upstreams (
    tenant_id     uuid NOT NULL REFERENCES tenants,
    id            uuid NOT NULL,
    issuer        text NOT NULL,
    client_id     text NOT NULL,
    client_secret bytea NOT NULL, -- sealed
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, issuer)
);

-- Linked by the subject, never by an address (T9).
CREATE TABLE upstream_links (
    tenant_id   uuid NOT NULL,
    id          uuid NOT NULL,
    upstream_id uuid NOT NULL,
    subject     text NOT NULL,
    account_id  uuid NOT NULL,
    shown       text NOT NULL, -- what to call it: the address there
    created_at  timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, upstream_id, subject),
    FOREIGN KEY (tenant_id, upstream_id) REFERENCES upstreams ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE
);
CREATE INDEX upstream_links_account ON upstream_links (tenant_id, account_id);

ALTER TABLE attempts
    DROP CONSTRAINT attempts_challenge_for_check,
    ADD CONSTRAINT attempts_challenge_for_check
        CHECK (challenge_for IN ('sign_in', 'new', 'upstream', 'newcomer')),
    -- Set if the first step was not the password but this link.
    ADD COLUMN password_link uuid,
    ADD CONSTRAINT attempts_link CHECK (password_link IS NULL OR password_of IS NOT NULL);

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['upstreams', 'upstream_links'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY tenant ON %I USING (tenant_id = current_setting(''idp.tenant'')::uuid)', name);
    END LOOP;
END $$;

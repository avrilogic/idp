-- What works in place of people: keys, and apps that connect themselves
-- (specs/006-machines-and-agents/plan.md).

-- One made by hand has a secret, and for a day perhaps the one before. An app
-- that connected itself (client) has tokens instead, and is always an agent.
CREATE TABLE agents (
    tenant_id  uuid NOT NULL,
    id         uuid NOT NULL,
    version    bigint NOT NULL,
    account_id uuid NOT NULL,
    name       text NOT NULL,
    is_agent   boolean NOT NULL,
    client     text, -- the address of the document in which the app says what it is
    created_at timestamptz NOT NULL,
    until      timestamptz,
    secret     bytea, -- hashes
    old_secret bytea,
    old_until  timestamptz,
    asked_from timestamptz, -- the hour in which it last asked for more, and how often
    asked      integer NOT NULL DEFAULT 0,
    PRIMARY KEY (tenant_id, id),
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE,
    CHECK ((client IS NULL) = (secret IS NOT NULL)),
    CHECK ((old_secret IS NULL) = (old_until IS NULL)),
    CHECK (is_agent OR client IS NULL),
    CHECK (until IS NOT NULL OR NOT is_agent)
);
CREATE UNIQUE INDEX agents_name ON agents (tenant_id, account_id, lower(name));

-- In which programs, and how much at most.
CREATE TABLE agent_limits (
    tenant_id uuid NOT NULL,
    agent_id  uuid NOT NULL,
    client_id text NOT NULL,
    level     text CHECK (level IN ('read', 'change')),
    actions   text[] NOT NULL,
    used_at   timestamptz,
    PRIMARY KEY (tenant_id, agent_id, client_id),
    FOREIGN KEY (tenant_id, agent_id) REFERENCES agents ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);
CREATE INDEX agent_limits_client ON agent_limits (tenant_id, client_id);

-- An app has sent somebody here, who has not answered yet.
CREATE TABLE agent_requests (
    tenant_id        uuid NOT NULL,
    request          bytea NOT NULL, -- hash
    browser          bytea NOT NULL, -- hash
    client           text NOT NULL,
    redirect         text NOT NULL,
    response_type    text NOT NULL,
    challenge        text NOT NULL,
    challenge_method text NOT NULL,
    state            text,
    scope            text NOT NULL,
    resource         text NOT NULL,
    app              text, -- what the document calls it; NULL: not read yet
    tries            integer NOT NULL DEFAULT 0, -- to read it
    expires_at       timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, request)
);

CREATE TABLE agent_codes (
    tenant_id  uuid NOT NULL,
    code       bytea NOT NULL, -- hash
    agent_id   uuid NOT NULL,
    redirect   text NOT NULL,
    challenge  text NOT NULL,
    expires_at timestamptz NOT NULL,
    used_at    timestamptz,
    PRIMARY KEY (tenant_id, code),
    FOREIGN KEY (tenant_id, agent_id) REFERENCES agents ON DELETE CASCADE
);
CREATE INDEX agent_codes_agent ON agent_codes (tenant_id, agent_id);

-- Used refresh tokens stay for a while: that one comes back, or that two that
-- came from the same one are used, is how a thief is found out.
CREATE TABLE agent_tokens (
    tenant_id  uuid NOT NULL,
    token      bytea NOT NULL, -- hash
    agent_id   uuid NOT NULL,
    refreshes  boolean NOT NULL,
    parent     bytea, -- hash of the refresh token that it came from; NULL: from a code
    made_at    timestamptz NOT NULL,
    expires_at timestamptz, -- NULL: with the connection
    used_at    timestamptz,
    PRIMARY KEY (tenant_id, token),
    FOREIGN KEY (tenant_id, agent_id) REFERENCES agents ON DELETE CASCADE,
    CHECK (refreshes = (expires_at IS NULL))
);
CREATE INDEX agent_tokens_agent ON agent_tokens (tenant_id, agent_id, expires_at);
CREATE INDEX agent_tokens_parent ON agent_tokens (tenant_id, parent);

-- What an agent would like to do and may not.
CREATE TABLE agent_wishes (
    tenant_id  uuid NOT NULL,
    id         uuid NOT NULL,
    agent_id   uuid NOT NULL,
    client_id  text NOT NULL,
    action     text NOT NULL,
    why        text NOT NULL,
    asked_at   timestamptz NOT NULL,
    refused_at timestamptz,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, agent_id, client_id, action),
    FOREIGN KEY (tenant_id, agent_id) REFERENCES agents ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['agents', 'agent_limits', 'agent_requests', 'agent_codes', 'agent_tokens',
                                'agent_wishes'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY tenant ON %I USING (tenant_id = current_setting(''idp.tenant'')::uuid)', name);
    END LOOP;
END $$;

-- The newest format of its rights that a program understands. Keys travel with
-- the second.
ALTER TABLE bundles ADD COLUMN reads bigint NOT NULL DEFAULT 1;

-- Programs hear of keys at once, as of rights. The state of rights is not
-- counted up: no key decides what somebody may do, and whoever weighs a change
-- of rights at this moment is not disturbed.
CREATE FUNCTION keys_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('rights', (CASE TG_OP WHEN 'DELETE' THEN OLD.tenant_id ELSE NEW.tenant_id END)::text);
    RETURN NULL;
END $$;
CREATE TRIGGER keys_changed AFTER INSERT OR DELETE OR UPDATE OF version ON agents
    FOR EACH ROW EXECUTE FUNCTION keys_changed();
CREATE TRIGGER keys_changed AFTER INSERT OR DELETE OR UPDATE OF level, actions ON agent_limits
    FOR EACH ROW EXECUTE FUNCTION keys_changed();
-- Only the first one of a connection. For those that follow each hour nobody has
-- to be woken: a program that sees one it does not know asks at once.
CREATE TRIGGER keys_changed AFTER INSERT ON agent_tokens
    FOR EACH ROW WHEN (NOT NEW.refreshes AND NEW.parent IS NULL) EXECUTE FUNCTION keys_changed();

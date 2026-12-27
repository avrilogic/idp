-- Outposts and the hosts they guard (specs/005-outposts/plan.md).

CREATE TABLE outposts (
    tenant_id    uuid NOT NULL REFERENCES tenants,
    id           uuid NOT NULL,
    version      bigint NOT NULL,
    name         text NOT NULL,
    made_at      timestamptz NOT NULL,
    -- The line that joins it; the key in it as a hash. It works once.
    line         bytea,
    line_ends_at timestamptz,
    key          text, -- public
    joined_at    timestamptz,
    asked_at     timestamptz,
    software     text NOT NULL DEFAULT '',
    -- Goes up whenever the outpost is told something else than the last time;
    -- of that a hash stays.
    told_version bigint NOT NULL DEFAULT 0,
    told         bytea,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, line),
    UNIQUE (tenant_id, key)
);

-- Each host is a program. Whoever removes that has removed this, too.
CREATE TABLE outpost_hosts (
    tenant_id     uuid NOT NULL,
    client_id     text NOT NULL,
    outpost_id    uuid NOT NULL,
    host          text NOT NULL,
    free          text[] NOT NULL,
    -- One more name for each header, or empty.
    user_header   text NOT NULL,
    name_header   text NOT NULL,
    email_header  text NOT NULL,
    groups_header text NOT NULL,
    sensitive     boolean NOT NULL,
    PRIMARY KEY (tenant_id, client_id),
    UNIQUE (tenant_id, host),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, outpost_id) REFERENCES outposts
);
CREATE INDEX outpost_hosts_outpost ON outpost_hosts (tenant_id, outpost_id);

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['outposts', 'outpost_hosts'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY tenant ON %I USING (tenant_id = current_setting(''idp.tenant'')::uuid)', name);
    END LOOP;
END $$;

-- Outposts wait at the same bell as programs that wait for events: what changes
-- people, groups and who may use what rings it already (0018).
CREATE FUNCTION outpost_changed() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('events', (CASE TG_OP WHEN 'DELETE' THEN OLD.tenant_id ELSE NEW.tenant_id END)::text);
    RETURN NULL;
END $$;
CREATE TRIGGER outpost_changed AFTER INSERT OR UPDATE OR DELETE ON outpost_hosts
    FOR EACH ROW EXECUTE FUNCTION outpost_changed();
CREATE TRIGGER outpost_gone AFTER DELETE ON outposts FOR EACH ROW EXECUTE FUNCTION outpost_changed();
CREATE TRIGGER outpost_changed AFTER UPDATE ON outposts FOR EACH ROW
    WHEN ((OLD.name, OLD.key) IS DISTINCT FROM (NEW.name, NEW.key)) EXECUTE FUNCTION outpost_changed();

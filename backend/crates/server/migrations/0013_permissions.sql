-- What somebody may do inside a program (docu/permissions.md).

-- Goes up with every change that rights depend on. Whoever changes rights says
-- for which number they looked at it (FR-306).
ALTER TABLE tenants ADD COLUMN rights_state bigint NOT NULL DEFAULT 0;

-- Counted from the clock, so that an installation set up anew is not behind the
-- one before: programs refuse what is older than what they have (T23).
ALTER TABLE installation ALTER COLUMN epoch SET DEFAULT extract(epoch FROM now())::bigint;

-- What can be done in a program: its manifest, the one that waits, what is
-- gone. json and not jsonb: the order is the one of the program.
CREATE TABLE catalogues (
    tenant_id uuid NOT NULL,
    client_id text NOT NULL,
    content   json NOT NULL,
    PRIMARY KEY (tenant_id, client_id),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);

-- Roles that an administrator made.
CREATE TABLE own_roles (
    tenant_id uuid NOT NULL,
    id        uuid NOT NULL,
    client_id text NOT NULL,
    name      text NOT NULL,
    actions   text[] NOT NULL,
    made_with bigint NOT NULL, -- version of the manifest
    gone_at   timestamptz,
    PRIMARY KEY (tenant_id, id),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);

-- Who has which role. What was taken stays for a while, to say who had what.
CREATE TABLE grants (
    tenant_id  uuid NOT NULL,
    id         uuid NOT NULL,
    client_id  text NOT NULL,
    role       text, -- one of the program
    own_role   uuid, -- or one of ours
    account_id uuid, -- to somebody
    group_id   uuid, -- or a group; neither: everybody
    until      timestamptz,
    why        text NOT NULL,
    given_by   uuid,
    given_at   timestamptz NOT NULL,
    taken_by   uuid,
    taken_at   timestamptz,
    PRIMARY KEY (tenant_id, id),
    CHECK (num_nonnulls(role, own_role) = 1),
    CHECK (num_nonnulls(account_id, group_id) <= 1),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, own_role) REFERENCES own_roles ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, group_id) REFERENCES groups ON DELETE CASCADE
);
CREATE UNIQUE INDEX grants_once ON grants (tenant_id, client_id, role, own_role, account_id, group_id)
    NULLS NOT DISTINCT WHERE taken_at IS NULL;

-- Which state of its rights a program gets, and what it said when it asked.
CREATE TABLE bundles (
    tenant_id   uuid NOT NULL,
    client_id   text NOT NULL,
    version     bigint NOT NULL,
    hash        bytea NOT NULL, -- of the content
    asked_at    timestamptz NOT NULL,
    has_epoch   bigint, -- what it had by then
    has_version bigint,
    mode        text NOT NULL CHECK (mode IN ('compare', 'idp')),
    PRIMARY KEY (tenant_id, client_id),
    CHECK ((has_epoch IS NULL) = (has_version IS NULL)),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['catalogues', 'own_roles', 'grants', 'bundles'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY tenant ON %I USING (tenant_id = current_setting(''idp.tenant'')::uuid)', name);
    END LOOP;
END $$;

-- Whoever has a role in a program may use it, too (FR-307). The core decides
-- the same (`Client::may_use`).
CREATE OR REPLACE FUNCTION may_use(tenant uuid, client text, account uuid) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT EXISTS (SELECT FROM clients WHERE tenant_id = $1 AND id = $2 AND everybody)
        OR EXISTS (SELECT FROM client_access WHERE tenant_id = $1 AND client_id = $2 AND account_id = $3)
        OR EXISTS (SELECT FROM client_groups c JOIN group_members m USING (tenant_id, group_id)
                   WHERE c.tenant_id = $1 AND c.client_id = $2 AND m.account_id = $3)
        OR EXISTS (SELECT FROM grants g
                   WHERE g.tenant_id = $1 AND g.client_id = $2 AND g.taken_at IS NULL
                     AND (g.until IS NULL OR g.until > now())
                     AND (g.account_id = $3
                          OR num_nonnulls(g.account_id, g.group_id) = 0
                          OR EXISTS (SELECT FROM group_members m WHERE m.tenant_id = $1
                                     AND m.group_id = g.group_id AND m.account_id = $3)))
$$;

-- At the end of the transaction: a role is taken before it is given anew with
-- another end.
CREATE CONSTRAINT TRIGGER end_lost_access AFTER UPDATE OF taken_at OR DELETE ON grants
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION end_lost_access();

-- Counts a change of rights, whichever way it comes, once in a transaction and
-- at its end: until then the number says what the transaction began with.
CREATE FUNCTION rights_changed() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    -- A restore writes rows without having entered a tenant.
    tenant uuid := CASE TG_OP WHEN 'DELETE' THEN OLD.tenant_id ELSE NEW.tenant_id END;
    done   text := tenant || ' ' || pg_current_xact_id();
BEGIN
    IF current_setting('idp.rights_changed', true) IS DISTINCT FROM done THEN
        UPDATE tenants SET rights_state = rights_state + 1 WHERE id = tenant;
        -- Heard after the commit: programs wait for it.
        PERFORM pg_notify('rights', tenant::text);
        PERFORM set_config('idp.rights_changed', done, true);
    END IF;
    RETURN NULL;
END $$;

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['groups', 'group_members', 'invitation_groups', 'client_access',
                                'client_groups', 'catalogues', 'own_roles', 'grants'] LOOP
        EXECUTE format('CREATE CONSTRAINT TRIGGER rights_changed AFTER INSERT OR UPDATE OR DELETE ON %I '
                       'DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION rights_changed()', name);
    END LOOP;
    -- Most changes of these have nothing to do with rights.
    FOREACH name IN ARRAY ARRAY['accounts', 'clients'] LOOP
        EXECUTE format('CREATE CONSTRAINT TRIGGER rights_changed AFTER INSERT OR DELETE ON %I '
                       'DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION rights_changed()', name);
    END LOOP;
END $$;
CREATE CONSTRAINT TRIGGER rights_changed_by_update AFTER UPDATE ON accounts
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
    WHEN ((OLD.state, OLD.is_admin, OLD.name) IS DISTINCT FROM (NEW.state, NEW.is_admin, NEW.name))
    EXECUTE FUNCTION rights_changed();
CREATE CONSTRAINT TRIGGER rights_changed_by_update AFTER UPDATE ON clients
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
    WHEN ((OLD.everybody, OLD.name) IS DISTINCT FROM (NEW.everybody, NEW.name))
    EXECUTE FUNCTION rights_changed();

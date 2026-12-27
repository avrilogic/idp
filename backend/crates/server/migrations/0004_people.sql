-- Groups, usernames, and acts that are confirmed one by one.

ALTER TABLE accounts ADD COLUMN username text;

-- Whose a username is, or was: it is never given to somebody else, not even
-- when the account is gone.
CREATE TABLE usernames (
    tenant_id  uuid NOT NULL REFERENCES tenants,
    username   text NOT NULL,
    account_id uuid NOT NULL,
    PRIMARY KEY (tenant_id, username)
);

CREATE TABLE groups (
    tenant_id uuid NOT NULL REFERENCES tenants,
    id        uuid NOT NULL,
    name      text NOT NULL,
    PRIMARY KEY (tenant_id, id)
);
CREATE UNIQUE INDEX groups_name ON groups (tenant_id, lower(name));

CREATE TABLE group_members (
    tenant_id  uuid NOT NULL,
    group_id   uuid NOT NULL,
    account_id uuid NOT NULL,
    PRIMARY KEY (tenant_id, group_id, account_id),
    FOREIGN KEY (tenant_id, group_id) REFERENCES groups ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE
);
CREATE INDEX group_members_account ON group_members (tenant_id, account_id);

-- The groups that may use a program, and that it is told about.
CREATE TABLE client_groups (
    tenant_id uuid NOT NULL,
    client_id text NOT NULL,
    group_id  uuid NOT NULL,
    PRIMARY KEY (tenant_id, client_id, group_id),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, group_id) REFERENCES groups ON DELETE CASCADE
);

-- An attempt that is for one act of an administrator: the hash of the call.
ALTER TABLE attempts
    ADD COLUMN act        bytea,
    ADD COLUMN act_proved boolean NOT NULL DEFAULT false,
    ADD CONSTRAINT attempts_act CHECK (act IS NOT NULL OR NOT act_proved);

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['usernames', 'groups', 'group_members', 'client_groups'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY tenant ON %I USING (tenant_id = current_setting(''idp.tenant'')::uuid)', name);
    END LOOP;
END $$;

-- Whether somebody may use a program: everybody may, or they are named, or one
-- of their groups is. The core decides the same (`Client::may_use`); this is
-- for what happens at the same moment.
CREATE FUNCTION may_use(tenant uuid, client text, account uuid) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT EXISTS (SELECT FROM clients WHERE tenant_id = $1 AND id = $2 AND everybody)
        OR EXISTS (SELECT FROM client_access WHERE tenant_id = $1 AND client_id = $2 AND account_id = $3)
        OR EXISTS (SELECT FROM client_groups c JOIN group_members m USING (tenant_id, group_id)
                   WHERE c.tenant_id = $1 AND c.client_id = $2 AND m.account_id = $3)
$$;

-- Whoever loses access is signed out there in the same transaction, whichever
-- way they lose it (FR-050): a group, an assignment, a removed group.
CREATE FUNCTION end_lost_access() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM service_sessions
    WHERE tenant_id = current_setting('idp.tenant')::uuid AND NOT may_use(tenant_id, client_id, account_id);
    RETURN NULL;
END $$;

CREATE TRIGGER end_lost_access AFTER DELETE ON group_members FOR EACH STATEMENT EXECUTE FUNCTION end_lost_access();
CREATE TRIGGER end_lost_access AFTER DELETE ON client_groups FOR EACH STATEMENT EXECUTE FUNCTION end_lost_access();
CREATE TRIGGER end_lost_access AFTER DELETE ON client_access FOR EACH STATEMENT EXECUTE FUNCTION end_lost_access();
-- At the end of the transaction: who may use it instead is written after this.
CREATE CONSTRAINT TRIGGER end_lost_access AFTER UPDATE OF everybody ON clients
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW WHEN (OLD.everybody AND NOT NEW.everybody) EXECUTE FUNCTION end_lost_access();

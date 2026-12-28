-- A program that works for itself has roles of its own in other programs
-- (docu/permissions.md).

-- Not in `grants`: one without account and group is for everybody there, also
-- for the version before this one, which still runs on the new tables.
CREATE TABLE program_grants (
    tenant_id  uuid NOT NULL,
    id         uuid NOT NULL,
    client_id  text NOT NULL, -- where the role is
    role       text, -- one of the program
    own_role   uuid, -- or one of ours
    program_id text NOT NULL, -- who has it
    until      timestamptz,
    why        text NOT NULL,
    given_by   uuid,
    given_at   timestamptz NOT NULL,
    taken_by   uuid,
    taken_at   timestamptz,
    used_at    timestamptz,
    PRIMARY KEY (tenant_id, id),
    CHECK (num_nonnulls(role, own_role) = 1),
    CHECK (program_id <> client_id),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, own_role) REFERENCES own_roles ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, program_id) REFERENCES clients ON DELETE CASCADE
);
CREATE UNIQUE INDEX program_grants_once ON program_grants (tenant_id, client_id, role, own_role, program_id)
    NULLS NOT DISTINCT WHERE taken_at IS NULL;
CREATE INDEX program_grants_holder ON program_grants (tenant_id, program_id);
ALTER TABLE program_grants ENABLE ROW LEVEL SECURITY;
ALTER TABLE program_grants FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant ON program_grants USING (tenant_id = current_setting('idp.tenant')::uuid);

-- That one was used is no change of rights.
CREATE CONSTRAINT TRIGGER rights_changed AFTER INSERT OR DELETE OR UPDATE OF taken_at ON program_grants
    DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION rights_changed();

-- Programs hear at once that another one has a new key, as of the keys of
-- people. The state of rights is not counted up for it.
CREATE FUNCTION program_keys_changed() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    tenant uuid := CASE TG_OP WHEN 'DELETE' THEN OLD.tenant_id ELSE NEW.tenant_id END;
    client text := CASE TG_OP WHEN 'DELETE' THEN OLD.client_id ELSE NEW.client_id END;
BEGIN
    IF EXISTS (SELECT FROM program_grants g WHERE g.tenant_id = tenant AND g.program_id = client
               AND g.taken_at IS NULL) THEN
        PERFORM pg_notify('rights', tenant::text);
    END IF;
    RETURN NULL;
END $$;
CREATE TRIGGER keys_changed AFTER INSERT OR DELETE ON client_secrets
    FOR EACH ROW EXECUTE FUNCTION program_keys_changed();

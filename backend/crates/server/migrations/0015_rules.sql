-- Rules take away what roles allow, and networks are what they name
-- (docu/permissions.md, "Rules").

CREATE TABLE networks (
    tenant_id uuid NOT NULL REFERENCES tenants,
    id        uuid NOT NULL,
    name      text NOT NULL,
    ranges    text[] NOT NULL, -- 192.168.0.0/16
    PRIMARY KEY (tenant_id, id)
);

-- Ids in lists have no foreign key. One that is gone matches nobody and no
-- program; for networks the core refuses to take one that a rule names.
CREATE TABLE rules (
    tenant_id     uuid NOT NULL REFERENCES tenants,
    id            uuid NOT NULL,
    name          text NOT NULL,
    who           text NOT NULL CHECK (who IN ('everybody', 'these', 'keys')),
    accounts      uuid[] NOT NULL,
    groups        uuid[] NOT NULL,
    level         text CHECK (level IN ('read', 'change', 'manage')), -- and above
    actions       text[], -- or these
    programs      text[], -- none: all, also those that come later
    networks      uuid[] NOT NULL,
    signed_in     text CHECK (signed_in IN ('second_factor', 'passkey')),
    lately        boolean NOT NULL,
    made_by       uuid,
    made_at       timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, id),
    CHECK (num_nonnulls(level, actions) = 1)
);

-- An administrator has said that a program knows where people are.
ALTER TABLE catalogues ADD COLUMN knows_where boolean NOT NULL DEFAULT false;
-- It says where they are when it asks what they may do.
ALTER TABLE bundles ADD COLUMN tells_where boolean NOT NULL DEFAULT false;

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['networks', 'rules'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY tenant ON %I USING (tenant_id = current_setting(''idp.tenant'')::uuid)', name);
        EXECUTE format('CREATE CONSTRAINT TRIGGER rights_changed AFTER INSERT OR UPDATE OR DELETE ON %I '
                       'DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION rights_changed()', name);
    END LOOP;
END $$;

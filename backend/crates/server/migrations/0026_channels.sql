-- What programs can be asked over the channel that they keep open, and what
-- somebody says once at idp for their programs (docu/notifications.md).

-- Remembered, so that a program that is away is not taken for one that cannot be
-- asked.
CREATE TABLE channels (
    tenant_id     uuid NOT NULL,
    client_id     text NOT NULL,
    notifications boolean NOT NULL, -- what it tells people, and on which ways
    heard_at      timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, client_id),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE
);

-- The address that a program knows somebody by, where it is not the primary one.
CREATE TABLE program_addresses (
    tenant_id  uuid NOT NULL,
    client_id  text NOT NULL,
    account_id uuid NOT NULL,
    address_id uuid NOT NULL,
    PRIMARY KEY (tenant_id, account_id, client_id),
    FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, address_id) REFERENCES addresses ON DELETE CASCADE
);
CREATE INDEX program_addresses_address ON program_addresses (tenant_id, address_id);

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['channels', 'program_addresses'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY tenant ON %I USING (tenant_id = current_setting(''idp.tenant'')::uuid)', name);
    END LOOP;
END $$;

-- Whether a program follows when the address of somebody changes: it asks for
-- it, and hears of the change. A program without a stream knows its people by
-- their address, and would take them for somebody else.
CREATE FUNCTION follows_addresses(tenant uuid, client text, account uuid) RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT EXISTS (SELECT FROM client_accounts k JOIN streams s USING (tenant_id, client_id)
                   WHERE k.tenant_id = $1 AND k.client_id = $2 AND k.account_id = $3
                     AND 'email' = ANY (k.scopes) AND may_use($1, $2, $3))
$$;

ALTER TABLE accounts ADD COLUMN language text; -- BCP 47

-- Programs hear of both.
CREATE TRIGGER account_changed AFTER INSERT OR DELETE OR UPDATE ON program_addresses
    FOR EACH ROW EXECUTE FUNCTION account_changed();
DROP TRIGGER account_changed_by_update ON accounts;
CREATE TRIGGER account_changed_by_update AFTER UPDATE ON accounts FOR EACH ROW
    WHEN ((OLD.state, OLD.name, OLD.username, OLD.language)
          IS DISTINCT FROM (NEW.state, NEW.name, NEW.username, NEW.language))
    EXECUTE FUNCTION account_changed();

-- As before (0018_streams.sql), with the address for this program and the
-- language. Whoever chose neither shows the same as before, so nobody hears of
-- anything because of this.
CREATE OR REPLACE FUNCTION known_accounts(tenant uuid, client text)
RETURNS TABLE (account_id uuid, is_there boolean, open boolean, claims jsonb) LANGUAGE sql STABLE AS $$
    SELECT k.account_id, a.id IS NOT NULL,
           coalesce(a.state = 'active' AND may_use(k.tenant_id, k.client_id, k.account_id), false),
           jsonb_strip_nulls(jsonb_build_object(
               'name', CASE WHEN 'profile' = ANY(k.scopes) THEN a.name END,
               'preferred_username', CASE WHEN 'profile' = ANY(k.scopes) THEN a.username END,
               'locale', CASE WHEN 'profile' = ANY(k.scopes) THEN a.language END,
               'email', CASE WHEN 'email' = ANY(k.scopes) THEN e.email END,
               'email_verified', CASE WHEN 'email' = ANY(k.scopes) AND e.email IS NOT NULL THEN true END))
    FROM client_accounts k
    LEFT JOIN accounts a ON a.tenant_id = k.tenant_id AND a.id = k.account_id
    LEFT JOIN program_addresses p ON p.tenant_id = k.tenant_id AND p.account_id = k.account_id AND p.client_id = k.client_id
    LEFT JOIN addresses e ON e.tenant_id = k.tenant_id AND e.account_id = k.account_id
        AND CASE WHEN p.address_id IS NULL THEN e.is_primary ELSE e.id = p.address_id END
    WHERE k.tenant_id = $1 AND k.client_id = $2
$$;

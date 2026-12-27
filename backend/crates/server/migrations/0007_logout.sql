-- Programs hear that somebody is signed out there (Back-Channel Logout 1.0,
-- FR-049).

-- Where they want to hear it. NULL: they cannot.
ALTER TABLE clients ADD COLUMN backchannel_logout text;

-- Who has to be told, until they have taken it. Address and algorithm are
-- copies: the program may be gone, and has to be told all the same.
CREATE TABLE logouts (
    tenant_id  uuid NOT NULL REFERENCES tenants,
    sid        uuid NOT NULL, -- of the service session that has ended
    account_id uuid NOT NULL,
    client_id  text NOT NULL,
    address    text NOT NULL,
    algorithm  text NOT NULL,
    tries      int NOT NULL DEFAULT 0,
    next_at    timestamptz, -- NULL: at once
    PRIMARY KEY (tenant_id, sid)
);

-- A service session ends in many ways: with the browser's session, the
-- account, a group, an assignment, the program, by itself or by age. Here all
-- of them pass, in the same transaction. A session whose code was never
-- redeemed is none for the program.
CREATE FUNCTION tell_program() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO logouts (tenant_id, sid, account_id, client_id, address, algorithm)
    SELECT g.tenant_id, g.id, g.account_id, c.id, c.backchannel_logout, c.algorithm
    FROM gone g JOIN clients c ON c.tenant_id = g.tenant_id AND c.id = g.client_id
    WHERE g.live AND c.backchannel_logout IS NOT NULL;
    IF FOUND THEN
        -- Heard after the commit (db.rs), so that nobody waits for the minute.
        PERFORM pg_notify('logouts', current_setting('idp.tenant'));
    END IF;
    RETURN NULL;
END $$;

CREATE TRIGGER tell_program AFTER DELETE ON service_sessions
    REFERENCING OLD TABLE AS gone FOR EACH STATEMENT EXECUTE FUNCTION tell_program();

ALTER TABLE logouts ENABLE ROW LEVEL SECURITY;
ALTER TABLE logouts FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant ON logouts USING (tenant_id = current_setting('idp.tenant')::uuid);

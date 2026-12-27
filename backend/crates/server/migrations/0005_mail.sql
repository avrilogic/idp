-- Mails that wait, invitations, codes and links by mail, the way back into an
-- account, and leaving.

ALTER TABLE tenants ADD COLUMN open_sign_up boolean NOT NULL DEFAULT false;

ALTER TABLE accounts
    DROP CONSTRAINT accounts_state_check,
    ADD CONSTRAINT accounts_state_check CHECK (state IN ('active', 'suspended', 'leaving')),
    ADD COLUMN leaving_since timestamptz,
    ADD CONSTRAINT accounts_leaving CHECK ((state = 'leaving') = (leaving_since IS NOT NULL)),
    -- An administrator takes away what somebody lost, but not before this.
    ADD COLUMN reset_at timestamptz;

-- The owner removed it; until then it still opens the way back.
ALTER TABLE addresses ADD COLUMN recovery_until timestamptz;

CREATE TABLE mails (
    tenant_id  uuid NOT NULL REFERENCES tenants,
    id         uuid NOT NULL,
    letter     bytea NOT NULL, -- sealed: to whom, subject and text
    tries      integer NOT NULL DEFAULT 0,
    next_at    timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, id)
);
CREATE INDEX mails_next ON mails (tenant_id, next_at);

CREATE TABLE invitations (
    tenant_id  uuid NOT NULL REFERENCES tenants,
    id         uuid NOT NULL,
    token      bytea NOT NULL, -- hash
    email      text NOT NULL,
    created_by uuid NOT NULL,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, token),
    UNIQUE (tenant_id, email)
);

CREATE TABLE invitation_groups (
    tenant_id     uuid NOT NULL,
    invitation_id uuid NOT NULL,
    group_id      uuid NOT NULL,
    PRIMARY KEY (tenant_id, invitation_id, group_id),
    FOREIGN KEY (tenant_id, invitation_id) REFERENCES invitations ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, group_id) REFERENCES groups ON DELETE CASCADE
);

-- What only the reader of a mailbox knows: a code to type in, or a link. The
-- rows are also the count of the mails somebody asked for.
CREATE TABLE mail_codes (
    tenant_id  uuid NOT NULL REFERENCES tenants,
    id         uuid NOT NULL,
    purpose    text NOT NULL CHECK (purpose IN ('join', 'address', 'recovery')),
    email      text NOT NULL,
    account_id uuid,
    code       bytea, -- sealed: eight digits would not be safe as a hash
    link       bytea, -- hash
    tries      integer NOT NULL DEFAULT 0,
    network    text NOT NULL,
    created_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, link),
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE,
    CHECK ((code IS NULL) <> (link IS NULL))
);
CREATE INDEX mail_codes_email ON mail_codes (tenant_id, email, created_at);
CREATE INDEX mail_codes_network ON mail_codes (tenant_id, network, created_at);

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['mails', 'invitations', 'invitation_groups', 'mail_codes'] LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', name);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY', name);
        EXECUTE format('CREATE POLICY tenant ON %I USING (tenant_id = current_setting(''idp.tenant'')::uuid)', name);
    END LOOP;
END $$;

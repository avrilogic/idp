-- With what people sign in besides the password (docu/accounts.md).

ALTER TABLE accounts
    -- The authenticator app: all three or none.
    ADD COLUMN app_seed     bytea, -- sealed
    ADD COLUMN app_added_at timestamptz,
    ADD COLUMN app_step     bigint, -- the code that counted last
    -- The hashes of the recovery codes that are left, sealed together.
    ADD COLUMN recovery     bytea,
    ADD CONSTRAINT accounts_app CHECK (num_nulls(app_seed, app_added_at, app_step) IN (0, 3));

CREATE TABLE passkeys (
    tenant_id     uuid NOT NULL,
    id            uuid NOT NULL,
    account_id    uuid NOT NULL,
    credential_id bytea NOT NULL, -- the device's name for it
    credential    jsonb NOT NULL, -- public key and counter, as webauthn-rs writes them
    name          text NOT NULL,
    created_at    timestamptz NOT NULL,
    used_at       timestamptz,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, credential_id),
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE
);
CREATE INDEX passkeys_account ON passkeys (tenant_id, account_id);
ALTER TABLE passkeys ENABLE ROW LEVEL SECURITY;
ALTER TABLE passkeys FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant ON passkeys USING (tenant_id = current_setting('idp.tenant')::uuid);

ALTER TABLE attempts
    -- Whose password was right, and when. No foreign key: an attempt lives for
    -- 15 minutes, and the account is looked up again.
    ADD COLUMN password_of   uuid,
    ADD COLUMN password_at   timestamptz,
    -- What a passkey was asked last: to sign in, or to be a new one.
    ADD COLUMN challenge_for text CHECK (challenge_for IN ('sign_in', 'new')),
    ADD COLUMN challenge     text,
    ADD CONSTRAINT attempts_password CHECK (num_nulls(password_of, password_at) IN (0, 2)),
    ADD CONSTRAINT attempts_challenge CHECK (num_nulls(challenge_for, challenge) IN (0, 2));

-- What the person proved who they are with. Until now there was the password.
ALTER TABLE sessions ADD COLUMN methods text[] NOT NULL DEFAULT '{password}';
ALTER TABLE sessions ALTER COLUMN methods DROP DEFAULT;

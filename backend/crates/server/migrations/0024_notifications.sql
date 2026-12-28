-- One process at a time sends mails, and one event is told once (docu/mail.md).

-- What was sent and had an event stays without its letter, so that nobody tells
-- it once more. An older idp never finds it due.
ALTER TABLE mails
    ALTER COLUMN letter DROP NOT NULL,
    ADD COLUMN event bytea, -- hash of what it tells and whom
    ADD COLUMN done_at timestamptz,
    ADD CONSTRAINT mails_done CHECK ((letter IS NULL) = (done_at IS NOT NULL)),
    ADD CONSTRAINT mails_event UNIQUE (tenant_id, event);

-- Who sends now. By the clock of the database, since the clocks of two machines
-- differ.
CREATE TABLE mail_turns (
    tenant_id uuid PRIMARY KEY REFERENCES tenants,
    sender    uuid NOT NULL,
    until     timestamptz NOT NULL
);
ALTER TABLE mail_turns ENABLE ROW LEVEL SECURITY;
ALTER TABLE mail_turns FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant ON mail_turns USING (tenant_id = current_setting('idp.tenant')::uuid);

-- The address of an account that its mails go to, unless every address gets
-- them; without one it is the primary address.
ALTER TABLE addresses ADD COLUMN mailed boolean NOT NULL DEFAULT false;
CREATE UNIQUE INDEX addresses_mailed ON addresses (tenant_id, account_id) WHERE mailed;

-- What people are told (docu/notifications.md).
CREATE TABLE notifications (
    tenant_id  uuid NOT NULL,
    id         uuid NOT NULL,
    account_id uuid NOT NULL,
    kind       text NOT NULL,
    event      bytea, -- hash of what it tells
    title      text NOT NULL,
    text       text NOT NULL,
    target     text NOT NULL,
    at         timestamptz NOT NULL,
    listed     boolean NOT NULL,
    read_at    timestamptz,
    daily      boolean NOT NULL, -- the mail of the day has yet to tell it
    PRIMARY KEY (tenant_id, id),
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE,
    UNIQUE (tenant_id, account_id, event)
);
CREATE INDEX notifications_own ON notifications (tenant_id, account_id, id DESC) WHERE listed;
CREATE INDEX notifications_daily ON notifications (tenant_id, at) WHERE daily;
ALTER TABLE notifications ENABLE ROW LEVEL SECURITY;
ALTER TABLE notifications FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant ON notifications USING (tenant_id = current_setting('idp.tenant')::uuid);

-- What somebody chose. Whoever has no row chose nothing.
CREATE TABLE notification_ways (
    tenant_id  uuid NOT NULL,
    account_id uuid NOT NULL,
    preset     text NOT NULL,
    own        jsonb NOT NULL, -- by kind: whether it is listed, when its mail comes, to which address
    PRIMARY KEY (tenant_id, account_id),
    FOREIGN KEY (tenant_id, account_id) REFERENCES accounts ON DELETE CASCADE
);
ALTER TABLE notification_ways ENABLE ROW LEVEL SECURITY;
ALTER TABLE notification_ways FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant ON notification_ways USING (tenant_id = current_setting('idp.tenant')::uuid);

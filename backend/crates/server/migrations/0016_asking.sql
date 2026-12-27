-- Programs that ask to be connected without a pairing key (specs/012-pairing,
-- US5).

-- One waits until an administrator types its code, a day at most. One that is
-- connected is gone from here; one that was refused stays for the rest of the
-- day, so that it hears it.
CREATE TABLE askings (
    tenant_id          uuid NOT NULL REFERENCES tenants,
    id                 uuid NOT NULL,
    key                text NOT NULL, -- public
    code               text NOT NULL,
    host               text NOT NULL,
    -- What it says about itself. Nobody has checked it.
    name               text NOT NULL,
    redirects          text[] NOT NULL,
    after_logout       text[] NOT NULL,
    backchannel_logout text,
    software           text NOT NULL,
    software_version   text NOT NULL,
    software_accounts  text[] NOT NULL,
    from_address       text NOT NULL,
    asked_at           timestamptz NOT NULL,
    ends_at            timestamptz NOT NULL,
    refused_at         timestamptz,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, key),
    UNIQUE (tenant_id, code)
);
ALTER TABLE askings ENABLE ROW LEVEL SECURITY;
ALTER TABLE askings FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant ON askings USING (tenant_id = current_setting('idp.tenant')::uuid);

ALTER TABLE tenants ADD COLUMN programs_may_ask boolean NOT NULL DEFAULT true;

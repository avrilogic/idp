-- Accounts that programs had themselves, and passwords typed in programs
-- (specs/003-accounts-from-services/plan.md).

-- What an administrator allows a program. Neither is on by itself.
ALTER TABLE clients
    ADD COLUMN may_type boolean NOT NULL DEFAULT false,
    ADD COLUMN may_move boolean NOT NULL DEFAULT false;

-- Whoever wants it types the password nowhere else.
ALTER TABLE accounts ADD COLUMN only_here boolean NOT NULL DEFAULT false;

-- A session that began with a password typed in this program, and is good for
-- nothing else. Nobody has its token. NOT VALID, as looking at the rows there are
-- would need a tenant; the column is empty in all of them.
ALTER TABLE sessions ADD COLUMN client_id text;
ALTER TABLE sessions ADD FOREIGN KEY (tenant_id, client_id) REFERENCES clients ON DELETE CASCADE NOT VALID;
CREATE INDEX sessions_client ON sessions (tenant_id, client_id) WHERE client_id IS NOT NULL;

-- Wrong passwords that came through a program. No foreign key: they count for an
-- hour, whatever becomes of it.
ALTER TABLE failures ADD COLUMN client_id text;
CREATE INDEX failures_client ON failures (tenant_id, client_id, at) WHERE client_id IS NOT NULL;

-- A request can be for more than signing in. The hash that comes with a move is
-- sealed; the id is there to seal it for this row.
ALTER TABLE requests
    ADD COLUMN id           uuid NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN offered_hash bytea,
    ADD COLUMN agreed       uuid; -- the account whose yes it is
ALTER TABLE codes ADD COLUMN purpose text;

-- What a program says about the accounts it has.
ALTER TABLE client_accounts ADD COLUMN administrative boolean NOT NULL DEFAULT false;
ALTER TABLE streams ADD COLUMN kept_there bigint; -- NULL: it does not say

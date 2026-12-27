-- Two instances, one writes (docu/instances.md). Zero: there is one, and
-- nothing of this counts. The number rises with every change of the writer.
ALTER TABLE installation
    ADD COLUMN term            bigint   NOT NULL DEFAULT 0 CHECK (term >= 0),
    ADD COLUMN writer          smallint NOT NULL DEFAULT 1 CHECK (writer IN (1, 2)),
    -- The writer goes on without its copy, by itself or because somebody said so.
    ADD COLUMN alone_since     timestamptz,
    ADD COLUMN alone_by_person boolean  NOT NULL DEFAULT false,
    -- How the writer came to it: hand_over, take_over, itself.
    ADD COLUMN term_by         text     NOT NULL DEFAULT '',
    -- The oldest program that runs on these tables, by its last migration (db.rs).
    ADD COLUMN runs_from       bigint   NOT NULL DEFAULT 0,
    -- What the logs of the tenants and the administrators know of it.
    ADD COLUMN term_told       text     NOT NULL DEFAULT '0';

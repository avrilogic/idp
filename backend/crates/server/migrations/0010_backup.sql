-- Backup and restore (docu/operations.md).
ALTER TABLE installation
    -- Counts the restores: what was made before the last one is told apart.
    ADD COLUMN epoch        bigint NOT NULL DEFAULT 1,
    -- Closed after a restore, until somebody has read what it lost.
    ADD COLUMN sign_in_open boolean NOT NULL DEFAULT true;

-- Up to which entry the journal has the log.
ALTER TABLE tenants ADD COLUMN journaled bigint NOT NULL DEFAULT 0;

-- What two instances need in the database, as postgres, where idp writes; the
-- copy gets it with everything else. Can run again at any time (second.sh).
SELECT 'CREATE ROLE copy LOGIN REPLICATION' WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'copy') \gexec
-- No superuser: idp may raise a copy, switch the waiting for it, and see how far it is; a checkpoint makes sure that it waits.
GRANT EXECUTE ON FUNCTION pg_promote(boolean, integer), pg_reload_conf() TO idp;
GRANT ALTER SYSTEM ON PARAMETER synchronous_standby_names TO idp;
GRANT pg_read_all_stats, pg_checkpoint TO idp;

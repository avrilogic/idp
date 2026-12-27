-- The user idp works with. No superuser and no BYPASSRLS: row level security
-- must hold for it, and idp refuses to start otherwise. A deployment runs the
-- same with a password of its own (docu/configuration.md).
CREATE ROLE idp LOGIN PASSWORD 'idp' NOSUPERUSER NOBYPASSRLS;
CREATE DATABASE idp OWNER idp;
CREATE DATABASE idp_test OWNER idp;
-- The tests commit thousands of times and keep nothing.
ALTER DATABASE idp_test SET synchronous_commit = off;

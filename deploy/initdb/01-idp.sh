#!/bin/sh
# The user idp works with. No superuser and no BYPASSRLS: row level security
# must hold for it, and idp refuses to start otherwise.
set -eu
psql -v ON_ERROR_STOP=1 -v password="$(cat /secrets/idp-password)" -U postgres <<'SQL'
CREATE ROLE idp LOGIN PASSWORD :'password' NOSUPERUSER NOBYPASSRLS;
CREATE DATABASE idp OWNER idp;
SQL

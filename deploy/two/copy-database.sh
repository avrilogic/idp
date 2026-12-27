#!/bin/sh
# Fetches the whole database of the other instance and puts it in the place of
# the one here, which must not run. Called by follow.sh, as postgres.
#   copy-database.sh <address of the other one> <1 or 2: this one> <folder with instance.pem and other.pem>
set -eu
# PostgreSQL does not start in a folder that others can read.
umask 077
slot="idp_$2"
port=${IDP_OTHER_DB_PORT:-5432}
other="host=$1 port=$port user=copy sslmode=verify-ca sslrootcert=$3/other.pem sslcert=$3/instance.pem sslkey=$3/instance.pem connect_timeout=5"
# The nearest folder that belongs to postgres; the image keeps some to root.
place=$(dirname "$PGDATA")
while [ ! -w "$place" ]; do place=$(dirname "$place"); done
new="$place/new-copy"
rm -rf "$new"
# What it kept for the copy that was here before is of no use any more.
psql "$other replication=1" -qc "DROP_REPLICATION_SLOT $slot WAIT" 2>/dev/null || true
pg_basebackup -d "$other" -D "$new" -R -X stream -c fast -C -S "$slot"
# Nothing here is lost before everything of the other one has arrived. Without
# PG_VERSION PostgreSQL does not start: half of a copy is none.
mkdir -p "$PGDATA"
rm -f "$PGDATA/PG_VERSION"
find "$PGDATA" -mindepth 1 -delete
mv "$new/PG_VERSION" "$place/new-version"
find "$new" -mindepth 1 -maxdepth 1 -exec mv {} "$PGDATA/" \;
mv "$place/new-version" "$PGDATA/PG_VERSION"
rmdir "$new"

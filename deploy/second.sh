#!/bin/sh
# Prepares this machine for two instances, as root; run it on both. What is
# there already stays, so it can run again at any time.
# docu/deployment.md, "A second instance"
set -eu
cd "$(dirname "$0")"
umask 077
[ "$(id -u)" = 0 ] || { echo "run it as root" >&2; exit 1; }
# As Compose reads it: without quotes, and without what stands behind the value.
value() { sed -n "s/^$1=[\"']\{0,1\}\([^ #\"']*\).*/\1/p" .env; }
image=$(value IDP_IMAGE)
me=$(value IDP_INSTANCE)
other=$(value IDP_OTHER_HOST)
case "$me" in 1 | 2) ;; *) echo "set IDP_INSTANCE in .env to 1 or 2" >&2; exit 1 ;; esac
[ -n "$other" ] || { echo "set IDP_OTHER_HOST in .env" >&2; exit 1; }

own=secrets/idp/instance.pem
if [ ! -s "$own" ]; then
	docker run --rm --network none "$image" instance new-key > "$own.new"
	mv "$own.new" "$own"
fi
if [ ! -s secrets/idp/other.pem ]; then
	echo "Put this certificate into secrets/idp/other.pem on the other machine:" >&2
	sed -n '/BEGIN CERTIFICATE/,$p' "$own"
	echo "and its certificate into secrets/idp/other.pem here. Then run this again." >&2
	exit 1
fi
# The same for PostgreSQL, which runs as another user.
cp "$own" secrets/idp/other.pem secrets/db/
sed "s/\bOTHER\b/$other\/32/" two/pg_hba.conf > secrets/db/pg_hba.conf
chown 70:70 secrets/db/*
chown 65532:65532 secrets/idp/*
chmod 600 secrets/db/* secrets/idp/*
chmod 755 two
chmod 644 two/*
echo "this machine is ready for a second instance; go on with the next step of the guide"

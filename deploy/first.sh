#!/bin/sh
# Lets the instance of this machine, which is the only one so far, begin as the
# one of two that writes. People wait for some seconds.
# docu/deployment.md, "A second instance"
set -eu
cd "$(dirname "$0")"
docker compose up -d --wait db
docker compose exec -T db psql -U postgres -d idp -q -v ON_ERROR_STOP=1 < two/grants.sql
docker compose up -d idp
i=0
until state=$(docker compose exec -T idp /idp instance status 2>&1) && echo "$state" | grep -Eq "nobody has said|  writes, "; do
	i=$((i + 1))
	[ $i -lt 20 ] || { echo "$state" >&2; exit 1; }
	sleep 1
done
if echo "$state" | grep -q "nobody has said"; then
	docker compose exec -T idp /idp instance alone
fi
echo "now follow.sh on the other machine"

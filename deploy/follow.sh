#!/bin/sh
# Makes this instance the copy of the other one: for the first time, after a
# hand-over, after a crash. Always a full copy; it takes about a minute.
#   follow.sh [--discard]   (the data here cannot be read any more: no backup of it)
# docu/deployment.md, "A second instance"
set -eu
cd "$(dirname "$0")"
# As Compose reads it: without quotes, and without what stands behind the value.
value() { sed -n "s/^$1=[\"']\{0,1\}\([^ #\"']*\).*/\1/p" .env; }

# Without its database, idp still knows how the other one is.
docker compose up -d --wait db || true
docker compose up -d --no-deps idp
i=0
until state=$(docker compose exec -T idp /idp instance status --short 2>/dev/null) &&
	[ "${state#* }" = writes ] && [ "${state% *}" != writes ]; do
	i=$((i + 1))
	if [ $i -ge 20 ]; then
		echo "this works only while the other instance writes and this one does not (here and there: ${state:-no answer}):" >&2
		docker compose exec -T idp /idp instance status >&2 || true
		exit 1
	fi
	sleep 1
done
mine=$(docker compose exec -T idp /idp instance status | sed -n 2p)
if [ "${state% *}" = closed ] && [ "${1:-}" != --discard ]; then
	case "$mine" in
	*"nothing in the database"*) ;;
	*"database does not answer"*)
		echo "The database here does not start, so there can be no backup of what is in it: docker compose logs db" >&2
		echo "If it is of no use any more: follow.sh --discard" >&2
		exit 1
		;;
	*)
		# What was changed here and nowhere else can be looked up in it.
		mkdir -p backup/old
		chown 65532 backup/old
		docker compose run --rm --no-deps -e IDP_BACKUP_DIR=/backup/old idp backup now --of-old-data
		;;
	esac
fi
docker compose stop idp db
docker compose run --rm --no-deps --user postgres --entrypoint sh db \
	/two/copy-database.sh "$(value IDP_OTHER_HOST)" "$(value IDP_INSTANCE)" /secrets
docker compose up -d --wait
docker compose exec -T idp /idp instance status

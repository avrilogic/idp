#!/bin/sh
# Fetches idp's backups and its journal, on a machine that is not idp's. Run it
# every 5 minutes, e.g. with a timer. It fails, and says why, if nothing new comes;
# whatever runs it has to tell somebody.
#
#   fetch-backup.sh idp@idp-machine:/ /srv/idp-backup
set -eu
from=$1
to=$2
mkdir -p "$to/monthly"
# Somebody else may have taken over idp's machine. So only names of exactly this
# form come here, and what was fetched once is never fetched again: that machine can
# neither change it nor delete it. The time of a file is when it came, not what
# that machine says.
d='[0-9]'
stamp="$d$d$d$d-$d$d-$d${d}T$d$d-$d$d-$d${d}Z.age"
rsync -d --ignore-existing --include "backup-$stamp" --include "journal-$stamp" --exclude '*' "$from" "$to/"
cd "$to"

# 30 days of backups, 35 of the journal, and the first backup that came in
# each month for a year.
find . -maxdepth 1 -name "journal-$stamp" -mtime +35 -delete
find . -maxdepth 1 -name "backup-$stamp" -mtime +30 -delete
find monthly -name '*.age' -mtime +366 -delete
month=$(date -u +%Y-%m)
newest=$(find . -maxdepth 1 -name "backup-$stamp" | sort | tail -n 1)
if [ -n "$newest" ] && [ ! -e "monthly/$month.age" ]; then
	cp "$newest" "monthly/$month.age"
fi

if [ -z "$(find . -maxdepth 1 -name "backup-$stamp" -mmin -2160)" ]; then
	echo "idp: no backup has come for 36 hours" >&2
	exit 1
fi

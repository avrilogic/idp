#!/bin/sh
# Makes the folders and secrets that compose.yml wants, as root. What is there
# already stays, so it can run again at any time.
set -eu
cd "$(dirname "$0")"
umask 077
# Of the user that fetches the backups (docu/deployment.md).
BACKUP_GROUP=8860
[ "$(id -u)" = 0 ] || { echo "run it as root" >&2; exit 1; }
[ -f .env ] || { echo "copy env.example to .env and fill it in first" >&2; exit 1; }
image=$(sed -n 's/^IDP_IMAGE=//p' .env)
[ -n "$image" ] || { echo "set IDP_IMAGE in .env first" >&2; exit 1; }

random() { od -An -N32 -tx1 /dev/urandom | tr -d ' \n'; }
mkdir -p db backup secrets/db secrets/idp
# db belongs to the postgres of the Alpine image; it makes its own folder in it.
chown 70:70 db
[ -s secrets/db/postgres-password ] || random > secrets/db/postgres-password
[ -s secrets/db/idp-password ] || random > secrets/db/idp-password
echo "postgres://idp:$(cat secrets/db/idp-password)@db:5432/idp?sslmode=disable" > secrets/idp/database-url
[ -e secrets/idp/smtp-password ] || : > secrets/idp/smtp-password
if [ ! -s secrets/idp/sealing.keys ]; then
	docker run --rm --network none "$image" seal new-key > secrets/idp/new.keys
	mv secrets/idp/new.keys secrets/idp/sealing.keys
	echo "made a sealing key: put a copy of secrets/idp/sealing.keys into the password safe now"
fi

# The users inside the containers: postgres, and nonroot. Files that somebody
# copied here may be open to everybody.
chown -R 70:70 secrets/db
chown -R 65532:65532 secrets/idp
chmod 700 secrets/db secrets/idp
chmod 600 secrets/db/* secrets/idp/*
# Whoever fetches the backups has a group of their own, and no way to secrets/.
chown 65532:"$BACKUP_GROUP" backup
chmod 2750 backup
chmod 755 initdb
chmod 644 initdb/*
chmod 711 secrets .

if [ -n "$(sed -n 's/^IDP_SMTP_HOST=//p' .env)" ] && [ ! -s secrets/idp/smtp-password ]; then
	echo "still missing: secrets/idp/smtp-password, the password of the mail server" >&2
fi
if [ ! -s secrets/idp/backup.pub ]; then
	echo "still missing: secrets/idp/backup.pub, the public half of the backup key (docu/deployment.md, step 2)" >&2
	exit 1
fi
echo "folders and secrets are ready; go on with the next step of the guide"

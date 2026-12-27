#!/bin/sh
# Runs another version: update.sh name@sha256:…
# Nobody checks here whether the image is signed; scripts/release.mjs does, and calls this.
set -eu
cd "$(dirname "$0")"
case "$1" in
	*[!A-Za-z0-9@:/._-]*) echo "that is no image" >&2; exit 1 ;;
	*@sha256:*) ;;
	*) echo "name the image by its digest" >&2; exit 1 ;;
esac
docker pull "$1"
sed -i "s|^IDP_IMAGE=.*|IDP_IMAGE=$1|" .env
docker compose up -d --wait

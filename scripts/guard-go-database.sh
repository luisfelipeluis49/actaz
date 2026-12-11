#!/usr/bin/env sh
# Refuses a DATABASE_URL that names the owner's `actaz` database outside CI.
# It reads the shell environment only: the framework also reads .env, which
# this script never opens (use a private database, see docs/migration/go-dev.md).
set -eu

[ -n "${CI:-}" ] && exit 0
[ -n "${DATABASE_URL:-}" ] || exit 0

url=$(printf '%s' "$DATABASE_URL" | tr '[:upper:]' '[:lower:]')

# dbname=actaz in a key=value DSN or in the query string.
case "$url" in
*dbname=actaz | *dbname=actaz[\&\ \#]* | *\?dbname=actaz*) found=actaz ;;
esac

# The last path segment, without query, fragment or trailing slashes.
path="${url%%[\?#]*}"
path="${path%"${path##*[!/]}"}"
name="${path##*/}"

if [ "${found:-}" = actaz ] || [ "$name" = actaz ]; then
	echo "check-go: DATABASE_URL names the 'actaz' database, which belongs to the owner." >&2
	echo "Create a private one (createdb actaz_go_<n>) and point DATABASE_URL at it." >&2
	exit 1
fi

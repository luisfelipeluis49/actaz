#!/usr/bin/env sh
# Run: sh scripts/test_guard_go_database.sh
guard="$(dirname "$0")/guard-go-database.sh"
fail=0

check() { # want url [ci]
	CI="${3:-}" DATABASE_URL="$2" sh "$guard" >/dev/null 2>&1
	got=$?
	if [ "$got" != "$1" ]; then echo "FAIL: $2 (CI='${3:-}') exit $got, want $1"; fail=1; fi
}

for url in \
	'postgres://u@h/actaz' 'postgres://u@h/actaz/' 'postgres://u@h/actaz?host=/var/run/postgresql' \
	'postgres://u@h/actaz#frag' 'postgres://u@h/other/actaz' 'postgres://u@h/ACTAZ' \
	'host=h dbname=actaz user=u' 'postgres://u@h/?dbname=actaz' 'postgres://u@h/actaz//'; do
	check 1 "$url"
done
for url in 'postgres://u@h/actaz_wt_f2?host=/x' 'postgres://u@h/myactaz' 'host=h dbname=actaz_go_1' ''; do
	check 0 "$url"
done
check 0 'postgres://u@h/actaz' true
exit $fail

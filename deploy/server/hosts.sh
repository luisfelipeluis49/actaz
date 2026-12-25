#!/usr/bin/env bash
# The host names that Caddy serves with a certificate of its own (docs/deploy.md, "Proxy and hosts").
#
# hosts.sh add <host> [--www]    --www also answers www.<host> and sends its visitors to <host>
# hosts.sh remove <host>
# hosts.sh list
set -euo pipefail
# shellcheck source=deploy/server/lib.sh
source "$(dirname "$(readlink -f "$0")")/lib.sh"
SITES=/etc/caddy/actaz.d

check_host() {
  [[ $1 =~ ^([a-z0-9]([a-z0-9-]*[a-z0-9])?\.)+[a-z]([a-z0-9-]*[a-z0-9])$ && ${#1} -le 253 ]] ||
    die "$1 is no host name in lowercase, such as silvasouza.com.br (no https://, no path)"
  [[ $1 != www.* ]] || die "give the name without www. and add --www"
}

reload() {
  caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile > /dev/null 2>&1 || return 1
  systemctl reload caddy
}

add() {
  local host=${1:?} name file
  local names=("$host")
  check_host "$host"
  file=${SITES:?}/${host:?}.caddy
  [[ ${2:-} == "" || ${2:-} == --www ]] || die "unknown option $2"
  printf '%s {\n\timport actaz\n}\n' "$host" > "$file.new"
  if [[ ${2:-} == --www ]]; then
    names+=("www.$host")
    printf 'www.%s {\n\tredir https://%s{uri} permanent\n}\n' "$host" "$host" >> "$file.new"
  fi
  for name in "${names[@]}"; do
    getent hosts "$name" > /dev/null || warn "$name has no DNS address yet; the certificate comes only after it points here"
  done
  rm -f "${file:?}.old"
  [[ ! -e $file ]] || cp -p "$file" "$file.old"
  mv "$file.new" "$file"
  if ! reload; then
    rm -f "${SITES:?}/${host:?}.caddy"
    [[ ! -e $file.old ]] || mv "$file.old" "$file"
    die "Caddy refuses this host; nothing was changed. Look at: caddy validate --config /etc/caddy/Caddyfile"
  fi
  rm -f "${file:?}.old"
  say "Caddy serves ${names[*]} and gets the certificate by itself, usually within a minute"
}

remove() {
  local host=${1:?}
  check_host "$host"
  [[ -f $SITES/$host.caddy ]] || die "$host is not served"
  rm -f "${SITES:?}/${host:?}.caddy"
  reload
  say "$host is no longer served"
}

need_root
case ${1:-} in
  add) add "${2:?usage: actaz add-host <host> [--www]}" "${3:-}" ;;
  remove) remove "${2:?usage: actaz remove-host <host>}" ;;
  list) find "$SITES" -name '*.caddy' -printf '%f\n' | sed 's/\.caddy$//' | sort ;;
  *) die "usage: hosts.sh add <host> [--www] | remove <host> | list" ;;
esac

# shellcheck shell=bash
# Shared by the scripts of deploy/server. Source it; it runs nothing by itself.
# shellcheck disable=SC2034  # the scripts that source this file use these names
set -euo pipefail

SERVER_DIR=/opt/actaz/server        # these scripts, copied here by install.sh
RELEASES=/opt/actaz/releases
CURRENT=/opt/actaz/current          # link to the release in use
ENV_FILE=/etc/actaz/actaz.env
BACKUP_ENV=/etc/actaz/backup.env
DATA=/var/lib/actaz
STORAGE=$DATA/storage
CLOSED=$DATA/public/closed          # while this file exists, Caddy shows the maintenance page
HOLD=$DATA/hold                     # while this file exists, the worker and the scheduler do not start
DEPLOY_STATE=$DATA/deploy.state     # exists only while a deploy is not finished
LAST_DEPLOY=$DATA/last-deploy
DB=actaz
WEB_URL=http://127.0.0.1:8000

say() { echo "== $*"; }
warn() { echo "warning: $*" >&2; }
die() { echo "error: $*" >&2; exit 1; }
need_root() { [[ $EUID == 0 ]] || die "run this as root (sudo)"; }

# Argument: MB that must be free.
need_disk() {
  local free
  free=$(df -Pm "$DATA" | awk 'NR == 2 { print $4 }')
  ((free > ${1:?})) || die "only $free MB of disk are free; this needs $1 MB"
}

# One deploy, backup, restore or drill at a time.
take_lock() {
  exec 9> /run/actaz.lock
  flock -w "${1:?seconds}" 9 || die "another ActaZ deploy, backup or restore is running"
}

# The value of a variable in a file with NAME=value lines, without surrounding quotes.
env_value() {
  local line
  line=$(grep -E "^$1=" "$2" | tail -1) || return 0
  line=${line#*=}
  if [[ $line =~ ^\"(.*)\"$ || $line =~ ^\'(.*)\'$ ]]; then line=${BASH_REMATCH[1]}; fi
  printf '%s' "$line"
}

# Runs the program of a release as the services run it: same user, same environment file, same folder.
# Arguments: folder of the release, then the arguments of the program.
run_app() {
  local release=$1; shift
  # The description replaces the command line in the system log, which would hold names and e-mails.
  systemd-run --quiet --collect --wait --pipe --unit="actaz-run-$$-$RANDOM" --description="ActaZ command ${1:-serve}" \
    --uid=actaz --gid=actaz -p "EnvironmentFile=$ENV_FILE" -p "WorkingDirectory=$release" -p UMask=0027 \
    -p NoNewPrivileges=yes -p ProtectSystem=strict -p "ReadWritePaths=$STORAGE" -p PrivateTmp=yes \
    -- "$release/bin/app" "$@"
}

as_postgres() { (cd / && runuser -u postgres -- "$@"); }
as_actaz() { (cd / && runuser -u actaz -- "$@"); }
sql() { as_postgres psql -XqAt -v ON_ERROR_STOP=1 -d "$1" -c "$2"; }
db_exists() { [[ $(sql postgres "SELECT 1 FROM pg_database WHERE datname = '$1'") == 1 ]]; }

# An empty database that belongs to the role of the app. Only a superuser can create the extension `vector`.
# The ICU locale sorts Portuguese names correctly (Álvaro before Bruno) on every Linux.
create_db() {
  as_postgres psql -Xq -v ON_ERROR_STOP=1 -d postgres \
    -c "CREATE DATABASE $1 OWNER actaz TEMPLATE template0 ENCODING 'UTF8'
        LOCALE_PROVIDER icu ICU_LOCALE 'pt-BR' LOCALE 'C.UTF-8'" \
    -c "REVOKE CONNECT, TEMPORARY ON DATABASE $1 FROM PUBLIC" &&
    as_postgres psql -Xq -v ON_ERROR_STOP=1 -d "$1" \
      -c "CREATE EXTENSION vector" -c "CREATE EXTENSION pg_trgm" -c "CREATE EXTENSION unaccent"
}

drop_db() { sql postgres "DROP DATABASE IF EXISTS $1 WITH (FORCE)"; }

# Fills an empty database from a dump, as the role of the app. The extensions exist already.
load_dump() {
  local dump=$1 db=$2 list code=0
  list=$(mktemp) || return 1
  { pg_restore -l "$dump" | grep -v ' EXTENSION ' > "$list" && chmod 0644 "$list" &&
    as_actaz pg_restore --no-owner --no-privileges --exit-on-error -L "$list" -d "$db" < "$dump"; } || code=1
  rm -f "${list:?}"
  return "$code"
}

# Replaces the database by a dump. The one in use is touched only after the dump was read completely, and it stays under
# the name that is left in REPLACED_DB. Bash ignores `set -e` in a function that is called with `||`, so every step
# here has its own check.
restore_db() {
  local dump=$1 fresh=${DB}_incoming
  REPLACED_DB=""
  drop_db "$fresh" || return 1
  if ! create_db "$fresh" || ! load_dump "$dump" "$fresh"; then
    drop_db "$fresh"
    return 1
  fi
  if db_exists "$DB"; then
    REPLACED_DB=${DB}_replaced_$(date -u +%Y%m%d%H%M%S)
    sql postgres "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '$DB'" > /dev/null || return 1
    sql postgres "ALTER DATABASE $DB RENAME TO $REPLACED_DB" || return 1
  fi
  sql postgres "ALTER DATABASE $fresh RENAME TO $DB" && return 0
  [[ -z $REPLACED_DB ]] || sql postgres "ALTER DATABASE $REPLACED_DB RENAME TO $DB"
  return 1
}

close_site() { install -m 0644 /dev/null "$CLOSED"; }
open_site() { rm -f "${CLOSED:?}"; }

# Jobs may need time to finish, so the worker stops while visitors can still work.
stop_app() {
  touch "$HOLD"
  systemctl stop actaz-scheduler.service actaz-worker.service
  close_site
  systemctl stop actaz-web.service actaz-ssr.service
  # A command of an interrupted deploy, such as `migrate`, must not go on beside its undoing.
  systemctl stop 'actaz-run-*.service' 2> /dev/null || true
}

# Starts the web server and asks it for /up and for a real page of the host of APP_URL.
start_web() {
  local host code="" i
  host=$(env_value APP_URL "$ENV_FILE"); host=${host#https://}; host=${host%%/*}
  # Only these four: the failure of a backup must stay visible in `actaz status`.
  systemctl reset-failed actaz-{web,ssr,worker,scheduler}.service 2> /dev/null || true
  systemctl start actaz-ssr.service actaz-web.service || return 1
  for ((i = 0; i < 45; i++)); do
    code=$(curl -s -m 5 -o /dev/null -w '%{http_code}' "$WEB_URL/up") || true
    # Two new starts: the program ends by itself, so waiting longer does not help.
    [[ $code == 200 || $(systemctl show -P NRestarts actaz-web.service) -ge 2 ]] && break
    sleep 1
  done
  [[ $code == 200 ]] || { warn "/up did not answer 200; look at: journalctl -u actaz-web"; return 1; }
  code=$(curl -s -m 15 -o /dev/null -w '%{http_code}' -H "Host: $host" -H 'X-Forwarded-Proto: https' \
    "$WEB_URL/login") || true
  [[ $code == 200 ]] || { warn "the login page of $host answered ${code:-nothing}, not 200"; return 1; }
}

# Starts the worker and the scheduler and looks whether every process stays up.
start_rest() {
  local unit since=$SECONDS
  local units=(actaz-web.service actaz-worker.service actaz-scheduler.service)
  rm -f "${HOLD:?}"
  systemctl start actaz-worker.service actaz-scheduler.service || return 1
  while ((SECONDS - since < 8)); do sleep 1; done
  for unit in "${units[@]}"; do
    systemctl is-active --quiet "$unit" || { warn "$unit does not run"; return 1; }
    [[ $(systemctl show -P NRestarts "$unit") == 0 ]] || { warn "$unit started again by itself"; return 1; }
  done
  systemctl is-active --quiet actaz-ssr.service || warn "actaz-ssr does not run: pages work, but search engines see less"
}

use_release() {
  ln -sfn "$1" "$CURRENT.new"
  mv -T "$CURRENT.new" "$CURRENT"
}

current_release() { if [[ -L $CURRENT ]]; then readlink -f "$CURRENT"; fi; }

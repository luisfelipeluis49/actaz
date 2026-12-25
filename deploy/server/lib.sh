# shellcheck shell=bash
# Shared by the scripts of deploy/server. Source it; it runs nothing by itself.
# shellcheck disable=SC2034  # the scripts that source this file use these names
set -euo pipefail
# ssh brings the language of the person's own computer, which this server may not have.
export LC_ALL=C.UTF-8

SERVER_DIR=/opt/actaz/server        # these scripts, copied here by install.sh
RELEASES=/opt/actaz/releases
CURRENT=/opt/actaz/current          # link to the release in use
ENV_FILE=/etc/actaz/actaz.env
BACKUP_ENV=/etc/actaz/backup.env
DATA=/var/lib/actaz
STORAGE=$DATA/storage
# Exists while a deploy, a rollback or a restore is not finished. This one file closes the site (Caddyfile), keeps the
# worker and the scheduler off (systemd), makes backup, deploy and restart refuse, and holds what `actaz recover` needs.
# So they can never disagree, also after a power cut.
STATE=$DATA/public/closed
LAST_DEPLOY=$DATA/last-deploy
DB=actaz
WEB_URL=http://127.0.0.1:8000

# A message that nobody can receive must not stop the work.
say() { echo "== $*" || true; }
warn() { echo "warning: $*" >&2 || true; }
die() { echo "error: $*" >&2 || true; exit 1; }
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
  flock -w "${1:?seconds}" 9 || die "another deploy, backup, restore or system update is running; try again later"
}

# Writes the lines NAME=value as the new state. After a power cut the file is the old one or the new one, never half.
write_state() {
  printf '%s\n' "$@" > "$STATE.new"
  chmod 0644 "$STATE.new"
  sync "$STATE.new"
  mv -f "$STATE.new" "$STATE"
  sync "${STATE%/*}"
}

state() { env_value "$1" "$STATE"; }

# Changes one line of the state.
set_state() {
  local lines
  mapfile -t lines < <(grep -v "^${1%%=*}=" "$STATE")
  write_state "${lines[@]}" "$1"
}

# Opens the site: nothing is put back after this moment.
clear_state() {
  rm -f "${STATE:?}"
  sync "${STATE%/*}"
}

no_state() {
  [[ ! -e $STATE ]] || die "a $(state KIND) was interrupted; run: actaz recover"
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
    -p MemoryHigh=440M -p MemoryMax=512M \
    -- "$release/bin/app" "$@"
}

# A step of a deploy or a restore. Through cat, or the journal files the lines under another service.
app_step() { run_app "$@" 2>&1 | cat; }

# The names of the migrations that a release knows, whether they ran or not. The list also names those that only the
# database has, as "ran, not registered".
known_migrations() { run_app "$1" migrate:status | awk '!/not registered/ && $1 ~ /^[a-z0-9]+(_[a-z0-9]+)+$/ { print $1 }'; }

# The migrations in the first list that the second one does not have.
missing_from() { comm -23 <(sort <<< "$1") <(sort <<< "$2"); }

as_postgres() { (cd / && runuser -u postgres -- "$@"); }
as_actaz() { (cd / && runuser -u actaz -- "$@"); }
sql() { as_postgres psql -XqAt -v ON_ERROR_STOP=1 -d "$1" -c "$2"; }
# No answer is not a "no": the callers would go on without the database.
db_exists() {
  local found
  found=$(sql postgres "SELECT 1 FROM pg_database WHERE datname = '$1'") ||
    die "PostgreSQL does not answer; look at: journalctl -u 'postgresql*'"
  [[ $found == 1 ]]
}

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

# Replaces the database by a dump and keeps the one in use under the name $2. The database in use is touched only after
# the dump was read completely. Can run again after an interruption at any point, with the same name. Bash ignores
# `set -e` in a function that is called with `||`, so every step here has its own check.
restore_db() {
  local dump=$1 keep=$2 fresh=${DB}_incoming
  if db_exists "$keep"; then
    ! db_exists "$DB" || return 0
    # Interrupted between the two renames at the end.
    rename_db "$keep" "$DB" || return 1
  fi
  drop_db "$fresh" || return 1
  if ! create_db "$fresh" || ! load_dump "$dump" "$fresh"; then
    drop_db "$fresh"
    return 1
  fi
  if db_exists "$DB"; then rename_db "$DB" "$keep" || return 1; fi
  rename_db "$fresh" "$DB" && return 0
  ! db_exists "$keep" || rename_db "$keep" "$DB"
  return 1
}

rename_db() {
  sql postgres "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '$1'" > /dev/null &&
    sql postgres "ALTER DATABASE $1 RENAME TO $2"
}

# After a restore or a rollback that could not read its dump: the old data is still in use.
nothing_changed() {
  if ! db_exists "$DB" || db_exists "$(state OLD_DB)" || ! start_web; then
    die "$1. ActaZ stays closed; run again: actaz recover"
  fi
  clear_state
  start_rest || true
  die "$1. Nothing was changed"
}

# Puts the database and the files from before an unfinished restore or rollback back into their place.
put_back_data() {
  local db files
  db=$(state OLD_DB) files=$(state OLD_FILES)
  # From here on, `actaz recover` goes backwards too.
  set_state UNDO=1
  if [[ -n $db ]] && db_exists "$db"; then
    drop_db "$DB"
    rename_db "$db" "$DB"
  fi
  if [[ -n $files && -e $files ]]; then
    [[ ! -e $STORAGE/app ]] || mv "$STORAGE/app" "$(mktemp -d "$DATA/discarded-XXXXXX")"
    mv "$files" "$STORAGE/app"
  fi
  rm -rf "${DATA:?}"/discarded-*
}

# `actaz recover --undo`: everything as it was before the restore or the rollback.
undo_change() {
  local kind
  kind=$(state KIND)
  stop_workers
  stop_web
  put_back_data
  [[ -z $(state OLD_RELEASE) ]] || use_release "$(state OLD_RELEASE)"
  start_web || die "ActaZ does not start and stays closed; look at: journalctl -u 'actaz-*'"
  clear_state
  say "the $kind is undone; the data from before is in use again"
  start_rest
}

# The end of a rollback or a restore. The worker may send messages, so it starts only when nothing can be undone.
# $1: a command to run when ActaZ answers, before the site opens.
finish_change() {
  local code=0
  start_web ||
    die "ActaZ does not start and stays closed; look at: journalctl -u 'actaz-*'. Then finish with \`actaz recover\`,
or go back to the data from before with \`actaz recover --undo\`"
  "$1" || code=1
  rm -f "${LAST_DEPLOY:?}"
  clear_state
  start_rest || code=1
  return "$code"
}

# Jobs may need time to finish, so these stop while visitors can still work.
stop_workers() { systemctl stop actaz-scheduler.service actaz-worker.service; }

stop_web() {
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

# Starts the worker and the scheduler and looks whether they stay up. They may have sent messages by then, so a failure
# is a matter for a person: putting back the database would send them again.
start_rest() {
  local unit failed="" since=$SECONDS
  systemctl start actaz-worker.service actaz-scheduler.service || true
  while ((SECONDS - since < 8)); do sleep 1; done
  for unit in actaz-worker.service actaz-scheduler.service; do
    if ! systemctl is-active --quiet "$unit" || [[ $(systemctl show -P NRestarts "$unit") != 0 ]]; then
      failed+=" $unit"
    fi
  done
  systemctl is-active --quiet actaz-ssr.service || warn "actaz-ssr does not run: pages work, but search engines see less"
  [[ -n $failed ]] || return 0
  warn "ATTENTION: ActaZ is open for visitors, but this does not stay up:$failed"
  warn "E-mails, reminders and imports wait until it runs. Nothing was put back, because messages may have been sent."
  warn "Look at: journalctl -u actaz-worker -u actaz-scheduler. Then deploy a corrected release, or: actaz rollback"
  return 1
}

use_release() {
  ln -sfn "$1" "$CURRENT.new"
  mv -T "$CURRENT.new" "$CURRENT"
  sync "${CURRENT%/*}"
}

current_release() { if [[ -L $CURRENT ]]; then readlink -f "$CURRENT"; fi; }

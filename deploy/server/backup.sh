#!/usr/bin/env bash
# The encrypted backup in a bucket (docs/deploy.md, "Backups and restore"). Its settings come from /etc/actaz/backup.env
# through systemd, so start it with `actaz backup`, `actaz drill`, `actaz backups` or `actaz restore`.
#
# backup.sh init                    make the encrypted store in an empty bucket and turn on the timers (once)
# backup.sh run                     save the database and the files, then delete backups that are too old
# backup.sh list                    show the backups
# backup.sh drill                   read the newest backup into a scratch database and check it
# backup.sh restore <id|latest> --replace-everything
#                                   put a backup in place of the database and the files of this server
# backup.sh recover [--undo]        finish an interrupted restore, or go back to the data from before it
set -euo pipefail
# shellcheck source=deploy/server/lib.sh
source "$(dirname "$(readlink -f "$0")")/lib.sh"

WORK=$DATA/backup
DRILL=$DATA/drill
INCOMING=$DATA/restore
DRILL_DB=${DB}_drill
export RESTIC_CACHE_DIR=${RESTIC_CACHE_DIR:-/var/cache/actaz-restic}

check_settings() {
  local name
  for name in RESTIC_REPOSITORY RESTIC_PASSWORD AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY; do
    [[ -n ${!name:-} ]] || die "$name is missing in $BACKUP_ENV"
  done
  [[ $RESTIC_REPOSITORY == s3:https://* || $RESTIC_REPOSITORY == s3:http://* ]] ||
    die "RESTIC_REPOSITORY must be s3:https://<address>/<bucket>"
  [[ $RESTIC_REPOSITORY == s3:https://* ]] || warn "RESTIC_REPOSITORY is not https; use that only for a test"
  ((${#RESTIC_PASSWORD} >= 32)) || die "RESTIC_PASSWORD is too short"
  # Some stores have no regions; restic must not get an empty name then.
  [[ -n ${AWS_DEFAULT_REGION:-} ]] || unset AWS_DEFAULT_REGION
}

# Only now do the timers start: a new server must not add its empty database to the backups of the one before it.
turn_on_timers() {
  systemctl enable --quiet --now actaz-backup.timer actaz-drill.timer && return 0
  warn "ATTENTION: the backups are off, because their timers do not start. Look at: systemctl status actaz-backup.timer"
  return 1
}

init() {
  # Prepared, but without any backup: an earlier try stopped before the timers.
  if restic cat config --quiet > /dev/null 2>&1; then
    [[ $(restic snapshots --json | jq length) == 0 ]] ||
      die "the bucket holds backups already. When they are of a lost server: actaz backups, actaz restore"
  else
    restic init || die "the bucket was not prepared; check the settings in $BACKUP_ENV"
  fi
  turn_on_timers
  say "copy RESTIC_PASSWORD of $BACKUP_ENV to a safe place away from this server and from the bucket"
}

# The dump and the row counts come from the same snapshot of the database, while people go on working.
dump_database() {
  as_postgres psql -Xq -v ON_ERROR_STOP=1 -d "$DB" > /dev/null <<SQL
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SELECT pg_export_snapshot() AS snapshot \gset
\setenv SNAPSHOT :snapshot
\! pg_dump -Fc -Z0 --snapshot="\$SNAPSHOT" -f $WORK/dump/database.dump $DB
\if :SHELL_ERROR
  DO \$\$ BEGIN RAISE 'pg_dump failed'; END \$\$;
\endif
\pset format unaligned
\pset tuples_only on
\o $WORK/dump/migrations
SELECT migration FROM migrations ORDER BY 1;
\o $WORK/dump/row-counts
\i $SERVER_DIR/row-counts.sql
\o
COMMIT;
SQL
  pg_restore -l "$WORK/dump/database.dump" > /dev/null
  [[ -s $WORK/dump/row-counts ]]
}

# Deletes the data that no backup needs any more. It reads and writes much of the store, so not at every backup.
prune_once_a_day() {
  local stamp=$DATA/last-prune
  [[ -z $(find "$stamp" -mmin -1200 2> /dev/null) ]] || return 0
  restic prune --quiet
  touch "$stamp"
}

run() {
  local used need
  # Half of a restore must never become the newest backup, nor the empty database of a new server.
  no_state
  [[ -n $(current_release) ]] || die "deploy a release first"
  systemctl is-enabled --quiet actaz-backup.timer ||
    die "the backups are off. For an empty bucket: actaz backup-init. When it holds the backups of a lost server: actaz restore"
  rm -rf "${WORK:?}"
  # The dump is not compressed, so that restic sends only what changed. A full disk would stop PostgreSQL.
  need=$(($(sql postgres "SELECT pg_database_size('$DB')") * 2 / 1048576 + 512))
  need_disk "$need"
  install -d -m 0711 "$WORK"
  install -d -m 0700 -o postgres -g postgres "$WORK/dump"
  trap 'rm -rf "${WORK:?}"' EXIT
  say "dump the database"
  dump_database
  basename "$(current_release)" > "$WORK/dump/release"
  # The database first, then the files: a file that is newer than the dump does no harm, a missing one would.
  say "send the database and the files"
  restic unlock --quiet
  restic backup --quiet --host actaz --tag daily "$WORK/dump" "$STORAGE/app"
  restic forget --quiet --host actaz --tag daily --keep-within 2d \
    --keep-daily "${BACKUP_KEEP_DAILY:-30}" --keep-monthly "${BACKUP_KEEP_MONTHLY:-6}"
  prune_once_a_day
  find "$DATA/predeploy" -type f -mtime +30 -delete
  used=$(df -P "$DATA" | awk 'NR == 2 { print int($5) }')
  say "backup finished; ${used}% of the disk is used"
  if [[ -n ${HEARTBEAT_URL:-} ]]; then
    curl -fsS -m 20 --retry 3 -o /dev/null "$HEARTBEAT_URL" || warn "HEARTBEAT_URL did not answer"
  fi
  ((used < 85)) || die "the backup is good, but the disk is ${used}% full"
}

# Reads a backup into a new folder. Its size is checked first: a full disk would stop ActaZ.
fetch() {
  local id=${1:?} target=${2:?} need
  # What an interrupted try left there needs its space too.
  rm -rf "${target:?}"
  need=$(($(restic stats "$id" --json --mode restore-size | jq .total_size) * 2 / 1048576 + 512))
  need_disk "$need"
  install -d -m 0711 "$target"
  restic restore "$id" --quiet --target "$target"
  [[ -s $target$WORK/dump/database.dump ]] || die "the backup holds no database"
}

drill() {
  local release known code=0
  release=$(current_release)
  [[ -n $release ]] || die "there is no release in use"
  known=$(known_migrations "$release")
  [[ -n $known ]] || die "the release does not name its migrations"
  # Not a fault of the backup: it is only older than the last deploy.
  if [[ -n $(missing_from "$known" "$(restic dump latest "$WORK/dump/migrations")") ]]; then
    say "the newest backup is older than the last deploy; make a new one first"
    (run)
  fi
  trap 'rm -rf "${DRILL:?}"; drop_db "$DRILL_DB"' EXIT
  say "check the store, then read the newest backup"
  restic check --quiet --read-data-subset=10%
  fetch latest "$DRILL"
  drop_db "$DRILL_DB"
  create_db "$DRILL_DB"
  chown -R actaz:actaz "$DRILL"
  # Through cat, or the journal files these lines under the other service and nobody finds the reason of a failure.
  systemd-run --quiet --collect --wait --pipe --uid=actaz --gid=actaz -p "EnvironmentFile=$ENV_FILE" \
    -p "WorkingDirectory=$release" -p MemoryMax=400M --description="ActaZ restore drill" \
    -E "DUMP_FILE=$DRILL$WORK/dump/database.dump" -E "COUNTS_FILE=$DRILL$WORK/dump/row-counts" \
    -E "VAULT_DIR=$DRILL$STORAGE/app/private/vault" -E "APP_BIN=$release/bin/app" \
    -E TARGET_READY=1 -E ALLOW_EMPTY_VAULT=1 \
    -- bash "$release/scripts/restore-drill.sh" "postgres://actaz@localhost/$DB?host=/var/run/postgresql" "$DRILL_DB" 2>&1 |
    cat || code=$?
  ((code == 0)) || die "the drill failed: do not trust the newest backup before the reason is known"
  say "write this result into docs/ops/restore-drills.md"
}

# Everything that can be checked while ActaZ still runs.
check_backup() {
  local release=$1 unknown
  unknown=$(missing_from "$(cat "$INCOMING$WORK/dump/migrations")" "$(known_migrations "$release")")
  [[ -z $unknown ]] ||
    die "the release on this server is older than the backup, which was made with $(cat "$INCOMING$WORK/dump/release").
Deploy that release or a newer one first. It does not know: $(head -3 <<< "$unknown" | tr '\n' ' ')"
}

restore() {
  local id=${1:?usage: actaz restore <id|latest> --replace-everything} release stamp full
  [[ ${2:-} == --replace-everything ]] ||
    die "this replaces the database and the files of this server. If you are sure: actaz restore $id --replace-everything"
  release=$(current_release)
  [[ -n $release ]] || die "deploy a release first, the one of the backup or a newer one"
  if [[ -e $STATE ]]; then
    [[ $(state KIND) == restore && -z $(state UNDO) ]] || no_state
    # `latest` means the one that was interrupted: the same command again finishes it.
    if [[ $id == latest || $(state ID) == "$id"* ]]; then
      finish_restore
      return
    fi
  fi
  full=$(restic snapshots "$id" --json | jq -r '.[0].id // empty')
  [[ -n $full ]] || die "there is no backup $id; see: actaz backups"
  trap 'rm -rf "${INCOMING:?}"' EXIT
  say "read the backup ${full:0:8}"
  fetch "$full" "$INCOMING"
  check_backup "$release"
  say "it was made with $(cat "$INCOMING$WORK/dump/release"); this server runs $(basename "$release")"
  # Another backup instead of the interrupted one: ActaZ is off, and the data from before the first try is the one to keep.
  if [[ -e $STATE ]]; then
    stop_workers
    stop_web
    put_back_data
  fi
  stamp=$(date -u +%Y%m%d%H%M%S)
  write_state KIND=restore "ID=$full" "OLD_DB=${DB}_replaced_$stamp" "OLD_FILES=$DATA/replaced-files-$stamp"
  finish_restore
}

# Can run again after an interruption at any point: what is done already stays done.
finish_restore() {
  local release old_db old_files code=0
  release=$(current_release) old_db=$(state OLD_DB) old_files=$(state OLD_FILES)
  # The copy that was read is not encrypted, so it goes in every case.
  trap 'rm -rf "${INCOMING:?}"' EXIT
  stop_workers
  stop_web
  if [[ $(state LOADED) != 1 ]]; then
    if [[ ! -s $INCOMING$WORK/dump/database.dump || $(state ID) != "${full:-}" ]]; then
      say "read the backup $(state ID)"
      fetch "$(state ID)" "$INCOMING"
    fi
    restore_db "$INCOMING$WORK/dump/database.dump" "$old_db" || nothing_changed "the dump could not be read"
    swap_files "$old_files"
    set_state LOADED=1
  fi
  if ! app_step "$release" migrate --force || ! app_step "$release" db:seed --force; then
    die "the restored database could not be migrated, so ActaZ stays closed. Try again with \`actaz recover\`, or go back
to the data from before with \`actaz recover --undo\`"
  fi
  finish_change turn_on_timers || code=1
  say "restored. The data from before is kept in the database $old_db"
  say "and in $old_files. Delete both when nobody needs them (docs/deploy.md, \"Restore\")"
  return "$code"
}

# The old files are kept, not deleted. The new ones are complete and on the disk before they get their place.
swap_files() {
  local old=${1:?}
  if [[ ! -e $old && -e $STORAGE/app ]]; then mv "$STORAGE/app" "$old"; fi
  # From an interrupted try, or made by ActaZ after a restart of the server. The people's files are in $old already.
  if [[ -e $STORAGE/app ]]; then mv "$STORAGE/app" "$(mktemp -d "$DATA/discarded-XXXXXX")"; fi
  chown -R actaz:actaz "$INCOMING$STORAGE/app"
  sync -f "$INCOMING"
  mv "$INCOMING$STORAGE/app" "$STORAGE/app"
  sync "$STORAGE" "$DATA"
  rm -rf "${DATA:?}"/discarded-*
}

recover() {
  if [[ ${1:-} == --undo || -n $(state UNDO) ]]; then
    trap 'rm -rf "${INCOMING:?}"' EXIT
    undo_change
  else
    finish_restore
  fi
}

need_root
cd /
check_settings
case ${1:-} in
  init) init ;;
  list) restic snapshots --compact ;;
  run) take_lock 3600; run ;;
  drill) take_lock 3600; drill ;;
  restore) take_lock 600; restore "${@:2}" ;;
  recover) take_lock 600; recover "${2:-}" ;;
  *) die "usage: backup.sh init | run | list | drill | restore <id|latest> --replace-everything" ;;
esac

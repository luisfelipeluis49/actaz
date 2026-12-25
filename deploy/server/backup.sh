#!/usr/bin/env bash
# The encrypted backup in a bucket (docs/deploy.md, "Backups and restore"). Its settings come from /etc/actaz/backup.env
# through systemd, so start it with `actaz backup`, `actaz drill`, `actaz backups` or `actaz restore`.
#
# backup.sh init                    make the encrypted store in an empty bucket (once)
# backup.sh run                     save the database and the files, then delete backups that are too old
# backup.sh list                    show the backups
# backup.sh drill                   read the newest backup into a scratch database and check it
# backup.sh restore <id|latest> --replace-everything
#                                   put a backup in place of the database and the files of this server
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

init() {
  restic init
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
\o $WORK/dump/row-counts
\i $SERVER_DIR/row-counts.sql
\o
COMMIT;
SQL
  pg_restore -l "$WORK/dump/database.dump" > /dev/null
  [[ -s $WORK/dump/row-counts ]]
}

run() {
  local used need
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
  restic forget --quiet --host actaz --tag daily --prune \
    --keep-daily "${BACKUP_KEEP_DAILY:-30}" --keep-monthly "${BACKUP_KEEP_MONTHLY:-6}"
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
  need=$(($(restic stats "$id" --json --mode restore-size | jq .total_size) * 2 / 1048576 + 512))
  need_disk "$need"
  rm -rf "${target:?}"
  install -d -m 0711 "$target"
  restic restore "$id" --quiet --target "$target"
  [[ -s $target$WORK/dump/database.dump ]] || die "the backup holds no database"
}

drill() {
  local release code=0
  release=$(current_release)
  [[ -n $release ]] || die "there is no release in use"
  trap 'rm -rf "${DRILL:?}"; drop_db "$DRILL_DB"' EXIT
  say "check the store, then read the newest backup"
  restic check --quiet --read-data-subset=10%
  fetch latest "$DRILL"
  drop_db "$DRILL_DB"
  create_db "$DRILL_DB"
  chown -R actaz:actaz "$DRILL"
  # Through cat, or the journal files these lines under the other service and nobody finds the reason of a failure.
  systemd-run --quiet --collect --wait --pipe --uid=actaz --gid=actaz -p "EnvironmentFile=$ENV_FILE" \
    -p "WorkingDirectory=$release" --description="ActaZ restore drill" \
    -E "DUMP_FILE=$DRILL$WORK/dump/database.dump" -E "COUNTS_FILE=$DRILL$WORK/dump/row-counts" \
    -E "VAULT_DIR=$DRILL$STORAGE/app/private/vault" -E "APP_BIN=$release/bin/app" \
    -E TARGET_READY=1 -E ALLOW_EMPTY_VAULT=1 \
    -- bash "$release/scripts/restore-drill.sh" "postgres://actaz@localhost/$DB?host=/var/run/postgresql" "$DRILL_DB" 2>&1 |
    cat || code=$?
  ((code == 0)) || die "the drill failed: do not trust the newest backup before the reason is known"
  say "write this result into docs/ops/restore-drills.md"
}

restore() {
  local id=${1:?usage: actaz restore <id|latest> --replace-everything} release old
  [[ ${2:-} == --replace-everything ]] ||
    die "this replaces the database and the files of this server. If you are sure: actaz restore $id --replace-everything"
  release=$(current_release)
  [[ -n $release ]] || die "deploy a release first, the one of the backup or a newer one"
  [[ ! -e $DEPLOY_STATE ]] || die "the last deploy was interrupted; run: actaz recover"
  trap 'rm -rf "${INCOMING:?}"' EXIT
  say "read the backup"
  fetch "$id" "$INCOMING"
  say "the backup was made with $(cat "$INCOMING$WORK/dump/release"); this server runs $(basename "$release")"
  stop_app
  restore_db "$INCOMING$WORK/dump/database.dump" ||
    die "the dump could not be read; the old data is unchanged. ActaZ is stopped: actaz restart"
  # The old files are kept, not deleted.
  old=$DATA/replaced-files-$(date -u +%Y%m%d%H%M%S)
  # Missing only when an earlier restore was interrupted just here.
  [[ ! -e $STORAGE/app ]] || mv "$STORAGE/app" "$old"
  mv "$INCOMING$STORAGE/app" "$STORAGE/app"
  chown -R actaz:actaz "$STORAGE/app"
  run_app "$release" migrate --force
  run_app "$release" db:seed --force
  if ! start_web || ! start_rest; then
    die "ActaZ does not start and stays closed; look at: journalctl -u 'actaz-*'"
  fi
  open_site
  rm -f "${LAST_DEPLOY:?}"
  say "restored. The data that was here before is kept in the database $REPLACED_DB and in $old; delete both when nobody"
  say "needs them (docs/deploy.md, \"Restore\")"
}

need_root
cd /
check_settings
case ${1:-} in
  init) init ;;
  list) restic snapshots --compact ;;
  run) take_lock 3600; run ;;
  drill) take_lock 3600; drill ;;
  restore) take_lock 10; restore "${@:2}" ;;
  *) die "usage: backup.sh init | run | list | drill | restore <id|latest> --replace-everything" ;;
esac

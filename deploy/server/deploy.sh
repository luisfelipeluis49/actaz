#!/usr/bin/env bash
# Puts a release into use, or goes back to the one before it (docs/deploy.md, "Deploy").
#
# deploy.sh deploy <archive.tar.zst>    needs <archive.tar.zst>.sha256 beside it
# deploy.sh rollback [--lose-data]      back to the release before the last deploy
# deploy.sh recover [--undo]            undo an interrupted deploy, or finish an interrupted rollback (or undo it)
#
# Migrations only go forward and may drop columns that the old release reads. So a failed deploy puts back the database
# too. No visitor can write anything before the new release has passed its checks, so nothing is lost. The worker starts
# only after that moment: once it has sent a message, going back would send it again.
set -euo pipefail
# shellcheck source=deploy/server/lib.sh
source "$(dirname "$(readlink -f "$0")")/lib.sh"

DUMPS=$DATA/predeploy
incoming="" workers_stopped=""

# The names of the migrations that ran; nothing before the first deploy.
applied_migrations() {
  [[ $(sql "$DB" "SELECT to_regclass('public.migrations') IS NOT NULL") == t ]] || return 0
  sql "$DB" "SELECT migration FROM migrations"
}

migration_count() { applied_migrations | wc -l; }

# An old release on a newer database could read columns that are gone.
check_age() {
  local unknown
  unknown=$(missing_from "$(applied_migrations)" "$(known_migrations "$NEW")")
  [[ -z $unknown ]] ||
    die "this release is older than the database; to go back, use: actaz rollback. It does not know: $(head -3 <<< "$unknown" | tr '\n' ' ')"
}

# Only plain files and folders below one folder `actaz-<version>/`: no links, no `..`, no absolute paths.
check_archive() {
  local archive=$1 expected actual listing top
  [[ -f $archive ]] || die "$archive does not exist"
  [[ -f $archive.sha256 ]] || die "$archive.sha256 is missing: copy both files of the release"
  read -r expected _ < "$archive.sha256"
  [[ $expected =~ ^[0-9a-f]{64}$ ]] || die "$archive.sha256 holds no SHA-256 sum"
  read -r actual _ < <(sha256sum "$archive")
  [[ $expected == "$actual" ]] || die "the SHA-256 sum of $archive is wrong: copy it again"
  listing=$(tar --zstd -tvf "$archive") || die "$archive is no readable release"
  if grep -qvE '^[-d]' <<< "$listing"; then die "$archive holds links or special files"; fi
  listing=$(tar --zstd -tf "$archive")
  top=${listing%%/*}
  [[ $top =~ ^actaz-[0-9A-Za-z][0-9A-Za-z._-]+$ ]] || die "$archive holds no folder actaz-<version>"
  if grep -qvE "^$top/" <<< "$listing" || grep -qE '(^|/)\.\.(/|$)' <<< "$listing"; then
    die "$archive holds files outside $top/"
  fi
  VERSION=${top#actaz-}
}

unpack() {
  local archive=$1 dir
  incoming=$(mktemp -d "$RELEASES/.incoming-XXXXXX")
  tar --zstd -xf "$archive" -C "$incoming" --no-same-owner --no-same-permissions
  dir=$incoming/actaz-$VERSION
  (cd "$dir" && sha256sum --quiet --strict -c SHA256SUMS) || die "a file of the release is damaged"
  (cd "$dir" && diff <(find . -type f ! -name SHA256SUMS | sort) <(cut -c67- SHA256SUMS | sort)) > /dev/null ||
    die "the release holds files that SHA256SUMS does not list"
  [[ $(env_value arch "$dir/RELEASE") == "$(uname -m)" ]] || die "the release is for another processor"
  chmod -R u=rwX,go=rX "$dir"
  [[ ! -e $dir/storage ]] || die "the release must not bring a storage folder"
  ln -s "$STORAGE" "$dir/storage"
  NEW=$RELEASES/$VERSION
  [[ $(current_release) != "$NEW" ]] || die "release $VERSION is already in use"
  # Left from an earlier try of the same release.
  [[ ! -e $NEW ]] || mv "$NEW" "$incoming/earlier"
  mv "$dir" "$NEW"
  sync -f "$NEW"
  rm -rf "${incoming:?}"
  incoming=""
}

check_disk() {
  local need
  need=$(($(sql postgres "SELECT pg_database_size('$DB')") * 3 / 1048576 + 512))
  need_disk "$need"
}

# Runs only while a deploy is not accepted: puts back the database and the release from before.
undo() {
  local previous dump
  previous=$(state PREVIOUS) dump=$(state DUMP)
  say "undo: back to ${previous:-the state before the first release}"
  stop_workers
  stop_web
  if [[ -n $dump ]]; then
    [[ -n $(state OLD_DB) ]] || set_state "OLD_DB=${DB}_failed_$(date -u +%Y%m%d%H%M%S)"
    restore_db "$dump" "$(state OLD_DB)" ||
      die "the database could not be put back. ActaZ stays closed. The dump is $dump; run: actaz recover"
    drop_db "$(state OLD_DB)"
  fi
  if [[ -z $previous ]]; then
    rm -f "${CURRENT:?}"
    clear_state
    say "undone; there was no release before, so ActaZ stays off"
    return
  fi
  use_release "$previous"
  start_web ||
    die "the release before does not start either. ActaZ stays closed; look at: journalctl -u 'actaz-*', then: actaz recover"
  clear_state
  say "undone; ${previous##*/} is in use again with the data from before the deploy"
  start_rest
}

on_exit() {
  local code=$?
  trap - EXIT
  [[ -z $incoming ]] || rm -rf "${incoming:?}"
  if [[ $(systemctl is-system-running || true) == stopping ]]; then
    warn "the server is shutting down. If ActaZ is closed afterwards, run: actaz recover"
    code=1
  elif [[ -e $STATE ]]; then
    warn "the deploy failed"
    undo
    code=1
  elif [[ -n $workers_stopped ]]; then
    systemctl start actaz-worker.service actaz-scheduler.service
  fi
  exit "$code"
}

# Deletes all but the newest entries of a folder. The release in use, the one before it and its dump always stay.
keep_newest() {
  local folder=${1:?} count=${2:?} keep entry
  keep=" $(current_release) $(env_value PREVIOUS "$LAST_DEPLOY") $(env_value DUMP "$LAST_DEPLOY") "
  while read -r entry; do
    [[ $keep == *" $folder/$entry "* ]] || rm -rf "${folder:?}/${entry:?}"
  done < <(find "$folder" -mindepth 1 -maxdepth 1 -printf '%T@ %f\n' | sort -rn | tail -n "+$((count + 1))" | cut -d' ' -f2-)
}

save_database() {
  local dump
  dump=$DUMPS/$(date -u +%Y%m%d%H%M%S)-before-$VERSION.dump
  say "save the database to $dump"
  as_postgres pg_dump -Fc "$DB" > "$dump"
  pg_restore -l "$dump" > /dev/null
  # From the next line on, undoing depends on this file.
  sync "$dump" "$DUMPS"
  set_state "DUMP=$dump"
}

deploy() {
  local archive=${1:?usage: actaz deploy <archive.tar.zst>} previous before after code=0
  no_state
  trap on_exit EXIT
  say "check $archive"
  check_archive "$archive"
  check_disk
  unpack "$archive"
  # The old release still serves: a wrong environment or a program that cannot run here stops the deploy without harm.
  "$SERVER_DIR/actaz" check-env 2>&1 | cat
  run_app "$NEW" route:list > /dev/null || die "the program of the new release does not run on this server"
  check_age
  previous=$(current_release)

  say "stop ActaZ (a job that runs may need up to 5 minutes)"
  workers_stopped=1
  stop_workers
  write_state KIND=deploy "PREVIOUS=$previous" "NEW=$NEW"
  stop_web
  before=$(migration_count)
  save_database

  say "migrate and seed"
  app_step "$NEW" migrate --force
  app_step "$NEW" db:seed --force
  use_release "$NEW"
  say "start $VERSION and check it"
  start_web

  after=$(migration_count)
  set_state "MIGRATED=$((after - before))"
  # The acceptance: this one step opens the site, ends the state, and keeps its content for a rollback.
  mv "$STATE" "$LAST_DEPLOY"
  sync "${STATE%/*}" "$DATA"
  workers_stopped=""
  say "release $VERSION is in use"
  start_rest || code=1
  keep_newest "$RELEASES" 3
  keep_newest "$DUMPS" 3
  diff -rq "$NEW/deploy/server" "$SERVER_DIR" > /dev/null ||
    say "this release has other server files; run: sudo $NEW/deploy/server/install.sh"
  return "$code"
}

# After visitors have worked with the new release. Without new migrations only the program changes back.
rollback() {
  local previous migrated dump old_db=""
  if [[ -e $STATE && $(state KIND) == rollback && -z $(state UNDO) ]]; then
    finish_rollback
    return
  fi
  no_state
  [[ -f $LAST_DEPLOY ]] || die "there is no earlier deploy"
  previous=$(env_value PREVIOUS "$LAST_DEPLOY") dump=$(env_value DUMP "$LAST_DEPLOY")
  migrated=$(env_value MIGRATED "$LAST_DEPLOY")
  [[ -n $previous && -d $previous ]] || die "there is no release before this one"
  # Dumps are deleted after 30 days.
  [[ $migrated == 0 || -s $dump ]] || die "the dump of the last deploy is gone, so there is no way back; nothing was changed"
  if [[ $migrated != 0 && ${1:-} != --lose-data ]]; then
    die "the last deploy changed the database, and ${previous##*/} cannot use it. \`actaz rollback --lose-data\` puts back
the database of $(date -u -r "$dump" '+%d/%m/%Y %H:%M UTC'): everything entered since then disappears from ActaZ, and
messages that waited at that time can be sent again. A new release that corrects the error is almost always better."
  fi
  if [[ $migrated != 0 ]]; then
    check_disk
    old_db=${DB}_replaced_$(date -u +%Y%m%d%H%M%S)
  fi
  write_state KIND=rollback "PREVIOUS=$previous" "DUMP=$dump" "OLD_DB=$old_db" "OLD_RELEASE=$(current_release)"
  finish_rollback
}

# Can run again after an interruption at any point.
finish_rollback() {
  local previous old_db code=0
  previous=$(state PREVIOUS) old_db=$(state OLD_DB)
  stop_workers
  stop_web
  if [[ -n $old_db ]]; then
    restore_db "$(state DUMP)" "$old_db" || nothing_changed "the dump could not be read"
  fi
  use_release "$previous"
  finish_change true || code=1
  say "${previous##*/} is in use again"
  [[ -z $old_db ]] ||
    say "the database that was in use is kept as $old_db. When nobody needs it: sudo -u postgres dropdb $old_db"
  return "$code"
}

recover() {
  [[ -e $STATE ]] || die "nothing was interrupted"
  if [[ $(state KIND) == deploy ]]; then
    undo
  elif [[ ${1:-} == --undo || -n $(state UNDO) ]]; then
    undo_change
  else
    finish_rollback
  fi
}

need_root
cd /
take_lock 600
case ${1:-} in
  deploy) deploy "${2:-}" ;;
  rollback) rollback "${2:-}" ;;
  recover) recover "${2:-}" ;;
  *) die "usage: deploy.sh deploy <archive> | rollback [--lose-data] | recover [--undo]" ;;
esac

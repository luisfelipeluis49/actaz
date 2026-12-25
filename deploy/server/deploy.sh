#!/usr/bin/env bash
# Puts a release into use, or goes back to the one before it (docs/deploy.md, "Deploy").
#
# deploy.sh deploy <archive.tar.zst>    needs <archive.tar.zst>.sha256 beside it
# deploy.sh rollback [--lose-data]      back to the release before the last deploy
# deploy.sh recover                     undo a deploy that was interrupted, for example by a power cut
#
# Migrations only go forward and may drop columns that the old release reads. So a failed deploy puts back the database
# too. No visitor can write anything before the new release has passed its checks, so nothing is lost.
set -euo pipefail
# shellcheck source=deploy/server/lib.sh
source "$(dirname "$(readlink -f "$0")")/lib.sh"

DUMPS=$DATA/predeploy
incoming=""

save_state() {
  printf 'PREVIOUS=%s\nNEW=%s\nDUMP=%s\n' "$1" "$2" "$3" > "$DEPLOY_STATE.tmp"
  mv "$DEPLOY_STATE.tmp" "$DEPLOY_STATE"
}

migration_count() {
  [[ $(sql "$DB" "SELECT to_regclass('public.migrations') IS NOT NULL") == t ]] || { echo 0; return; }
  sql "$DB" "SELECT count(*) FROM migrations"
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
  rm -rf "${incoming:?}"
  incoming=""
}

check_disk() {
  local need
  need=$(($(sql postgres "SELECT pg_database_size('$DB')") * 3 / 1048576 + 512))
  need_disk "$need"
}

# Runs only while a deploy is not finished: puts back the database and the release from before.
undo() {
  local previous dump
  trap '' INT TERM HUP
  previous=$(env_value PREVIOUS "$DEPLOY_STATE") dump=$(env_value DUMP "$DEPLOY_STATE")
  say "undo: back to ${previous:-the state before the first release}"
  stop_app
  if [[ -n $dump ]]; then
    restore_db "$dump" ||
      die "the database could not be put back. ActaZ stays closed. The dump is $dump; run: actaz recover"
    [[ -z $REPLACED_DB ]] || drop_db "$REPLACED_DB"
  fi
  if [[ -z $previous ]]; then
    rm -f "${CURRENT:?}" "${DEPLOY_STATE:?}"
    say "undone; there was no release before, so ActaZ stays off"
    return
  fi
  use_release "$previous"
  if ! start_web || ! start_rest; then
    die "the release before does not start either. ActaZ stays closed; look at: journalctl -u 'actaz-*'"
  fi
  open_site
  rm -f "${DEPLOY_STATE:?}"
  say "undone; ${previous##*/} is in use again with the data from before the deploy"
}

on_exit() {
  local code=$?
  trap - EXIT
  [[ -z $incoming ]] || rm -rf "${incoming:?}"
  if [[ -e $DEPLOY_STATE ]]; then
    warn "the deploy failed"
    undo
    code=1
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

deploy() {
  local archive=${1:?usage: actaz deploy <archive.tar.zst>} previous before dump
  [[ ! -e $DEPLOY_STATE ]] || die "the last deploy was interrupted; run: actaz recover"
  trap on_exit EXIT
  trap 'exit 1' INT TERM HUP
  say "check $archive"
  check_archive "$archive"
  check_disk
  unpack "$archive"
  # The old release still serves: a wrong environment or a program that cannot run here stops the deploy without harm.
  "$SERVER_DIR/actaz" check-env
  run_app "$NEW" route:list > /dev/null || die "the program of the new release does not run on this server"
  previous=$(current_release)

  say "stop ActaZ (a job that runs may need up to 5 minutes)"
  save_state "$previous" "$NEW" ""
  stop_app
  before=$(migration_count)
  dump=$DUMPS/$(date -u +%Y%m%d%H%M%S)-before-$VERSION.dump
  say "save the database to $dump"
  as_postgres pg_dump -Fc "$DB" > "$dump"
  pg_restore -l "$dump" > /dev/null
  save_state "$previous" "$NEW" "$dump"

  say "migrate and seed"
  run_app "$NEW" migrate --force
  run_app "$NEW" db:seed --force
  use_release "$NEW"
  say "start $VERSION and check it"
  start_web
  start_rest

  printf 'PREVIOUS=%s\nDUMP=%s\nMIGRATED=%s\n' "$previous" "$dump" "$(($(migration_count) - before))" > "$LAST_DEPLOY"
  rm -f "${DEPLOY_STATE:?}"
  open_site
  say "release $VERSION is in use"
  keep_newest "$RELEASES" 3
  keep_newest "$DUMPS" 3
  diff -rq "$NEW/deploy/server" "$SERVER_DIR" > /dev/null ||
    say "this release has other server files; run: sudo $NEW/deploy/server/install.sh"
}

# After visitors have worked with the new release. Without new migrations only the program changes back.
rollback() {
  local previous migrated dump
  [[ ! -e $DEPLOY_STATE ]] || die "the last deploy was interrupted; run: actaz recover"
  [[ -f $LAST_DEPLOY ]] || die "there is no earlier deploy"
  previous=$(env_value PREVIOUS "$LAST_DEPLOY") dump=$(env_value DUMP "$LAST_DEPLOY")
  migrated=$(env_value MIGRATED "$LAST_DEPLOY")
  [[ -n $previous && -d $previous ]] || die "there is no release before this one"
  # Dumps are deleted after 30 days.
  [[ $migrated == 0 || -s $dump ]] || die "the dump of the last deploy is gone, so there is no way back; nothing was changed"
  if [[ $migrated != 0 && ${1:-} != --lose-data ]]; then
    die "the last deploy changed the database, and ${previous##*/} cannot use it. \`actaz rollback --lose-data\` puts back
the database of $(date -u -r "$dump" '+%d/%m/%Y %H:%M UTC'): everything entered since then disappears from ActaZ. A new
release that corrects the error is almost always better."
  fi
  stop_app
  if [[ $migrated != 0 ]]; then
    restore_db "$dump" || die "the dump could not be read; the database is unchanged. ActaZ is stopped: actaz restart"
    say "the database that was in use is kept as $REPLACED_DB. When nobody needs it: sudo -u postgres dropdb $REPLACED_DB"
  fi
  rm -f "${LAST_DEPLOY:?}"
  use_release "$previous"
  if ! start_web || ! start_rest; then
    die "${previous##*/} does not start. ActaZ stays closed; look at: journalctl -u 'actaz-*'"
  fi
  open_site
  say "${previous##*/} is in use again"
}

need_root
# The path of the archive counts from the folder of the caller.
[[ ${1:-} != deploy || -z ${2:-} ]] || set -- deploy "$(readlink -m "$2")"
cd /
take_lock 600
case ${1:-} in
  deploy) deploy "${2:-}" ;;
  rollback) shift; rollback "$@" ;;
  recover)
    [[ -e $DEPLOY_STATE ]] || die "no deploy was interrupted"
    undo
    ;;
  *) die "usage: deploy.sh deploy <archive> | rollback [--lose-data] | recover" ;;
esac

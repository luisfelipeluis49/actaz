#!/usr/bin/env bash
# Restore drill (#227, docs/deploy.md "Backups and restore"): dump a source database, restore it into a
# scratch database, and run smoke checks. Holds no secrets: the connection comes from the source URL
# argument (libpq URI, e.g. postgres://user@localhost/actaz_wt_3?host=/var/run/postgresql) and
# the application key from the environment.
#
# Usage:  APP_KEY=base64:... APP_BIN=path/to/app VAULT_DIR=storage/app/private/vault \
#           scripts/restore-drill.sh <source-url> <target-db>
# The target must not exist yet. It is dropped after a successful drill unless KEEP_TARGET=1.
set -euo pipefail

source_url=${1:?usage: restore-drill.sh <source-url> <target-db>}
target_db=${2:?usage: restore-drill.sh <source-url> <target-db>}
app_bin=${APP_BIN:-./target/debug/app}
vault_dir=${VAULT_DIR:-storage/app/private/vault}

die() { echo "restore-drill: $*" >&2; exit 1; }

# Swap the database name in a libpq URI, keeping host, user and query string.
url_for() {
  local base=${source_url%%\?*} query=""
  [[ $source_url == *\?* ]] && query="?${source_url#*\?}"
  echo "${base%/*}/$1$query"
}

source_db=${source_url%%\?*}; source_db=${source_db##*/}
[[ $target_db == actaz ]] && die "refusing to use the actaz database as the restore target"
[[ $target_db == "$source_db" ]] && die "target must differ from the source database"
[[ $target_db =~ ^[a-z0-9_]+$ ]] || die "target name must match [a-z0-9_]+"

target_url=$(url_for "$target_db")
admin_url=$(url_for template1)
exists=$(psql "$admin_url" -Atc "SELECT 1 FROM pg_database WHERE datname = '$target_db'")
[[ -z $exists ]] || die "target database $target_db already exists; drop it first"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
total_start=$SECONDS

echo "== dump $source_db"
start=$SECONDS
pg_dump -Fc --no-owner "$source_url" -f "$work/source.dump"
dump_s=$((SECONDS - start))

echo "== restore into $target_db"
start=$SECONDS
# A non-superuser cannot restore extension entries: template1 carries pgvector, and the other
# extensions are trusted ones, so create them first and skip the dump's extension entries.
psql "$admin_url" -qc "CREATE DATABASE \"$target_db\" TEMPLATE template1"
psql "$source_url" -Atc "SELECT extname FROM pg_extension WHERE extname <> 'plpgsql'" |
  while read -r ext; do psql "$target_url" -qc "CREATE EXTENSION IF NOT EXISTS \"$ext\""; done
pg_restore -l "$work/source.dump" | grep -v ' EXTENSION ' > "$work/restore.list"
pg_restore --no-owner --exit-on-error -L "$work/restore.list" --dbname "$target_url" "$work/source.dump"
restore_s=$((SECONDS - start))

row_counts() {
  psql "$1" -Atc "SELECT table_name, (xpath('/row/c/text()',
      query_to_xml(format('SELECT count(*) AS c FROM %I', table_name), false, true, '')))[1]::text
    FROM information_schema.tables WHERE table_schema = 'public' AND table_type = 'BASE TABLE'
    ORDER BY 1"
}

echo "== smoke 1: row counts match in every public table"
row_counts "$source_url" > "$work/source.counts"
row_counts "$target_url" > "$work/target.counts"
diff "$work/source.counts" "$work/target.counts" || die "row counts differ"
echo "ok: $(wc -l < "$work/target.counts") tables"

echo "== smoke 2: no pending migrations"
status=$(DATABASE_URL=$target_url "$app_bin" migrate:status)
grep -qi pending <<< "$status" && die "pending migrations on the restored database"
echo "ok"

echo "== smoke 3: a Vault object decrypts with the restored data and the key material"
row=$(psql "$target_url" -AtF '|' -c "SELECT firm_id, id, storage_path, data_key_encrypted, sha256, size_bytes
  FROM vault_documents WHERE erased_at IS NULL ORDER BY id LIMIT 1")
[[ -n $row ]] || die "no Vault document in the source; upload one before the drill"
: "${APP_KEY:?set APP_KEY to the key material that sealed the source}"
VAULT_ROW=$row VAULT_DIR=$vault_dir python3 -I - <<'PY' || die "Vault object did not decrypt"
import base64, hashlib, os, struct
from cryptography.hazmat.primitives.ciphers.aead import AESGCM

firm_id, doc_id, path, wrapped, sha256, size = os.environ["VAULT_ROW"].split("|")
app_key = os.environ["APP_KEY"]
key = base64.b64decode(app_key.removeprefix("base64:")) if app_key.startswith("base64:") else app_key.encode()

def aad(purpose):  # mirrors associated_data() in src/services/vault.rs (ADR 0047)
    return b"actaz-vault\0\x01" + struct.pack(">qq", int(firm_id), int(doc_id)) + struct.pack(">H", len(purpose)) + purpose

def open_envelope(k, purpose, blob):  # ACTAZVLT | version | 12-byte nonce | ciphertext+tag
    assert blob[:8] == b"ACTAZVLT" and blob[8] == 1
    return AESGCM(k).decrypt(blob[9:21], blob[21:], aad(purpose))

wrap_key = hashlib.sha256(b"actaz.vault.app-key.v1\0" + key).digest()
data_key = open_envelope(wrap_key, b"wrapped-key", base64.b64decode(wrapped.removeprefix("v1:")))
with open(os.path.join(os.environ["VAULT_DIR"], path), "rb") as f:
    plain = open_envelope(data_key, b"content", f.read())
assert len(plain) == int(size) and hashlib.sha256(plain).hexdigest() == sha256
print(f"ok: document {doc_id} decrypted, {len(plain)} bytes, sha256 matches")
PY

echo "== smoke 4: no row links to a record of another firm"
leaks=$(psql "$target_url" -Atc "SELECT
    (SELECT count(*) FROM vault_documents d JOIN legal_cases c ON c.id = d.legal_case_id WHERE c.firm_id <> d.firm_id)
  + (SELECT count(*) FROM vault_documents d JOIN contacts c ON c.id = d.contact_id WHERE c.firm_id <> d.firm_id)
  + (SELECT count(*) FROM deadlines d JOIN legal_cases c ON c.id = d.legal_case_id WHERE c.firm_id <> d.firm_id)")
[[ $leaks == 0 ]] || die "$leaks cross-firm links found"
echo "ok: 0 cross-firm links"

if [[ ${KEEP_TARGET:-0} != 1 ]]; then
  psql "$admin_url" -qc "DROP DATABASE \"$target_db\""
fi
echo "== drill passed: dump ${dump_s}s, restore ${restore_s}s, total $((SECONDS - total_start))s"

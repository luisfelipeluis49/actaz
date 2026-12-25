#!/usr/bin/env bash
# Packs a release for `actaz deploy`. The workflow server-release.yml runs it after the builds; it compiles nothing.
#
# package.sh <program> <node> <folder for the archive>
set -euo pipefail
program=${1:?usage: package.sh <program> <node> <output folder>}
node=${2:?usage: package.sh <program> <node> <output folder>}
output=$(readlink -f "${3:?usage: package.sh <program> <node> <output folder>}")
cd "$(dirname "$(readlink -f "$0")")/../.."

for needed in public/build/manifest.json bootstrap/ssr/app.js; do
  [[ -s $needed ]] || { echo "error: $needed is missing; build the frontend first" >&2; exit 1; }
done
if [[ -e public/hot ]]; then echo "error: public/hot belongs to a development server" >&2; exit 1; fi
# The server has no node_modules, so the bundle must bring its packages.
if grep -rqE "^import .* from ['\"](react|@inertiajs/)" bootstrap/ssr --include='*.js'; then
  echo "error: bootstrap/ssr needs node_modules; build it with deploy/server/ssr.vite.config.ts" >&2
  exit 1
fi
if ! grep -qF 'host = "127.0.0.1"' bootstrap/ssr/app.js || grep -rqF '"0.0.0.0"' bootstrap/ssr --include='*.js'; then
  echo "error: bootstrap/ssr would listen on every address; look at deploy/server/ssr.vite.config.ts" >&2
  exit 1
fi

commit=$(git rev-parse HEAD)
version=${RELEASE_VERSION:-$(date -u +%Y%m%d.%H%M%S)-${commit:0:7}}
work=$(mktemp -d)
trap 'rm -rf "${work:?}"' EXIT
root=$work/actaz-$version
mkdir -p "$root"/{bin,bootstrap,resources,scripts,deploy}
install -m 0755 "$program" "$root/bin/app"
install -m 0755 "$node" "$root/bin/node"
cp -R public "$root/public"
cp -R bootstrap/ssr "$root/bootstrap/ssr"
cp -R resources/views "$root/resources/views"
# The messages of the framework in Portuguese are read from disk (#519).
cp -R lang "$root/lang"
cp -R deploy/server "$root/deploy/server"
cp scripts/restore-drill.sh "$root/scripts/"
printf 'version=%s\ncommit=%s\narch=%s\n' "$version" "$commit" "$(uname -m)" > "$root/RELEASE"
(cd "$root" && find . -type f -print0 | sort -z | xargs -0 sha256sum) > "$work/SHA256SUMS"
mv "$work/SHA256SUMS" "$root/"

archive=$output/actaz-$version.tar.zst
tar -C "$work" --owner=0 --group=0 --numeric-owner --sort=name -cf - "actaz-$version" | zstd -q -T0 -10 -f -o "$archive"
(cd "$output" && sha256sum "$(basename "$archive")" > "$(basename "$archive").sha256")
echo "$archive"

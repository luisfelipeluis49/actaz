#!/usr/bin/env bash
# Rebuilds the AVIF photos in public/images/marketing/ from the originals.
#
#   scripts/build-marketing-photos.sh <work-dir> [hero-original.jpg]
#
# Unsplash photos (IDs match THIRD_PARTY_NOTICES) are downloaded into <work-dir> at 2400px and
# encoded at two widths. The hero is the ActaZ-owned 1344x756 artwork (docs/design/website.md);
# pass its path to rebuild hero-themis-*.avif. Needs curl and ImageMagick with AVIF support.
set -euo pipefail

WORK=${1:?usage: build-marketing-photos.sh <work-dir> [hero-original.jpg]}
HERO=${2:-}
OUT="$(cd "$(dirname "$0")/.." && pwd)/public/images/marketing"
QUALITY=62
mkdir -p "$WORK"

PHOTOS="
books photo-1479142506502-19b3a3b7ff33
contract photo-1521791055366-0d553872125f
courthouse photo-1436450412740-6b988f486c6b
desk-women photo-1551836022-d5d88e9218df
finance photo-1554224155-6726b3ff858f
gavel photo-1575505586569-646b2ca898fc
highfive photo-1600880292203-757bb62b4baf
library photo-1505664194779-8beaceb93744
meeting photo-1542744173-8e7e53415bb0
paulista photo-1543059080-f9b1272213d5
phone photo-1563986768609-322da13575f3
portrait photo-1573497019940-1c28c88b4f3e
signing photo-1450101499163-c8848c66ca85
sp-panorama photo-1554168848-228452c09d60
themis-bronze photo-1589829545856-d10d557cf95f
"

encode() { # <source> <name> <width>
    convert -limit memory 512MiB "$1" -resize "$3x" -strip -quality "$QUALITY" "$OUT/$2-$3.avif"
}

while read -r name id; do
    [ -n "$name" ] || continue
    src="$WORK/$name.jpg"
    [ -s "$src" ] || curl -fsS -m 90 -o "$src" "https://images.unsplash.com/$id?w=2400&q=90&fm=jpg&fit=max"
    encode "$src" "$name" 800
    encode "$src" "$name" 1600
done <<<"$PHOTOS"

if [ -n "$HERO" ]; then
    encode "$HERO" hero-themis 960
    # The artwork is 1344px wide: 1920 is a Lanczos upscale, softened by the hero scrim.
    convert -limit memory 512MiB "$HERO" -filter Lanczos -resize 1920x -unsharp 0x0.6+0.5+0 -strip \
        -quality "$QUALITY" "$OUT/hero-themis-1920.avif"
fi

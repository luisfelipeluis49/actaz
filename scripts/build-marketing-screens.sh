#!/usr/bin/env bash
# Rebuilds the product screens in public/images/marketing/screen-* from ERP captures.
#
#   scripts/build-marketing-screens.sh <source-dir>
#
# <source-dir> holds the 2x JPEG captures of the fictional firm "Escritório Modelo"
# (docs/design/website.md, "Product screens"). The captures are not in the repository.
#
# Each row below is one picture: a crop of one capture, written as AVIF at half and full width.
# Rows ending in "-cel" are the phone crops (<source media>), so they need no WebP fallback.
# The other rows also get a WebP fallback at full width. Sizes here must match
# resources/js/components/marketing/screens.ts (tests/marketing-site.test.mjs checks them).
# Needs ImageMagick with AVIF and WebP support.
set -euo pipefail

SRC=${1:?usage: build-marketing-screens.sh <source-dir>}
OUT="$(cd "$(dirname "$0")/.." && pwd)/public/images/marketing"
QUALITY=${QUALITY:-55}
# Pictures are built here first, so a missing capture or a failed encode leaves the committed ones alone.
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT

# name | capture | capture size | crop (WxH+X+Y) | AVIF quality, if not the default
SCREENS="
inicio           inicio                  2880x1800 2880x1800+0+0
calculo          publicacao-calculo      2880x1800 1432x1320+691+394
calculo-cel      publicacao-calculo      2880x1800 660x1196+1411+520
funil            funil                   2880x1800 1410x1250+702+156
funil-cel        funil                   2880x1800 940x910+702+476
fluxo            fluxo-de-caixa-m        2240x1520 1494x890+699+484
fluxo-cel        fluxo-de-caixa-m        2240x1520 1040x648+1120+614
plano            assistente-plano        2880x1800 876x834+1978+144
resposta         assistente-conversa-2   2880x1800 1222x942+1589+754
documentos       documentos              2880x1800 2100x846+716+518
documentos-cel   documentos              2880x1800 720x300+716+518
peticao          peticionamento          2880x1800 1074x682+1766+770
portal           portal-processo         2880x1800 1740x1146+570+264
portal-celular   portal-processo-cel     780x1688  780x1688+0+0
integracoes      integracoes-m           2240x1520 1500x1098+696+398
integracoes-cel  integracoes-m           2240x1520 704x512+745+986
audiencias       audiencias              2880x1800 1200x1048+696+488
audiencias-cel   audiencias              2880x1800 650x1048+696+488
trabalhista      processo-trabalhista-2-m 2240x1520 1500x1084+696+160
trabalhista-cel  processo-trabalhista-2-m 2240x1520 830x420+700+820
tributario       processo-tributario-m   2240x1520 1500x1006+696+160
tributario-cel   processo-tributario-m   2240x1520 962x420+698+742
clausulas        clausulas               2880x1800 1648x600+702+138
clausulas-cel    clausulas-cel           840x1800  792x744+24+197
sigilo           sigilo                  2880x1800 2148x1406+690+324 48
sigilo-cel       sigilo                  2880x1800 1050x786+1778+674
"

encode() { # <source> <crop> <width> <target> [quality]
    convert -limit memory 512MiB -limit map 1GiB "$1" -crop "$2" +repage \
        -resize "$3x" -strip -quality "${5:-$QUALITY}" "$4"
}

check_size() { # <source> <expected size>
    local actual
    [ -s "$1" ] || { echo "missing capture: $1" >&2; exit 1; }
    actual=$(identify -format '%wx%h' "$1")
    [ "$actual" = "$2" ] || { echo "$1 is $actual, expected $2: review its crops" >&2; exit 1; }
}

build() { # <name> <capture> <capture size> <crop> [quality]
    local source="$SRC/$2.jpg" width=${4%%x*}
    check_size "$source" "$3"
    encode "$source" "$4" $((width / 2)) "$STAGE/screen-$1-$((width / 2)).avif" "${5:-}"
    encode "$source" "$4" "$width" "$STAGE/screen-$1-$width.avif" "${5:-}"
    case $1 in
        *-cel) ;;
        *) encode "$source" "$4" "$width" "$STAGE/screen-$1.webp" ;;
    esac
}

while read -r name capture size crop quality; do
    [ -n "$name" ] || continue
    build "$name" "$capture" "$size" "$crop" "$quality"
done <<<"$SCREENS"
rm -f "$OUT"/screen-*.avif "$OUT"/screen-*.webp
mv "$STAGE"/screen-* "$OUT"/
du -cb "$OUT"/screen-* | tail -1

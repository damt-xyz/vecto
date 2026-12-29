#!/usr/bin/env bash
# Traces every picture of this repository and the procedural samples, one drawing each.
# CI runs it on every system and compares the folders: the drawings must be the same byte for byte.
# No PDFs: .NET packs them with another zlib on every system, so equal drawings give unequal files.
#   tools/ci/drawings.sh <vecto> <empty output folder>
set -euo pipefail
vecto=$1
out=$2
cd "$(dirname "$0")/../.."
mkdir -p "$out/samples"
"$vecto" samples "$out/samples" > /dev/null
git ls-files -- '*.png' '*.jpg' '*.webp' | grep -v '^assets/msix/' > "$out/pictures.txt"
while read -r picture; do
  "$vecto" trace "$picture" -o "$out/${picture//\//_}.svg" --check > /dev/null
done < "$out/pictures.txt"
for sample in crisp blended transparent; do
  "$vecto" trace "$out/samples/$sample.png" -o "$out/$sample.svg" --check > /dev/null
done
"$vecto" trace "$out/samples/cad.png" -o "$out/cad.dxf" --style lineart > /dev/null
"$vecto" trace assets/readme/app.png -o "$out/photo.svg" --style photo --detail high > /dev/null
rm -r "$out/samples"
echo "$(ls "$out" | wc -l) files in $out"

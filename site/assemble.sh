#!/usr/bin/env bash
# The Pages site's folder: site/ plus the README's pictures, which stay where the README reads them.
# Usage: site/assemble.sh <out-dir>
set -euo pipefail
out=$1
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/.." && pwd)
rm -rf "$out"
mkdir -p "$out/img"
for f in index.html style.css app.js; do cp "$here/$f" "$out/$f"; done
for f in hero.jpg footer.jpg title-light.svg title-dark.svg signature-light.svg signature-dark.svg \
    plate-arches.jpg plate-spiral.jpg plate-swirl.jpg; do
    cp "$root/docs/readme/$f" "$out/img/$f"
done
touch "$out/.nojekyll"

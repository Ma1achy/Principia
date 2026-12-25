#!/usr/bin/env bash
# The modules the app reads at run time, out of all `cargo xtask build-kernel` wrote: the base survey and each pair's own,
# in the folders the app looks for them in (`engine::quadtree::gpu::Modules::read`).
# Usage: kernel.sh <spirv-dir> <out-dir>
set -euo pipefail
from=$1 out=$2
mkdir -p "$out"
cp "$from/survey.wgsl" "$out/"
(cd "$from" && find variants -name survey.wgsl -not -path 'variants/stripped/*') | while read -r f; do
    mkdir -p "$out/$(dirname "$f")"
    cp "$from/$f" "$out/$f"
done
test -s "$out/variants/none/rk4/survey.wgsl"

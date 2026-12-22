#!/usr/bin/env bash
# Prints the cache keys of lavapipe's compiled shaders for the job NAME, as step outputs:
#   prefix=  what a restore matches: the job, Mesa's version and the CPU. The CPU must be the same: see below.
#   key=     the prefix and a hash of the folder's file names, which name their contents: the same shaders, the same key.
#   empty=   whether the folder holds no shader.
set -euo pipefail
dir="${MESA_SHADERS_DIR:-$HOME/.cache/mesa_shader_cache}"
cpuinfo="${CPUINFO:-/proc/cpuinfo}"
hash() { sha256sum | cut -c1-16; }

mesa="$(dpkg-query -W -f='${Version}' mesa-vulkan-drivers)"
# The whole CPU, its model and every flag. Don't narrow it to the features Mesa's file names hold: Mesa compiles for
# LLVM's host CPU (`getHostCPUName`), which the names leave out, so a folder from another model is read back and its code
# stops on an instruction this one lacks (SIGILL).
kind="$(grep -E '^(vendor_id|cpu family|model|model name|stepping|flags)[[:space:]]*:' "$cpuinfo" | sort -u)"
echo "$kind" | grep -v '^flags' >&2
cpu="$({ echo "$kind"; grep -c '^processor' "$cpuinfo"; } | hash)"
# A cache key can't hold a comma.
name="$(tr -cs 'A-Za-z0-9\n' - <<<"${NAME:?}")"
prefix="mesa-shaders-$name-$mesa-$cpu-"
mkdir -p "$dir"
echo "prefix=$prefix"
shaders="$(cd "$dir" && find . -type f -path './??/*' ! -name '*.tmp' | LC_ALL=C sort)"
echo "key=$prefix$(hash <<<"$shaders")"
[ -n "$shaders" ] && echo "empty=false" || echo "empty=true"

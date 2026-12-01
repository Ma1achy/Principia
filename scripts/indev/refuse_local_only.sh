#!/usr/bin/env bash
# Refuses (exit 1) a folder that holds a file only the owner may keep locally: atlas-params.json anywhere, or any path
# under docs/incoming/_local/. Run on the checkout before a build, and on each archive's staged folder before it is
# packed, so such a file can never ship in an indev download. In a git checkout the tracked files are checked too, so a
# file the working tree hides is still caught.
# Usage: refuse_local_only.sh <folder>
set -euo pipefail
dir=${1:?usage: refuse_local_only.sh <folder>}
found=$(
    {
        find "$dir" \( -name .git -o -name target \) -prune -o \( -iname 'atlas-params.json' -o -path '*/docs/incoming/_local' -o -path '*/docs/incoming/_local/*' \) -print
        if git -C "$dir" rev-parse --show-toplevel >/dev/null 2>&1; then
            git -C "$dir" ls-files | grep -Ei '(^|/)atlas-params\.json$|(^|/)docs/incoming/_local(/|$)' || true
        fi
    } | sort -u
)
if [ -n "$found" ]; then
    echo "refused: $dir holds files that are kept local and never published:" >&2
    echo "$found" >&2
    exit 1
fi

#!/usr/bin/env bash
# One indev archive: the app and the CLI, the GPU survey's modules, README-indev.txt and THIRD-PARTY-NOTICES.
# Usage: package.sh <platform> <exe-suffix> <archive-ext> <tag> <sha> <date> <repo> <notices-file> <kernel-dir> <out-dir>
# The release binaries are read from target/release. Prints the archive's path.
set -euo pipefail
platform=$1 exe=$2 ext=$3 tag=$4 sha=$5 date=$6 repo=$7 notices=$8 kernel=$9
out=$(mkdir -p "${10}" && cd "${10}" && pwd)

name="principia-${tag}-${platform}"
stage="$(mktemp -d)/$name"
mkdir -p "$stage"
# The app's binary is `gui`; the archive names it for what it is.
cp "target/release/gui$exe" "$stage/principia$exe"
cp "target/release/prin$exe" "$stage/prin$exe"
cp "$notices" "$stage/THIRD-PARTY-NOTICES"
# Where the app looks for them (`engine::quadtree::gpu::module_dir`).
cp -R "$kernel" "$stage/kernel"

case "$platform" in
    macos-arm64)
        run="Open a terminal in this folder and run ./principia"
        extra="Opening it on a Mac
-------------------
This build is not signed or notarised, so macOS blocks it the first time. Either:
  - right-click (or Control-click) the file 'principia' in Finder, choose Open, and confirm; or
  - in Terminal, from this folder, run:  xattr -dr com.apple.quarantine .
    and then:  ./principia
"
        ;;
    linux-x86_64)
        run="Open a terminal in this folder and run ./principia (it needs a Vulkan driver)"
        extra=""
        ;;
    windows-x86_64)
        run="Double-click principia.exe"
        extra="If Windows SmartScreen warns that the app is unrecognised, choose More info, then Run anyway: this build is
not signed.
"
        ;;
esac

cat > "$stage/README-indev.txt" <<README
Principia, indev build ${tag}
$(printf '=%.0s' $(seq 1 $((22 + ${#tag}))))

What this is: a build of Principia's main branch from ${date:0:4}-${date:4:2}-${date:6:2}, made automatically. It is unfinished and unsigned, for
trying out and giving feedback, not for results you rely on.

Commit: ${sha}
  https://github.com/${repo}/commit/${sha}

In this folder
  principia${exe}  the app
  prin${exe}       the command-line tool
  kernel  what the app runs on the GPU: keep it beside the app, or it computes on the CPU
  THIRD-PARTY-NOTICES  the licences of the open-source crates in these programs

To run: ${run}

${extra}
Known gaps:  https://github.com/${repo}/blob/${sha}/plan/KNOWN.md

Give feedback (it takes a minute; the build is filled in for you):
  https://github.com/${repo}/issues/new?template=feedback.yml&build=${tag}
README

# Nothing kept local may ship: the staged folder is checked, and so is the checkout it was built from.
bash "$(dirname "$0")/refuse_local_only.sh" "$stage"
bash "$(dirname "$0")/refuse_local_only.sh" .

cd "$(dirname "$stage")"
if [ "$ext" = zip ]; then
    archive="$out/$name.zip"
    rm -f "$archive"
    # 7-Zip is on the hosted Windows image; PowerShell is the way out where it is not.
    if command -v 7z >/dev/null; then
        7z a -tzip -bso0 "$archive" "$name"
    else
        powershell -NoProfile -Command "Compress-Archive -Path '$name' -DestinationPath '$(cygpath -w "$archive")'"
    fi
else
    archive="$out/$name.tar.gz"
    tar -czf "$archive" "$name"
fi
echo "$archive"

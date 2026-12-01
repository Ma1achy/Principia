#!/usr/bin/env bash
# THIRD-PARTY-NOTICES for the crates an indev build bundles: cargo-about over the app's and the CLI's dependencies as
# Cargo.lock pins them, every crate's licence text included. `cargo about` is a pinned install (indev.yml).
# Two runs, not `--workspace`, which would also list what only the validation crates use.
# Usage: scripts/indev/notices.sh <out-file>
set -euo pipefail
out="$1"
cfg=.github/indev
: > "$out"
for crate in gui prin; do
    case "$crate" in
        gui) what="the Principia app" ;;
        prin) what="the prin command-line tool" ;;
    esac
    printf '\n################################################################################\n# Bundled in %s\n################################################################################\n\n' "$what" >> "$out"
    cargo about generate --locked --fail --config "$cfg/about.toml" -m "crates/$crate/Cargo.toml" "$cfg/about.hbs" >> "$out"
done

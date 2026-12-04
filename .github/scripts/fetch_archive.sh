#!/usr/bin/env bash
# Fetches the run's test archive (a GitHub artifact: a stored zip around tests.tar.zst) into $DEST and checks its
# SHA-256 against the build job's. Needs GH_TOKEN (actions: read), GITHUB_REPOSITORY, ARCHIVE_NAME and ARCHIVE_SHA256.
#
# A download that fails here stalls: the transfer stops and never ends, rather than running slowly. So curl aborts after
# SPEED_TIME seconds under SPEED_LIMIT bytes/s, and the next try resumes the same file (`-C -`) from the signed URL's
# fresh answer. Don't restart from zero: the bytes already fetched are good, and a restart pays for them again. Don't
# reuse the signed URL: it expires, so each try asks for a new one.
set -euo pipefail

api="${GITHUB_API_URL:-https://api.github.com}/repos/${GITHUB_REPOSITORY}"
dest="${DEST:-${RUNNER_TEMP:-/tmp}/archive}"
tries="${TRIES:-8}"
pause="${PAUSE:-5}"
mkdir -p "$dest"
zip="$dest/artifact.zip"
rm -f "$zip"

fail() {
  echo "::error::the test archive '${ARCHIVE_NAME}' was not fetched: $1" >&2
  exit 1
}

# The newest unexpired artifact of this name: a re-run that builds again replaces the one it names.
found="$(curl -fsS -H "Authorization: Bearer ${GH_TOKEN}" -H 'Accept: application/vnd.github+json' \
  "$api/actions/artifacts?name=${ARCHIVE_NAME}&per_page=100")" || fail 'the artifact list was refused'
id="$(jq -r '[.artifacts[] | select(.expired | not)][0].id // empty' <<<"$found")"
size="$(jq -r '[.artifacts[] | select(.expired | not)][0].size_in_bytes // empty' <<<"$found")"
[ -n "$id" ] && [ -n "$size" ] || fail 'no such artifact'

for try in $(seq 1 "$tries"); do
  # The API answers with a redirect to the signed URL; the token goes to the API alone, never to the storage host.
  url="$(curl -sS -o /dev/null -w '%{redirect_url}' -H "Authorization: Bearer ${GH_TOKEN}" \
    "$api/actions/artifacts/$id/zip" || true)"
  if [ -n "$url" ]; then
    curl -fsS -C - --connect-timeout 30 --speed-limit "${SPEED_LIMIT:-5000000}" --speed-time "${SPEED_TIME:-30}" \
      -o "$zip" "$url" || echo "try $try: curl ended early (exit $?)" >&2
  else
    echo "try $try: no download URL" >&2
  fi
  # The length decides, not curl's exit status: a finished file makes the server's answer to the resume a refusal.
  [ -f "$zip" ] && [ "$(wc -c <"$zip")" -eq "$size" ] && break
  sleep "$pause"
done
[ -f "$zip" ] && [ "$(wc -c <"$zip")" -eq "$size" ] || fail "$tries tries, none completed"

unzip -p "$zip" tests.tar.zst >"$dest/tests.tar.zst" || fail 'tests.tar.zst is not in the zip'
rm -f "$zip"
echo "${ARCHIVE_SHA256}  $dest/tests.tar.zst" | sha256sum -c - || fail 'its SHA-256 is not the build job'"'"'s'

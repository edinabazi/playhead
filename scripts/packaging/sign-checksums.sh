#!/usr/bin/env bash
# Signs the SHA256SUMS in a folder of release files, as SHA256SUMS.minisig next to it. The list
# holds the hash of every file, so its signature vouches for all of them.
#
#   sign-checksums.sh <dir> <version> [public key file]
#
# The key is an Ed25519 one (`minisign -G -E`), which every version of minisign can check.
# Reads it from MINISIGN_SECRET_KEY and its password from MINISIGN_PASSWORD. Stops if the
# signature doesn't match the public key people check it with.
set -euo pipefail

dir="${1:?usage: sign-checksums.sh <dir> <version> [public key file]}"
version="${2:?usage: sign-checksums.sh <dir> <version> [public key file]}"
public_key="${3:-$(dirname "${BASH_SOURCE[0]}")/minisign.pub}"
: "${MINISIGN_SECRET_KEY:?is not set}" "${MINISIGN_PASSWORD:?is not set}"

umask 077
key="$(mktemp)"
trap 'rm -f "$key"' EXIT
printf '%s\n' "$MINISIGN_SECRET_KEY" > "$key"

rm -f "$dir/SHA256SUMS.minisig"
# The comment is signed too, so an older release's list can't pass for this one.
printf '%s\n' "$MINISIGN_PASSWORD" |
  minisign -S -s "$key" -m "$dir/SHA256SUMS" -x "$dir/SHA256SUMS.minisig" -t "Playhead $version"
chmod 644 "$dir/SHA256SUMS.minisig"
minisign -V -p "$public_key" -m "$dir/SHA256SUMS" -x "$dir/SHA256SUMS.minisig"

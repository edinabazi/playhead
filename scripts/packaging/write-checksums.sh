#!/usr/bin/env bash
# Writes SHA256SUMS into a folder of release files, in the format `sha256sum --check` reads.
#
#   write-checksums.sh <dir> [published]
#
# `published` lists the files already on the release in the same format. A run that rebuilds only
# some platforms replaces only their files, so the others keep their line from there.
set -euo pipefail

dir="${1:?usage: write-checksums.sh <dir> [published]}"
published="${2:-/dev/null}"

hash_files() {
  if command -v sha256sum > /dev/null; then sha256sum -- "$@"; else shasum -a 256 -- "$@"; fi
}

sums="$(mktemp)"
trap 'rm -f "$sums"' EXIT
rm -f "$dir/SHA256SUMS" "$dir/SHA256SUMS.minisig"
(cd "$dir" && hash_files *) > "$sums"
awk -v built="$sums" '
  BEGIN { while ((getline line < built) > 0) { split(line, part, "  "); seen[part[2]] = 1; print line } }
  { split($0, part, "  ") }
  part[2] !~ /^SHA256SUMS(\.minisig)?$/ && !(part[2] in seen)
' "$published" | LC_ALL=C sort -k 2 > "$dir/SHA256SUMS"
cat "$dir/SHA256SUMS"

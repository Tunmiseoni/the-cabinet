#!/bin/bash
# release-notes — print one version's section of docs/CHANGELOG.md.
#
#   scripts/release-notes.sh           the version in src-tauri/tauri.conf.json
#   scripts/release-notes.sh v2.0.1    that version (a leading v is ignored)
#
# Fails when the changelog has no section for the version, or the section is empty.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="${1:-}"
if [ -z "$VERSION" ]; then
  VERSION="$(sed -n 's/^  "version": "\(.*\)",$/\1/p' src-tauri/tauri.conf.json | head -n1)"
fi
VERSION="${VERSION#v}"
if [ -z "$VERSION" ]; then
  echo "could not read the version from src-tauri/tauri.conf.json" >&2
  exit 1
fi

NOTES="$(awk -v v="$VERSION" '
  /^## / { if (found) exit; found = ($2 == v) ; next }
  found { print }
' docs/CHANGELOG.md | sed -e '/./,$!d' | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}')"

if [ -z "$NOTES" ]; then
  echo "docs/CHANGELOG.md has no notes for $VERSION; add a \"## $VERSION\" section" >&2
  exit 1
fi
printf '%s\n' "$NOTES"

#!/bin/sh
# Print the CHANGELOG.md section for a version, as its GitHub release notes. Fails when the
# section is missing or empty, so a release cannot go out without notes.
set -eu
version=${1:?usage: scripts/release-notes.sh <version>}
notes=$(awk -v heading="## $version" '
  $0 == heading { found = 1; next }
  found && /^## / { exit }
  found { print }
' "$(dirname "$0")/../CHANGELOG.md")
if ! printf '%s' "$notes" | grep -q '[^[:space:]]'; then
  echo "CHANGELOG.md has no notes under '## $version'" >&2
  exit 1
fi
printf '%s\n' "$notes"

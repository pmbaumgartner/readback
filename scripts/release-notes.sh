#!/bin/sh
# Print just the selected product's changelog section.
set -eu
product=${1:?expected terminal or desktop}
version=${2:?expected version}
case $product in
  terminal) file=packages/cli/CHANGELOG.md ;;
  desktop) file=packages/gui/CHANGELOG.md ;;
  *) exit 2 ;;
esac
notes=$(awk -v heading="## $version" '
  $0 == heading { found = 1; next }
  found && /^## / { exit }
  found { print }
' "$(dirname "$0")/../$file")
if ! printf '%s' "$notes" | grep -q '[^[:space:]]'; then
  echo "$file has no notes under '## $version'" >&2
  exit 1
fi
printf '%s\n' "$notes"

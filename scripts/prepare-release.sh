#!/bin/sh
# Both dry runs and tag builds use the same product metadata and installer.
set -eu
case $GITHUB_EVENT_NAME in
  push) PRODUCT=${GITHUB_REF_NAME%%-v*} ;;
  workflow_dispatch) : "${PRODUCT:?select a product}" ;;
  *) exit 2 ;;
esac
case $PRODUCT in
  terminal) package=readback-cli ;;
  desktop) package=readback-gui ;;
  *) exit 2 ;;
esac
version=$(cargo metadata --locked --no-deps --format-version 1 |
  jq -er --arg name "$package" '.packages[] | select(.name == $name) | .version')
valid_version() {
  case $1 in *[!0-9.]*) return 1 ;; esac
  printf '%s\n' "$1" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'
}
valid_version "$version"
scripts/release-notes.sh "$PRODUCT" "$version" >/dev/null
if [ "$GITHUB_EVENT_NAME" = push ]; then
  test "$GITHUB_REF_NAME" = "$PRODUCT-v$version"
  # A successful PR run or a different commit on main cannot qualify this tag.
  result=$(gh run list --workflow ci.yml --branch main --event push --commit "$GITHUB_SHA" \
    --limit 1 --json conclusion --jq '.[0].conclusion')
  if [ "$result" != success ]; then
    echo "Release requires successful CI on main for $GITHUB_SHA. Rerun after CI passes." >&2
    exit 1
  fi
fi
if [ "$PRODUCT" = desktop ]; then
  # Pin all platforms to one promotion even if Terminal ships during the build.
  git fetch --depth=1 --no-tags origin refs/heads/distribution
  terminal=$(git show FETCH_HEAD:stable | awk '$1 == "terminal" { print $2 }')
  valid_version "$terminal" || { echo "Promote Terminal before building Desktop" >&2; exit 1; }
  git show FETCH_HEAD:install.sh > install.sh
  test -s install.sh
  echo "terminal=$terminal" >> "$GITHUB_OUTPUT"
fi
echo "product=$PRODUCT" >> "$GITHUB_OUTPUT"
echo "version=$version" >> "$GITHUB_OUTPUT"

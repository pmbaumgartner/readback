#!/bin/sh
# Only drafts may be repaired. An already-public release must match this build.
set -eu
test "$GITHUB_EVENT_NAME" = push
tag=$GITHUB_REF_NAME
test "$tag" = "$PRODUCT-v$VERSION"
case $PRODUCT in
  terminal) title=Readback ;;
  desktop) title="Readback Desktop" ;;
  *) exit 2 ;;
esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# A retry must not publish a build under a tag that has since moved.
git fetch --depth=1 --no-tags origin "refs/tags/$tag"
test "$(git rev-parse 'FETCH_HEAD^{commit}')" = "$GITHUB_SHA"

# Listing includes drafts with a write token. Fail closed on API errors.
gh api --paginate "repos/$GITHUB_REPOSITORY/releases?per_page=100" > "$work/releases"
draft=$(jq -r --arg tag "$tag" '.[] | select(.tag_name == $tag) | .draft' "$work/releases")
case $draft in
  '')
    gh release create "$tag" --draft --verify-tag --latest=false \
      --title "$title $VERSION" --notes-file notes.md
    gh release upload "$tag" dist/*
    ;;
  true) gh release upload "$tag" dist/* --clobber ;;
  false) ;; # The previous attempt may have lost the response after publishing.
  *) echo "Ambiguous release state for $tag" >&2; exit 1 ;;
esac

gh release download "$tag" --dir "$work/downloaded"
# Compare the complete set, including the locally generated checksum manifest.
diff -qr dist "$work/downloaded"
(cd "$work/downloaded" && shasum -a 256 --check --strict SHA256SUMS)
if [ "$draft" != false ]; then
  gh release edit "$tag" --draft=false --latest=false --title "$title $VERSION" --notes-file notes.md
fi

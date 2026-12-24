#!/bin/sh
# Exercise the workflow scripts against a disposable repository and fake GitHub.
set -eu
root=$(CDPATH='' cd -- "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export HOME="$work" GIT_CONFIG_NOSYSTEM=1 PATH="$work/tools:$PATH"
export GITHUB_OUTPUT="$work/output" GITHUB_REPOSITORY=test/readback
export GITHUB_EVENT_NAME=workflow_dispatch PRODUCT=desktop VERSION=1.2.3
export GITHUB_REF_NAME="$PRODUCT-v$VERSION"
cd "$work"
mkdir -p tools scripts packages/gui packages/cli dist
cp "$root/scripts/release-notes.sh" scripts/
cat > tools/cargo <<'CARGO'
#!/bin/sh
echo '{"packages":[{"name":"readback-gui","version":"1.2.3"},{"name":"readback-cli","version":"0.9.9"}]}'
CARGO
cat > tools/gh <<'GH'
#!/bin/sh
set -eu
case "$1 $2" in
  'run list')
    test "$*" = "run list --workflow ci.yml --branch main --event push --commit $GITHUB_SHA --limit 1 --json conclusion --jq .[0].conclusion"
    cat result ;;
  'api --paginate')
    test -z "${FAIL_LIST:-}"
    if [ -e draft ]; then
      printf '[{"tag_name":"%s","draft":%s}]\n' "$GITHUB_REF_NAME" "$(cat draft)"
    else
      echo '[]'
    fi ;;
  'release create')
    test ! -e draft
    test "$3 $4 $5 $6" = "$GITHUB_REF_NAME --draft --verify-tag --latest=false"
    mkdir assets
    echo true > draft ;;
  'release upload')
    test "$(cat draft)" = true
    shift 3
    if [ -f assets/SHA256SUMS ]; then
      case "$*" in *--clobber*) ;; *) exit 1 ;; esac
    fi
    for asset do
      if [ "$asset" != --clobber ]; then cp "$asset" assets/; fi
    done ;;
  'release download')
    test "$4" = --dir
    cp -R assets "$5"
    if [ -n "${CORRUPT:-}" ]; then echo corrupt > "$5/install.sh"; fi ;;
  'release edit')
    test "$(cat draft)" = true
    test "$3 $4 $5" = "$GITHUB_REF_NAME --draft=false --latest=false"
    echo false > draft ;;
  *) exit 2 ;;
esac
GH
chmod +x tools/gh tools/cargo
git init -q --initial-branch=distribution remote
echo published > remote/install.sh
echo 'terminal 0.9.8' > remote/stable
git -C remote add install.sh stable
git -C remote -c user.name=test -c user.email=test@example.org commit -qm stable
git -C remote tag "$GITHUB_REF_NAME"
GITHUB_SHA=$(git -C remote rev-parse HEAD)
export GITHUB_SHA
git init -q --initial-branch=main

prepare() { sh "$root/scripts/prepare-release.sh"; }
publish() { sh "$root/scripts/publish-release.sh"; }
must_fail() {
  if "$@" > "$work/log" 2>&1; then echo "Unexpected success: $*" >&2; exit 1; fi
}
# Terminal can bootstrap without a distribution branch. Desktop cannot.
echo checkout > install.sh
printf '## 0.9.9\n\nRelease notes\n' > packages/cli/CHANGELOG.md
PRODUCT=terminal prepare
grep -Fxq 'version=0.9.9' "$GITHUB_OUTPUT"
test "$(cat install.sh)" = checkout
: > "$GITHUB_OUTPUT"
must_fail prepare
printf '## %s\n\nRelease notes\n' "$VERSION" > packages/gui/CHANGELOG.md
must_fail prepare
git remote add origin "$work/remote"
prepare
cmp install.sh remote/install.sh
grep -Fxq 'terminal=0.9.8' "$GITHUB_OUTPUT"
must_fail publish
test ! -e draft

GITHUB_EVENT_NAME=push
for result in '' failure in_progress; do
  echo "$result" > result
  must_fail prepare
done
echo success > result
GITHUB_REF_NAME=desktop-v2.0.0 must_fail prepare
echo checkout > install.sh
mv "$GITHUB_OUTPUT" dry-run
prepare
cmp install.sh remote/install.sh
cmp "$GITHUB_OUTPUT" dry-run

# A bad download leaves a recoverable draft. A retry repairs missing assets.
cp install.sh dist/
(cd dist && shasum -a 256 install.sh > SHA256SUMS)
GITHUB_SHA=wrong must_fail publish
FAIL_LIST=1 must_fail publish
test ! -e draft
CORRUPT=1 must_fail publish
test "$(cat draft)" = true
mv assets/install.sh partial
publish
test "$(cat draft)" = false
cmp assets/install.sh dist/install.sh
# A repeated publish may verify, but never replace, public assets.
publish
echo changed > dist/install.sh
must_fail publish
cmp assets/install.sh remote/install.sh

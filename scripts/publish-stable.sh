#!/bin/sh
# Promote a verified release. Work in a separate, initially empty distribution
# branch. A non-fast-forward push can never overwrite a concurrent promotion.
set -eu
product=${1:?expected terminal or desktop}
version=${2:?expected version}
remote=${3:?expected distribution repository}
case $product in terminal|desktop) ;; *) exit 2 ;; esac
case $version in *[!0-9.]*) exit 2 ;; esac
printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'
root=$(CDPATH='' cd -- "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git init -q --initial-branch=distribution "$work"
cd "$work"
git config user.name 'github-actions[bot]'
git config user.email '41898282+github-actions[bot]@users.noreply.github.com'
git config credential.helper '!gh auth git-credential'
git remote add origin "$remote"
ref=$(git ls-remote origin refs/heads/distribution)
if [ -n "$ref" ]; then
  git fetch -q --depth=1 origin refs/heads/distribution
  git checkout -q -B distribution FETCH_HEAD
  test -f stable
else
  touch stable
fi
if [ "$product" = desktop ]; then
  # Desktop can ship from an older checkout. Only Terminal owns install.sh.
  if [ ! -s install.sh ] || ! grep -Eq '^terminal [0-9]+\.[0-9]+\.[0-9]+$' stable; then
    echo 'Promote Terminal and its installer before Desktop' >&2
    exit 1
  fi
else
  cp "$root/install.sh" install.sh
  git add -- install.sh
fi
awk -v p="$product" -v v="$version" '
  $1 != p {print; next}
  {
    split($2, old, "."); split(v, newver, ".")
    for (i=1; i<=3; i++) {
      if (old[i]+0 > newver[i]+0) exit 1
      if (old[i]+0 < newver[i]+0) break
    }
  }
  END {print p, v}
' stable >stable.next || { echo "Refusing to roll back stable $product" >&2; exit 1; }
LC_ALL=C sort stable.next >stable
git add -- stable
if ! git diff --cached --quiet; then
  git commit -q -m "Promote $product $version"
  git push origin HEAD:refs/heads/distribution
fi

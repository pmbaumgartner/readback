#!/bin/sh
# Two tagged checkouts, with an installer fix only in the newer Terminal tag.
set -eu
root=$(CDPATH='' cd -- "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export HOME="$work" GIT_CONFIG_NOSYSTEM=1
remote=$work/mirror.git
git init -q --bare --initial-branch=distribution "$remote"
mkdir -p "$work/new/scripts"
cp "$root/scripts/publish-stable.sh" "$work/new/scripts/"
cp "$root/install.sh" "$work/new/"
printf '\n# New Terminal installer\n' >>"$work/new/install.sh"
promote() { sh "$root/scripts/publish-stable.sh" "$1" "$2" "$remote"; }
stable() { git --git-dir="$remote" show distribution:stable; }
installer() { git --git-dir="$remote" show distribution:install.sh; }
promote terminal 0.1.0
[ "$(stable)" = 'terminal 0.1.0' ]
installer | cmp - "$root/install.sh"
promote desktop 0.1.0
sh "$work/new/scripts/publish-stable.sh" terminal 0.1.1 "$remote"
[ "$(stable)" = 'desktop 0.1.0
terminal 0.1.1' ]
installer | cmp - "$work/new/install.sh"
promote desktop 0.2.0
if promote terminal 0.1.0; then exit 1; fi
[ "$(stable)" = 'desktop 0.2.0
terminal 0.1.1' ]
installer | cmp - "$work/new/install.sh"

# A Desktop tag cannot bootstrap a distribution from its own checkout.
remote=$work/empty.git
git init -q --bare --initial-branch=distribution "$remote"
if promote desktop 0.1.0; then exit 1; fi
[ -z "$(git --git-dir="$remote" branch --list)" ]

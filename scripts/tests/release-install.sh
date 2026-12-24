#!/bin/sh
# Smoke-test the actual release archive in isolation, without a desktop session.
set -eu
product=${1:?expected product}
version=${2:?expected version}
dist=${3:?expected archive directory}
root=$(CDPATH='' cd -- "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export HOME="$work/home" CI=true
unset DISPLAY WAYLAND_DISPLAY CODEX_HOME CLAUDE_CONFIG_DIR XDG_CONFIG_HOME XDG_DATA_HOME READBACK_DATA_DIR
release=$work/releases/download/$product-v$version
mkdir -p "$release" "$HOME"
export READBACK_RELEASES_URL="file://$work/releases"
case $(uname -s) in
  Darwin) platform=macos-arm64.zip ;;
  Linux)
    arch=$(uname -m)
    case $arch in
      x86_64) deb_arch=amd64 ;;
      aarch64) deb_arch=arm64 ;;
      *) echo "Unsupported Linux release architecture $arch" >&2; exit 1 ;;
    esac
    platform=linux-$arch.tar.gz
    deb=$dist/readback-${product}_${version}_$deb_arch.deb
    rpm=$dist/readback-$product-$version-1.$arch.rpm
    test "$(dpkg-deb -f "$deb" Architecture)" = "$deb_arch"
    test "$(rpm -qp --queryformat '%{ARCH}' "$rpm")" = "$arch" ;;
esac
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
asset=readback-$product-$version-$platform
cp "$dist/$asset" "$release/"
(cd "$release" && shasum -a 256 "$asset" >SHA256SUMS)
printf '%s %s\n' "$product" "$version" >"$work/releases/stable"
cd "$work"
prefix=$HOME/.local
cli=$prefix/bin/readback
if [ "$product" = terminal ]; then
  sh "$root/install.sh" --no-setup
  [ "$("$cli" --version)" = "$version" ]
  [ ! -e "$prefix/bin/readback-gui" ]
  doc=$("$cli" tour)
  "$cli" check "$doc"
  "$cli" handoff "$doc" --json | grep -q '"viewer": "terminal"'
  "$cli" setup --agent codex --yes
  test -s "$HOME/.agents/skills/readback/SKILL.md"
  "$cli" uninstall --yes
  [ ! -e "$cli" ]
  test -f "$doc"
else
  sh "$root/install.sh" --desktop-only --app-dir "$work/apps"
  [ ! -e "$cli" ]
  [ ! -e "$HOME/.agents" ]
  if [ "$(uname -s)" = Darwin ]; then
    app=$work/apps/Readback.app
    codesign --verify --strict "$app"
    [ ! -e "$app/Contents/Resources/bin/readback" ]
    /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -u "$app"
  else
    test -x "$prefix/bin/readback-gui"
    sh "$root/install.sh" --remove-desktop
    [ ! -e "$prefix/bin/readback-gui" ]
  fi
fi

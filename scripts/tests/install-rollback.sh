#!/bin/sh
# Disposable release mirror. Run the real installer with no user files or network.
set -eu
root=$(CDPATH='' cd -- "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/tools" "$work/releases"
# shellcheck disable=SC2016
printf '#!/bin/sh\ncase $1 in -s) echo Linux;; -m) echo "$TEST_ARCH";; esac\n' >"$work/tools/uname"
printf '#!/bin/sh\nexit 1\n' >"$work/tools/pgrep"
chmod +x "$work/tools/"*
export PATH="$work/tools:$PATH" READBACK_RELEASES_URL="file://$work/releases" CI=true
id=com.readback.app.test
entry=share/applications/$id.desktop
icon=share/icons/hicolor/512x512/apps/$id.png
release() {
  product=$1 version=$2
  dir=$work/releases/download/$product-v$version
  tree=$work/$product-$version/tree
  resources=$tree/share/readback-$product
  mkdir -p "$tree/bin" "$resources/notices" "$dir"
  echo "$id" >"$resources/identifier"
  echo "$version" >"$resources/version"
  if [ "$product" = terminal ]; then
    mkdir -p "$resources/skill/readback"
    echo "$version" >"$resources/skill/readback/SKILL.md"
    printf '#!/bin/sh\necho %s\n' "${3:-$version}" >"$tree/bin/readback"
    chmod 755 "$tree/bin/readback"
  else
    mkdir -p "$(dirname "$tree/$entry")" "$(dirname "$tree/$icon")"
    echo "$version" >"$tree/bin/readback-gui"
    chmod 755 "$tree/bin/readback-gui"
    echo desktop >"$tree/$entry"
    echo icon >"$tree/$icon"
  fi
  for arch in x86_64 aarch64; do
    # A few older versions predate the ARM64 packages.
    if [ "$arch" = aarch64 ] && [ "$version" = 0.0.9 ]; then continue; fi
    echo "$arch" >"$resources/arch"
    asset=readback-$product-$version-linux-$arch.tar.gz
    tar -czf "$dir/$asset" -C "$work/$product-$version" tree
    (cd "$dir" && shasum -a 256 "$asset" >>SHA256SUMS)
  done
}

release terminal 0.0.9
release desktop 0.0.9
release terminal 0.1.0
release terminal 0.1.1
release terminal 0.1.2 broken
release desktop 0.1.0
release desktop 0.2.0
release desktop 0.3.0
for asset in "$work/releases/download/desktop-v0.3.0/"*.tar.gz; do echo bad >>"$asset"; done

install_readback() {
  "$shell" "$root/install.sh" --prefix "$prefix" "$@"
}
must_fail() {
  if install_readback "$@"; then echo "unexpected success: $*" >&2; exit 1; fi
}

exercise() {
  run=$work/$TEST_ARCH-$shell
  prefix=$run/terminal
  export HOME="$run/home"
  mkdir -p "$HOME"
  echo 'terminal 0.1.0' >"$work/releases/stable"
  install_readback
  [ "$("$prefix/bin/readback")" = 0.1.0 ]
  [ "$(cat "$prefix/share/readback-terminal/arch")" = "$TEST_ARCH" ]
  [ ! -e "$prefix/bin/readback-gui" ]
  if [ "$TEST_ARCH" = aarch64 ]; then
    must_fail --terminal-version 0.0.9 2>"$work/error"
    grep -q 'no terminal 0.0.9 download for linux-aarch64' "$work/error"
    must_fail --with-desktop --terminal-version 0.1.1 --desktop-version 0.0.9 2>"$work/error"
    grep -q 'no desktop 0.0.9 download for linux-aarch64' "$work/error"
    [ "$("$prefix/bin/readback")" = 0.1.0 ]
    [ ! -e "$prefix/bin/readback-gui" ]
  fi
  echo 'desktop 0.1.0' >>"$work/releases/stable"
  install_readback --desktop-only
  [ "$(cat "$prefix/share/readback-desktop/arch")" = "$TEST_ARCH" ]
  printf 'terminal 0.1.1\ndesktop 0.2.0\n' >"$work/releases/stable"
  install_readback
  [ "$("$prefix/bin/readback")" = 0.1.1 ]
  [ "$(cat "$prefix/bin/readback-gui")" = 0.1.0 ]
  # A current product must need no asset download.
  mv "$work/releases/download/terminal-v0.1.1" "$work/held"
  install_readback --with-desktop
  mv "$work/held" "$work/releases/download/terminal-v0.1.1"
  [ "$(cat "$prefix/bin/readback-gui")" = 0.2.0 ]
  # Complete installations need no download. Repair requires a verified
  # archive and must keep the other product and unrelated menu entries.
  echo keep >"$prefix/share/applications/other.desktop"
  mv "$work/releases/download/desktop-v0.2.0" "$work/held"
  install_readback --desktop-only
  mv "$prefix/$entry" "$work/entry"
  must_fail --desktop-only
  [ "$(cat "$prefix/bin/readback-gui")" = 0.2.0 ]
  mv "$work/held" "$work/releases/download/desktop-v0.2.0"
  install_readback --desktop-only
  cmp "$prefix/$entry" "$work/entry"
  mv "$prefix/$icon" "$work/icon"
  install_readback --with-desktop
  cmp "$prefix/$icon" "$work/icon"
  [ "$(cat "$prefix/share/applications/other.desktop")" = keep ]
  must_fail --with-desktop --terminal-version 0.1.0 --desktop-version 0.3.0
  must_fail --terminal-version '../invalid'
  must_fail --with-desktop --terminal-version 0.1.2 --desktop-version 0.1.0
  [ "$("$prefix/bin/readback")" = 0.1.1 ]
  [ "$(cat "$prefix/share/readback-terminal/skill/readback/SKILL.md")" = 0.1.1 ]
  [ "$(cat "$prefix/bin/readback-gui")" = 0.2.0 ]
  install_readback --remove-desktop
  [ ! -e "$prefix/$entry" ]
  [ ! -e "$prefix/$icon" ]
  [ "$(cat "$prefix/share/applications/other.desktop")" = keep ]
  [ "$("$prefix/bin/readback")" = 0.1.1 ]

  # A desktop-first install cannot own agent settings or the command.
  prefix="$run/desktop first"
  mkdir -p "$HOME/.config/readback"
  echo "viewer = desktop" >"$HOME/.config/readback/config.toml"
  install_readback --desktop-only
  [ ! -e "$prefix/bin/readback" ]
  install_readback --bin-dir "$run/custom links" --terminal-version 0.1.0
  [ "$("$run/custom links/readback")" = 0.1.0 ]
  install_readback
  [ "$("$run/custom links/readback")" = 0.1.1 ]
  [ "$(cat "$HOME/.config/readback/config.toml")" = "viewer = desktop" ]
  prefix=$run/old
  mkdir -p "$prefix/bin" "$prefix/share/readback/skill/readback" "$prefix/share/doc/readback/notices"
  echo "$id" >"$prefix/share/readback/identifier"
  echo state >"$prefix/share/readback/state.json"
  echo old >"$prefix/share/readback/skill/readback/SKILL.md"
  echo old >"$prefix/bin/readback"
  echo old-gui >"$prefix/bin/readback-gui"
  echo keep >"$prefix/bin/unrelated"
  must_fail --desktop-only
  must_fail --terminal-version 0.1.2
  [ "$(cat "$prefix/bin/readback")" = old ]
  [ "$(cat "$prefix/bin/readback-gui")" = old-gui ]
  [ "$(cat "$prefix/share/readback/skill/readback/SKILL.md")" = old ]
  [ ! -e "$prefix/share/readback-terminal" ]
  install_readback
  [ "$(cat "$prefix/bin/unrelated")" = keep ]
  [ "$(cat "$prefix/share/readback/state.json")" = state ]
  [ ! -e "$prefix/share/readback/identifier" ]
  [ "$("$prefix/bin/readback")" = 0.1.1 ]
  [ "$(cat "$prefix/bin/readback-gui")" = 0.2.0 ]
}

export TEST_ARCH
for shell in sh bash; do
  for TEST_ARCH in x86_64 aarch64; do exercise; done
  TEST_ARCH=armv7l
  prefix=$work/$shell-unsupported
  must_fail 2>"$work/error"
  grep -q 'unsupported Linux architecture armv7l' "$work/error"
  [ ! -e "$prefix/bin/readback" ]
  TEST_ARCH=arm64
  prefix=$work/$shell-arm64
  install_readback
  [ "$(cat "$prefix/share/readback-terminal/arch")" = aarch64 ]
done

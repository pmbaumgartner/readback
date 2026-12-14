#!/bin/sh
# Install Readback from a GitHub release: the app and the `readback` command.
#
#   curl -fsSL https://github.com/pmbaumgartner/readback/releases/latest/download/install.sh | sh
#   curl -fsSL .../install.sh | sh -s -- --version 0.9.0
#
# macOS (Apple silicon, macOS 14 or later): puts Readback.app in /Applications (--app-dir)
# and a readback command that runs its CLI in ~/.local/bin (--bin-dir). Linux (x86_64): unpacks the release
# tarball into ~/.local (--prefix). Rerun to upgrade. READBACK_RELEASES_URL replaces the
# GitHub releases URL, to install from a local copy of a release.
set -eu

releases=${READBACK_RELEASES_URL:-https://github.com/pmbaumgartner/readback/releases}
version=
app_dir=/Applications
bin_dir=$HOME/.local/bin
prefix=$HOME/.local

fail() {
  printf 'readback install: %s\n' "$1" >&2
  exit 1
}

while [ $# -gt 0 ]; do
  case $1 in
    --version) version=${2:?--version needs a version}; shift 2 ;;
    --app-dir) app_dir=${2:?--app-dir needs a directory}; shift 2 ;;
    --bin-dir) bin_dir=${2:?--bin-dir needs a directory}; shift 2 ;;
    --prefix) prefix=${2:?--prefix needs a directory}; shift 2 ;;
    -h | --help)
      echo 'Usage: install.sh [--version <version>] [--app-dir <dir>] [--bin-dir <dir>] [--prefix <dir>]'
      exit 0
      ;;
    *) fail "unknown option: $1" ;;
  esac
done
version=${version#v}

case $(uname -s) in
  Darwin)
    [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ] || fail "Readback needs an Apple silicon Mac."
    major=$(sw_vers -productVersion | cut -d. -f1)
    [ "$major" -ge 14 ] || fail "Readback needs macOS 14 or later."
    platform=macos
    ;;
  Linux)
    [ "$(uname -m)" = x86_64 ] || fail "Readback for Linux is built for x86_64 only."
    platform=linux
    ;;
  *) fail "Readback runs on macOS and Linux." ;;
esac

if [ -z "$version" ]; then
  # The latest release's URL ends in its tag.
  latest=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$releases/latest") ||
    fail "cannot reach $releases/latest"
  version=${latest##*/tag/v}
  [ "$version" != "$latest" ] || fail "cannot tell the latest version from $latest"
fi

case $platform in
  macos) asset=readback-$version-macos-arm64.zip ;;
  linux) asset=readback-$version-linux-x86_64.tar.gz ;;
esac

tmp=$(mktemp -d)
# Record each destination before mutation; restore in reverse order on failure.
committed=false
count=0
cleanup() {
  while [ "$count" -gt 0 ]; do
    target=$(cat "$tmp/target.$count")
    stage=$(cat "$tmp/stage.$count")
    if [ "$committed" = false ]; then
      if [ -e "$stage/old" ] || [ -L "$stage/old" ]; then
        rm -rf "$target"
        mv "$stage/old" "$target" || return 1
      elif [ ! -e "$stage/new" ]; then
        rm -rf "$target"
      fi
    fi
    rm -rf "$stage"
    count=$((count - 1))
  done
  rm -rf "$tmp"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
replace() {
  source=$1 target=$2
  if [ -e "$target" ] && [ ! -L "$target" ]; then
    if [ -d "$source" ]; then
      [ -d "$target" ] || fail "type collision: $target"
    else
      [ -f "$target" ] || fail "type collision: $target"
    fi
  fi
  mkdir -p "$(dirname "$target")"
  stage=$(mktemp -d "$(dirname "$target")/.readback-install.XXXXXX")
  next=$((count + 1))
  printf '%s' "$target" >"$tmp/target.$next"
  printf '%s' "$stage" >"$tmp/stage.$next"
  # Copy on the destination filesystem before renaming either installation.
  cp -pPR "$source" "$stage/new" || { rm -rf "$stage"; return 1; }
  count=$next
  if [ -e "$target" ] || [ -L "$target" ]; then
    mv "$target" "$stage/old"
  fi
  mv "$stage/new" "$target"
}

printf 'Downloading Readback %s\n' "$version"
curl -fsSL -o "$tmp/$asset" "$releases/download/v$version/$asset" ||
  fail "cannot download $asset for version $version"
curl -fsSL -o "$tmp/SHA256SUMS" "$releases/download/v$version/SHA256SUMS" ||
  fail "cannot download SHA256SUMS for version $version"
expected=$(awk -v f="$asset" '$2 == f { print $1 }' "$tmp/SHA256SUMS")
[ -n "$expected" ] || fail "SHA256SUMS does not list $asset"
if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$tmp/$asset" | cut -d' ' -f1)
else
  actual=$(shasum -a 256 "$tmp/$asset" | cut -d' ' -f1)
fi
[ "$actual" = "$expected" ] || fail "$asset does not match its checksum"

case $platform in
  macos)
    ditto -x -k "$tmp/$asset" "$tmp/app"
    set -- "$tmp"/app/*.app
    if [ $# -ne 1 ] || [ ! -d "$1" ]; then
      fail "$asset does not hold one app"
    fi
    name=$(basename "$1")
    mkdir -p "$app_dir"
    dest=$(cd "$app_dir" && pwd -P)/$name
    if pgrep -f "$dest/Contents/MacOS/" >/dev/null 2>&1; then
      fail "$name is running. Quit it (Cmd+Q) and run the installer again."
    fi
    replace "$1" "$dest"
    mkdir -p "$bin_dir"
    cli=$bin_dir/readback
    # A launcher rather than a symlink: once the app is moved to the Trash, the command
    # removes itself the next time it runs instead of dangling. readback uninstall finds
    # launchers by their second line. Removing first never writes through an old symlink.
    # Build the launcher before replacing the old command.
    quoted=$(printf '%s' "$dest" | sed "s/'/'\\\\''/g")
    cat >"$tmp/launcher" <<EOF
#!/bin/sh
# Readback launcher for $dest
# Runs the readback command inside the app, and removes itself once the app is gone.
app='$quoted'
if [ -x "\$app/Contents/Resources/bin/readback" ]; then
  exec "\$app/Contents/Resources/bin/readback" "\$@"
fi
rm -f -- "\$0"
echo "Readback is no longer at \$app, so the readback command removed itself." >&2
exit 127
EOF
    chmod 755 "$tmp/launcher"
    replace "$tmp/launcher" "$cli"
    location=$dest
    ;;
  linux)
    if pgrep -f "$prefix/bin/readback-gui" >/dev/null 2>&1; then
      fail "Readback is running. Quit it (Ctrl+Q) and run the installer again."
    fi
    mkdir -p "$prefix"
    mkdir "$tmp/tree"
    tar -xzf "$tmp/$asset" -C "$tmp/tree" --strip-components=1
    id=$(cat "$tmp/tree/share/readback/identifier")
    case $id in
      com.readback.app|com.readback.app.test|com.readback.app.dev) ;;
      *) fail "invalid package identifier: $id" ;;
    esac
    # Shared parent directories belong to the prefix, not to Readback.
    set -- bin/readback bin/readback-gui share/readback/identifier share/readback/skill share/doc/readback \
      "share/applications/$id.desktop" "share/icons/hicolor/512x512/apps/$id.png"
    for path do
      [ -e "$tmp/tree/$path" ] || fail "$asset is missing $path"
    done
    for path do
      replace "$tmp/tree/$path" "$prefix/$path"
    done
    bin_dir=$prefix/bin
    cli=$bin_dir/readback
    location=$prefix
    ;;
esac

"$cli" --version
if [ "$platform" = macos ]; then
  # Register the verified app so `readback open` can launch it by identifier.
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$dest"
fi
committed=true
printf 'Installed Readback at %s (command: %s)\n' "$location" "$cli"
case :$PATH: in
  *:"$bin_dir":*) ;;
  *) printf 'Add %s to your PATH to run readback.\n' "$bin_dir" ;;
esac
printf 'To teach your coding agent to use Readback: readback skill install\n'

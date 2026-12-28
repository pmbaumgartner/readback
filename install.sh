#!/bin/sh
# Install Readback on this host. Desktop is optional and independently versioned.
# curl -fsSL https://github.com/pmbaumgartner/readback/releases/latest/download/install.sh | sh
# Append -s -- --with-desktop to install both.
set -eu

releases=${READBACK_RELEASES_URL:-https://github.com/pmbaumgartner/readback/releases}
stable=https://raw.githubusercontent.com/pmbaumgartner/readback/distribution/stable
if [ -n "${READBACK_RELEASES_URL:-}" ]; then stable=$releases/stable; fi
stable=${READBACK_STABLE_URL:-$stable}
prefix=$HOME/.local
bin_dir=
app_dir=
terminal_version=
desktop_version=
mode=terminal
offer_setup=true

fail() {
  printf 'readback install: %s\n' "$1" >&2
  exit 1
}

while [ $# -gt 0 ]; do
  case $1 in
    --with-desktop|--desktop-only|--remove-desktop)
      [ "$mode" = terminal ] || fail "choose one install mode"
      mode=$1; shift ;;
    --terminal-version) terminal_version=${2:?--terminal-version needs a version}; shift 2 ;;
    --desktop-version) desktop_version=${2:?--desktop-version needs a version}; shift 2 ;;
    --app-dir) app_dir=${2:?--app-dir needs a directory}; shift 2 ;;
    --bin-dir) bin_dir=${2:?--bin-dir needs a directory}; shift 2 ;;
    --prefix) prefix=${2:?--prefix needs a directory}; shift 2 ;;
    --no-setup) offer_setup=false; shift ;;
    -h|--help)
      echo 'Usage: install.sh [--with-desktop | --desktop-only | --remove-desktop] [--terminal-version X.Y.Z] [--desktop-version X.Y.Z] [--prefix <dir>] [--app-dir <dir>] [--bin-dir <dir>] [--no-setup]'
      exit 0 ;;
    *) fail "unknown option: $1" ;;
  esac
done
case $prefix in /*) ;; *) prefix=$PWD/$prefix ;; esac
mkdir -p "$prefix"
prefix=$(cd "$prefix" && pwd -P)
[ "$prefix" != /usr ] || fail "use apt or dnf for system packages"
cli=$prefix/bin/readback
terminal=$prefix/share/readback-terminal
desktop=$prefix/share/readback-desktop
if [ -z "$bin_dir" ] && [ -f "$terminal/command-link" ]; then
  bin_dir=$(dirname "$(cat "$terminal/command-link")")
fi
bin_dir=${bin_dir:-$prefix/bin}
case $bin_dir in /*) ;; *) bin_dir=$PWD/$bin_dir ;; esac
legacy=false
if [ -e "$cli" ] || [ -e "$bin_dir/readback" ]; then offer_setup=false; fi

os=$(uname -s)
case $os in
  Darwin)
    [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ] || fail "Readback needs an Apple silicon Mac."
    major=$(sw_vers -productVersion | cut -d. -f1)
    [ "$major" -ge 14 ] || fail "Readback needs macOS 14 or later."
    platform=macos-arm64.zip
    if [ ! -f "$terminal/version" ] && [ -f "$bin_dir/readback" ]; then
      old_app=$(sed -n '2s/^# Readback launcher for //p;2q' "$bin_dir/readback")
      if [ -n "$old_app" ]; then
        legacy=true
        app_dir=${app_dir:-$(dirname "$old_app")}
      fi
    fi
    if [ -z "$app_dir" ] && [ -f "$desktop/app-path" ]; then
      app_dir=$(dirname "$(cat "$desktop/app-path")")
    fi
    app_dir=${app_dir:-/Applications}
    ;;
  Linux)
    arch=$(uname -m)
    case $arch in
      x86_64) platform=linux-x86_64.tar.gz ;;
      aarch64|arm64) platform=linux-aarch64.tar.gz ;;
      *) fail "unsupported Linux architecture $arch (expected x86_64 or aarch64)" ;;
    esac
    if [ -f "$prefix/share/readback/identifier" ] && [ -f "$prefix/bin/readback-gui" ] && [ -f "$cli" ]; then
      legacy=true
    fi
    ;;
  *) fail "Readback runs on macOS and Linux." ;;
esac

if [ "$legacy" = true ]; then
  [ "$mode" != --desktop-only ] && [ "$mode" != --remove-desktop ] || fail "upgrade the combined installation once with --with-desktop"
  printf 'Migrating the combined Readback installation. Keeping both readers.\n'
  mode=--with-desktop
fi
if [ "$mode" = terminal ] && [ -n "$desktop_version" ]; then fail "--desktop-version needs --with-desktop or --desktop-only"; fi
if [ "$mode" = --desktop-only ] && [ -n "$terminal_version" ]; then fail "--terminal-version cannot be used with --desktop-only"; fi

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
      elif [ ! -e "$stage/new" ] && [ ! -e "$stage/retire" ]; then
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
stage_change() {
  source=$1 target=$2
  if [ -n "$source" ] && [ -e "$target" ] && [ ! -L "$target" ]; then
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
  if [ -n "$source" ]; then
    cp -pPR "$source" "$stage/new" || { rm -rf "$stage"; return 1; }
  else
    touch "$stage/retire"
  fi
  count=$next
  if [ -e "$target" ] || [ -L "$target" ]; then
    mv "$target" "$stage/old"
  fi
  if [ -n "$source" ]; then mv "$stage/new" "$target"; fi
}

# Only a known profile may supply paths for installation, repair or removal.
read_identity() {
  id=$(cat "$1/identifier") || fail "missing package identifier"
  case $id in com.readback.app|com.readback.app.test|com.readback.app.dev) ;; *) fail "invalid package identifier" ;; esac
  entry=share/applications/$id.desktop
  icon=share/icons/hicolor/512x512/apps/$id.png
}

linux_desktop_complete() {
  [ -f "$1/bin/readback-gui" ] && [ -x "$1/bin/readback-gui" ] &&
    [ -f "$1/$entry" ] && [ -f "$1/$icon" ] && [ -d "$1/share/readback-desktop/notices" ]
}

# A standalone Linux desktop installation has no CLI to uninstall it.
if [ "$mode" = --remove-desktop ]; then
  [ "$os" = Linux ] || fail "move Readback.app to the Trash or use readback uninstall --desktop"
  [ -f "$desktop/version" ] || fail "no installed Desktop in $prefix"
  read_identity "$desktop"
  if pgrep -f "$prefix/bin/readback-gui" >/dev/null 2>&1; then fail "quit Readback Desktop first"; fi
  for path in bin/readback-gui share/readback-desktop "$entry" "$icon"; do
    if [ -e "$prefix/$path" ]; then stage_change "" "$prefix/$path"; fi
  done
  committed=true
  printf 'Removed Readback Desktop.\n'
  exit 0
fi

checksum() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum <"$1" | cut -d' ' -f1
  else shasum -a 256 <"$1" | cut -d' ' -f1; fi
}

current() {
  [ -f "$installed/identifier" ] && [ -f "$installed/version" ] && [ "$(cat "$installed/version")" = "$version" ] || return 1
  if [ "$product" = terminal ]; then
    [ -x "$cli" ] && [ -x "$bin_dir/readback" ] && [ -f "$terminal/skill/readback/SKILL.md" ]
  elif [ "$os" = Darwin ]; then
    [ -f "$desktop/app-path" ] && [ -d "$(cat "$desktop/app-path")" ]
  else
    read_identity "$installed"
    linux_desktop_complete "$prefix"
  fi
}

# Resolve both selections from the same snapshot. Exact pins work offline with
# a local release mirror, even when the stable index is unavailable.
prepare() {
  product=$1 version=$2
  if [ -z "$version" ]; then
    if [ ! -f "$tmp/stable" ]; then
      curl -fsSL -o "$tmp/stable" "$stable" || fail "cannot read stable versions from $stable"
    fi
    version=$(awk -v p="$product" '$1 == p { print $2 }' "$tmp/stable")
    [ -n "$version" ] || fail "no stable $product release yet"
  fi
  case $version in *[!0-9.]*) fail "invalid $product version" ;; esac
  printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || fail "invalid $product version"
  installed=$prefix/share/readback-$product
  if [ -e "$installed" ] && [ ! -f "$installed/identifier" ]; then
    fail "unrecognized directory at $installed"
  fi
  if [ "$legacy" = false ] && [ "$product" = desktop ] && [ "$os" = Linux ] &&
     [ ! -f "$desktop/identifier" ] && [ -e "$prefix/bin/readback-gui" ]; then
    fail "unrecognized executable at $prefix/bin/readback-gui"
  fi
  if current; then
    printf 'Readback %s %s is current.\n' "$product" "$version"
    return
  fi
  asset=readback-$product-$version-$platform
  url=$releases/download/$product-v$version
  # Older versions and independently released products may lack this platform.
  curl -fsSL -o "$tmp/sums" "$url/SHA256SUMS" || fail "cannot download checksums for $asset"
  expected=$(awk -v f="$asset" '$2 == f { print $1 }' "$tmp/sums")
  [ -n "$expected" ] || fail "no $product $version download for ${platform%%.*} in SHA256SUMS"
  printf 'Downloading Readback %s %s\n' "$product" "$version"
  curl -fsSL -o "$tmp/$asset" "$url/$asset" || fail "cannot download $asset"
  [ "$(checksum "$tmp/$asset")" = "$expected" ] || fail "$asset does not match its checksum"

  tree=$tmp/$product
  mkdir "$tree"
  if [ "$os" = Darwin ]; then
    ditto -x -k "$tmp/$asset" "$tree"
    if [ "$product" = desktop ]; then
      set -- "$tree"/*.app
      [ "$#" = 1 ] && [ -d "$1" ] || fail "expected one app in $asset"
      app=$1
      resources=$app/Contents/Resources
      codesign --verify --strict "$app"
    else
      set -- "$tree"/*
      [ "$#" = 1 ] && [ -d "$1" ] || fail "expected one terminal package in $asset"
      tree=$1
      resources=$tree/share/readback-terminal
      codesign --verify --strict "$tree/bin/readback"
    fi
  else
    tar -xzf "$tmp/$asset" -C "$tree" --strip-components=1
    resources=$tree/share/readback-$product
  fi
  read_identity "$resources"
  [ "$(cat "$resources/version")" = "$version" ] || fail "wrong version in $asset"
  [ -d "$resources/notices" ] || fail "missing notices in $asset"
  for record in "$terminal/identifier" "$desktop/identifier" "$prefix/share/readback/identifier" "$tmp/identifier"; do
    if [ -f "$record" ] && [ "$(cat "$record")" != "$id" ]; then fail "profile mismatch for $asset"; fi
  done
  printf '%s\n' "$id" >"$tmp/identifier"
  if [ "$product" = terminal ]; then
    [ -x "$tree/bin/readback" ] && [ -f "$resources/skill/readback/SKILL.md" ] || fail "incomplete terminal package"
    terminal_tree=$tree
    terminal_version=$version
  else
    if [ "$os" = Darwin ]; then
      mkdir -p "$app_dir"
      dest=$(cd "$app_dir" && pwd -P)/$(basename "$app")
      if pgrep -f "$dest/Contents/MacOS/" >/dev/null 2>&1; then fail "quit Readback Desktop first"; fi
      mkdir "$tmp/record"
      cp "$resources/identifier" "$resources/version" "$tmp/record/"
      printf '%s\n' "$dest" >"$tmp/record/app-path"
    else
      linux_desktop_complete "$tree" || fail "incomplete desktop package"
      if pgrep -f "$prefix/bin/readback-gui" >/dev/null 2>&1; then fail "quit Readback Desktop first"; fi
    fi
    desktop_tree=$tree
  fi
}

terminal_tree=
desktop_tree=
if [ "$mode" != --desktop-only ]; then prepare terminal "$terminal_version"; fi
if [ "$mode" != terminal ]; then prepare desktop "$desktop_version"; fi

# No destination is replaced until every selected archive has been verified.
if [ -n "$terminal_tree" ]; then
  if { [ "$legacy" = false ] || [ "$bin_dir" != "$prefix/bin" ]; } &&
     [ ! -f "$terminal/identifier" ] && { [ -e "$cli" ] || [ -L "$cli" ]; }; then
    fail "unrecognized command at $cli"
  fi
  mkdir -p "$bin_dir" "$prefix/bin"
  bin_dir=$(cd "$bin_dir" && pwd -P)
  if [ "$bin_dir" != "$prefix/bin" ]; then
    if [ "$legacy" = false ] && [ -e "$bin_dir/readback" ] && [ "$(readlink "$bin_dir/readback" || true)" != "$cli" ]; then
      fail "unrecognized command at $bin_dir/readback"
    fi
    printf '%s\n' "$bin_dir/readback" >"$terminal_tree/share/readback-terminal/command-link"
    ln -s "$cli" "$tmp/link"
    stage_change "$tmp/link" "$bin_dir/readback"
  fi
  stage_change "$terminal_tree/share/readback-terminal" "$terminal"
  stage_change "$terminal_tree/bin/readback" "$cli"
fi
if [ -n "$desktop_tree" ]; then
  if [ "$os" = Darwin ]; then
    stage_change "$app" "$dest"
    stage_change "$tmp/record" "$desktop"
  else
    for path in bin/readback-gui share/readback-desktop "$entry" "$icon"; do
      stage_change "$desktop_tree/$path" "$prefix/$path"
    done
    if [ "$legacy" = true ]; then
      for path in share/readback/identifier share/readback/skill/readback share/doc/readback/notices; do
        if [ -e "$prefix/$path" ]; then stage_change "" "$prefix/$path"; fi
      done
    fi
  fi
fi
if [ -n "$terminal_tree" ]; then
  [ "$("$cli" --version)" = "$terminal_version" ] || fail "installed command failed version check"
fi
if [ -n "$desktop_tree" ] && [ "$os" = Darwin ]; then
  /System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$dest"
fi
committed=true
if [ -n "$desktop_tree" ]; then printf 'Installed Readback Desktop.\n'; fi
if [ -z "$terminal_tree" ]; then exit 0; fi
printf 'Installed Readback at %s\n' "$bin_dir/readback"
case :$PATH: in
  *:"$bin_dir":*) ;;
  *) printf 'Add %s to your PATH to run readback.\n' "$bin_dir" ;;
esac
# With curl | sh, stdin is the script. Only prompt on a fresh, attended install
# and only after commit, so cancelling setup never rolls back the app.
if [ "$offer_setup" = true ] && [ -z "${CI:-}" ] && [ -t 1 ] && [ -t 2 ] &&
   { [ -t 0 ]; } 2>/dev/null </dev/tty; then
  printf 'Set up your coding agents now? '
  if [ -z "${NO_COLOR:-}" ] && [ "${TERM:-dumb}" != dumb ]; then
    printf '\033[36m[Y/n]\033[0m '
  else
    printf '[Y/n] '
  fi
  if IFS= read -r answer </dev/tty; then
    case "$answer" in
      ''|y|Y|yes|Yes|YES)
        "$cli" setup </dev/tty || printf 'Readback is installed. Run readback setup to try again.\n' >&2
        exit 0
        ;;
    esac
  fi
fi
printf 'To set up coding agents or change your preferred viewer, run readback setup.\n'

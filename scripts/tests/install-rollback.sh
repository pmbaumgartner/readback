#!/bin/sh
# Real installer, disposable releases and destinations; never a user install.
set -eu
root=$(CDPATH='' cd -- "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/tools" "$work/releases/download/v1" "$work/tree/package"
# Host detection is mocked so Linux coverage also runs on macOS.
# shellcheck disable=SC2016
printf '#!/bin/sh\ncase $1 in -s) echo Linux;; -m) echo x86_64;; esac\n' > "$work/tools/uname"
printf '#!/bin/sh\nexit 1\n' > "$work/tools/pgrep"
chmod +x "$work/tools/"*
for shell in sh bash; do
  for result in 0 1; do
    tree=$work/tree/package
    mkdir -p "$tree/bin" "$tree/share/readback/skill" "$tree/share/doc/readback" "$tree/share/applications" "$tree/share/icons/hicolor/512x512/apps"
    echo new > "$tree/share/readback/skill/SKILL.md"
    echo com.readback.app.test > "$tree/share/readback/identifier"
    printf '#!/bin/sh\nexit %s\n' "$result" > "$tree/bin/readback"
    chmod 755 "$tree/bin/readback"
    echo gui > "$tree/bin/readback-gui"
    echo desktop > "$tree/share/applications/com.readback.app.test.desktop"
    echo icon > "$tree/share/icons/hicolor/512x512/apps/com.readback.app.test.png"
    release=$work/releases/download/v1
    tar -czf "$release/readback-1-linux-x86_64.tar.gz" -C "$work/tree" package
    (cd "$release" && shasum -a 256 ./*.tar.gz | sed 's|\./||' > SHA256SUMS)
    prefix=$work/$shell-$result
    mkdir -p "$prefix/bin" "$prefix/share/readback/skill"
    echo state > "$prefix/share/readback/state.json"
    echo old > "$prefix/share/readback/skill/stale"

    printf '#!/bin/sh\necho old\n' > "$prefix/bin/readback"
    chmod 711 "$prefix/bin/readback"
    echo keep > "$prefix/bin/unrelated"
    PATH="$work/tools:$PATH" READBACK_RELEASES_URL="file://$work/releases" "$shell" "$root/install.sh" --version 1 --prefix "$prefix" && status=0 || status=$?
    [ "$status" -eq "$result" ]
    [ "$(cat "$prefix/bin/unrelated")" = keep ]
    [ "$(cat "$prefix/share/readback/state.json")" = state ]
    if [ "$result" = 0 ]; then
      [ ! -e "$prefix/share/readback/skill/stale" ]
      [ "$(cat "$prefix/share/readback/skill/SKILL.md")" = new ]
    else
      [ "$(cat "$prefix/share/readback/skill/stale")" = old ]
    fi
    if [ "$result" = 1 ]; then
      [ "$("$prefix/bin/readback")" = old ]
      [ ! -e "$prefix/bin/readback-gui" ]
    fi
  done
done
# Native macOS extraction and launcher rollback, on disposable apps.
if [ "$(uname -s)" = Darwin ]; then
  rm "$work/tools/uname"
  app=$work/mac/Readback-Test.app
  mkdir -p "$app/Contents/Resources/bin" "$app/Contents/MacOS"
  cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.readback.installer.sandbox</string><key>CFBundleExecutable</key><string>Readback-Test</string></dict></plist>
PLIST
  printf '#!/bin/sh\nexit 73\n' > "$app/Contents/Resources/bin/readback"
  cp "$app/Contents/Resources/bin/readback" "$app/Contents/MacOS/Readback-Test"
  chmod 755 "$app/Contents/Resources/bin/readback" "$app/Contents/MacOS/Readback-Test"
  ditto -c -k --keepParent "$app" "$release/readback-1-macos-arm64.zip"
  (cd "$release" && shasum -a 256 ./*.zip | sed 's|\./||' > SHA256SUMS)
  for shell in sh bash; do
    dest=$work/mac-$shell
    mkdir -p "$dest/apps/Readback-Test.app" "$dest/bin"
    echo old > "$dest/apps/Readback-Test.app/old"
    echo launcher > "$dest/bin/readback"
    PATH="$work/tools:$PATH" READBACK_RELEASES_URL="file://$work/releases" "$shell" "$root/install.sh" --version 1 --app-dir "$dest/apps" --bin-dir "$dest/bin" && status=0 || status=$?
    [ "$status" -eq 73 ]
    [ "$(cat "$dest/apps/Readback-Test.app/old")" = old ]
    [ "$(cat "$dest/bin/readback")" = launcher ]
  done
fi

#!/bin/sh
# Render packages/bundle/icon.svg into the app's icons: the macOS bundle's icon.icns
# and the 512 px PNG for Linux and unbundled runs. Needs rsvg-convert and, for the
# .icns, macOS's iconutil.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
svg="$root/packages/bundle/icon.svg"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
iconset="$work/icon.iconset"
mkdir "$iconset"
for size in 16 32 128 256 512; do
  rsvg-convert -w "$size" -h "$size" "$svg" -o "$iconset/icon_${size}x${size}.png"
  double=$((size * 2))
  rsvg-convert -w "$double" -h "$double" "$svg" -o "$iconset/icon_${size}x${size}@2x.png"
done
cp "$iconset/icon_512x512.png" "$root/packages/gui/assets/icon.png"
iconutil -c icns -o "$root/packages/bundle/icon.icns" "$iconset"

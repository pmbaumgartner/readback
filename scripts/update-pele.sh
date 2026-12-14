#!/bin/sh
# Vendors Pele <version> from the npm registry into packages/pele: its
# dist/pele.js and LICENSE, from a tarball checked against the registry's integrity.
# Update the version comment at the top of packages/pele/src/lib.rs
# to match.
set -eu
version=${1:?usage: scripts/update-pele.sh <version>}
dest="$(cd "$(dirname "$0")/.." && pwd)/packages/pele"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

curl -fsSL "https://registry.npmjs.org/pele/$version" -o "$work/meta.json"
tarball=$(jq -er .dist.tarball "$work/meta.json")
integrity=$(jq -er .dist.integrity "$work/meta.json")
case $integrity in
sha512-*) ;;
*)
	echo "Unexpected integrity for pele $version: $integrity" >&2
	exit 1
	;;
esac
curl -fsSL "$tarball" -o "$work/pele.tgz"
actual="sha512-$(openssl dgst -sha512 -binary "$work/pele.tgz" | openssl base64 -A)"
if [ "$actual" != "$integrity" ]; then
	echo "pele $version does not match its integrity: expected $integrity, got $actual" >&2
	exit 1
fi

tar -xzf "$work/pele.tgz" -C "$work" package/dist/pele.js package/LICENSE
mkdir -p "$dest"
cp "$work/package/dist/pele.js" "$work/package/LICENSE" "$dest/"
echo "Vendored pele $version into $dest"

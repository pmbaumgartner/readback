#!/bin/sh
# Run from the workspace root via ./dev mutate. Keep the tool and its lockfile
# outside the workspace so ordinary builds never resolve its dependencies.
set -eu
version=0.9.2
checksum=0b62086bd0788fd764269a01334ae9b68f3b875aa07050497cdd42bc38546d06
gamma=cargo-gamma
if [ "$(cargo-gamma --version 2>/dev/null || true)" != "cargo-gamma $version" ]; then
    gamma="${CARGO_TARGET_DIR:-target}/tools/cargo-gamma-$version"
    if [ ! -x "$gamma" ]; then
        (
            work=$(mktemp -d)
            trap 'rm -rf "$work"' EXIT
            crate="cargo-gamma-$version.crate"
            curl -fsSL "https://static.crates.io/crates/cargo-gamma/$crate" -o "$work/$crate"
            printf '%s  %s\n' "$checksum" "$work/$crate" | shasum -a 256 -c --quiet -
            tar -xzf "$work/$crate" -C "$work"
            cargo build --locked --release --bin cargo-gamma --target-dir "$work/build" \
                --manifest-path "$work/cargo-gamma-$version/Cargo.toml"
            mkdir -p "$(dirname "$gamma")"
            mv "$work/build/release/cargo-gamma" "$gamma"
        )
    fi
fi

# Give each mutant the same examples. A deleted loop increment can hang the parser.
export PROPTEST_RNG_SEED="${PROPTEST_RNG_SEED:-42}" PROPTEST_DISABLE_FAILURE_PERSISTENCE=1
exec "$gamma" run -p readback-core --cargo-arg=--locked \
    --minimum-test-timeout 2 --test-timeout-multiplier 2 "$@"

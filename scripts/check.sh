#!/bin/sh
# Full workspace checks for pull requests and main. Run before committing.
set -eux
cargo fmt --all --check
shellcheck dev install.sh scripts/*.sh scripts/tests/*.sh
sh scripts/tests/install-rollback.sh
sh scripts/tests/distribution.sh
sh scripts/tests/release.sh

cargo clippy --workspace --all-targets --locked -- -D warnings
# CI passes --no-run while it installs runtime dependencies.
exec cargo test --workspace --locked "$@"

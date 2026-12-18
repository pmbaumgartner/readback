#!/bin/sh
# The checks CI runs for pull requests, main and releases (.github/workflows/ci.yml). Run
# before committing.
set -eux
cargo fmt --all --check
shellcheck dev scripts/icon.sh install.sh scripts/check.sh scripts/release-notes.sh scripts/update-pele.sh scripts/tests/install-rollback.sh
sh scripts/tests/install-rollback.sh

cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
